//! Evaluates the assertions of a script over Int and Bool literals, mapping its
//! terms bottom-up into values in one pass.
//!
//! Run it with `cargo run --example eval [file.smt2]`.

use std::error::Error;
use std::process::ExitCode;
use std::{env, fs};

use smtlex::{Command, Constant, Script, Term};

const SAMPLE: &str = "\
(declare-const x Int)
(assert (= (+ 1 2) 3))
(assert (< 1 2 3))
(assert (and true (not (= (* 2 3) 7))))
(assert (> (ite (< 1 2) 10 20) 15))
(assert (> x 0))
";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Value {
    Int(i128),
    Bool(bool),
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let text = match env::args().nth(1) {
        Some(path) => fs::read_to_string(path)?,
        None => SAMPLE.to_owned(),
    };

    let script = Script::read(&text)?;

    let mut values: Vec<Option<Value>> = Vec::new();

    // The terms that a term holds come before it, so their values are ready.
    for (_, term) in script.terms() {
        let value = match term {
            Term::Constant(Constant::Numeral(numeral)) => numeral.parse().ok().map(Value::Int),
            Term::Identifier(identifier) => match identifier.identifier.symbol.name {
                "true" => Some(Value::Bool(true)),
                "false" => Some(Value::Bool(false)),
                _ => None,
            },
            Term::Apply { function, args } => args
                .iter()
                .map(|&arg| values[usize::from(arg)])
                .collect::<Option<Vec<_>>>()
                .and_then(|args| apply(function.identifier.symbol.name, &args)),
            _ => None,
        };

        values.push(value);
    }

    let assertions = script.commands().filter_map(|(_, command)| match command {
        Command::Assert(term) => Some(*term),
        _ => None,
    });

    for (index, term) in assertions.enumerate() {
        match values[usize::from(term)] {
            Some(Value::Bool(holds)) => println!("assertion {}: {holds}", index + 1),
            _ => println!("assertion {}: cannot evaluate", index + 1),
        }
    }

    Ok(())
}

/// The value of the function `name` on `args`, or `None` if it is unknown,
/// ill-sorted or overflows.
fn apply(name: &str, args: &[Value]) -> Option<Value> {
    let ints: Option<Vec<i128>> = args
        .iter()
        .map(|&arg| match arg {
            Value::Int(int) => Some(int),
            Value::Bool(_) => None,
        })
        .collect();

    let bools: Option<Vec<bool>> = args
        .iter()
        .map(|&arg| match arg {
            Value::Bool(bool) => Some(bool),
            Value::Int(_) => None,
        })
        .collect();

    match (name, args) {
        ("not", &[Value::Bool(bool)]) => Some(Value::Bool(!bool)),
        ("and", _) => Some(Value::Bool(bools?.into_iter().all(|bool| bool))),
        ("or", _) => Some(Value::Bool(bools?.into_iter().any(|bool| bool))),
        ("ite", &[Value::Bool(condition), then, otherwise]) => {
            Some(if condition { then } else { otherwise })
        }
        ("=", _) if ints.is_some() || bools.is_some() => {
            Some(Value::Bool(args.windows(2).all(|pair| pair[0] == pair[1])))
        }
        ("<", _) => Some(chain(&ints?, i128::lt)),
        ("<=", _) => Some(chain(&ints?, i128::le)),
        (">", _) => Some(chain(&ints?, i128::gt)),
        (">=", _) => Some(chain(&ints?, i128::ge)),
        ("+", _) => ints?
            .into_iter()
            .try_fold(0, i128::checked_add)
            .map(Value::Int),
        ("*", _) => ints?
            .into_iter()
            .try_fold(1, i128::checked_mul)
            .map(Value::Int),
        ("-", &[Value::Int(int)]) => int.checked_neg().map(Value::Int),
        ("-", _) => {
            let ints = ints?;
            let (first, rest) = ints.split_first()?;

            rest.iter()
                .try_fold(*first, |difference, &int| difference.checked_sub(int))
                .map(Value::Int)
        }
        _ => None,
    }
}

/// Whether `holds` for each two neighbours of `ints`, as `(< a b c)` is.
fn chain(ints: &[i128], holds: fn(&i128, &i128) -> bool) -> Value {
    Value::Bool(ints.windows(2).all(|pair| holds(&pair[0], &pair[1])))
}
