//! Prints the S-expressions of a text as an indented tree, without reading them
//! as SMT-LIB commands.
//!
//! Run it with `cargo run --example sexps [file.smt2]`.

use std::error::Error;
use std::process::ExitCode;
use std::{env, fs};

use smtlex::{NodeId, Sexps};

const SAMPLE: &str = r#"(set-info :source |a quoted symbol|)
(echo "say ""hi""")
(assert (> x #b101 2.5))
"#;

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

    let sexps = Sexps::read(&text)?;
    let mut stack: Vec<(NodeId, usize)> = sexps.top().iter().rev().map(|&node| (node, 0)).collect();

    while let Some((node, depth)) = stack.pop() {
        let indent = "  ".repeat(depth);

        if let Some(items) = sexps.list(node) {
            println!("{indent}list of {}", items.len());
            stack.extend(items.iter().rev().map(|&item| (item, depth + 1)));
        } else if let Some((atom, text)) = sexps.atom(node) {
            println!("{indent}{atom:?} {text}");
        }
    }

    Ok(())
}
