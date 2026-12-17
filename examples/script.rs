//! Lists the commands of a script with their lines, and writes the signatures of
//! its declarations and definitions back from the parsed sorts.
//!
//! Run it with `cargo run --example script [file.smt2]`.

use std::borrow::Borrow;
use std::error::Error;
use std::process::ExitCode;
use std::{env, fs, iter};

use smtlex::{Command, Identifier, Index, Script, SortId};

const SAMPLE: &str = "\
(set-logic ALL)
(declare-const x Int)
(declare-fun f (Int Int) Bool)
(declare-const a (Array Int (_ BitVec 8)))
(define-fun max ((p Int) (q Int)) Int (ite (> p q) p q))
(assert (f x (max x 1)))
(check-sat)
(exit)
";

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

    let mut sorts: Vec<String> = Vec::new();

    // The sorts that a sort holds come before it, so one pass writes them all.
    for (_, sort) in script.sorts() {
        let name = identifier(&sort.identifier);

        let written = if sort.args.is_empty() {
            name
        } else {
            let args = sort
                .args
                .iter()
                .map(|&arg| sorts[usize::from(arg)].as_str());

            format!("({name} {})", join(args))
        };

        sorts.push(written);
    }

    let sort = |id: SortId| sorts[usize::from(id)].as_str();
    let line_starts: Vec<usize> = iter::once(0)
        .chain(text.match_indices('\n').map(|(offset, _)| offset + 1))
        .collect();

    for (node, command) in script.commands() {
        let offset = script.sexps().offset(node);
        let line = line_starts.partition_point(|&start| start <= offset);
        let name = command.name();

        let written = match command {
            Command::SetLogic(logic) => format!("{name} {}", logic.name),
            Command::DeclareConst { symbol, sort: id } => {
                format!("{name} {} {}", symbol.name, sort(*id))
            }
            Command::DeclareFun {
                symbol,
                params,
                sort: id,
            } => {
                let params = params.iter().map(|&param| sort(param));
                format!("{name} {} ({}) {}", symbol.name, join(params), sort(*id))
            }
            Command::DefineFun(function) => {
                let params = function
                    .params
                    .iter()
                    .map(|param| format!("({} {})", param.symbol.name, sort(param.sort)));

                let symbol = function.symbol.name;

                format!("{name} {symbol} ({}) {}", join(params), sort(function.sort))
            }
            _ => name.to_owned(),
        };

        println!("line {line}: {written}");
    }

    Ok(())
}

/// The identifier as written, with the bars of a quoted symbol dropped.
fn identifier(identifier: &Identifier) -> String {
    let name = identifier.symbol.name;
    if identifier.indices.is_empty() {
        return name.to_owned();
    }

    let indices = identifier.indices.iter().map(|index| match index {
        Index::Numeral(numeral) => numeral,
        Index::Symbol(symbol) => symbol.name,
    });

    format!("(_ {name} {})", join(indices))
}

fn join<S: Borrow<str>>(words: impl IntoIterator<Item = S>) -> String {
    words.into_iter().collect::<Vec<_>>().join(" ")
}
