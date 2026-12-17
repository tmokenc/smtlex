# smtlex

A non-recursive SMT-LIB 2.6 parser. It reads a script into its commands, terms and sorts, or only into [S-expressions](https://en.wikipedia.org/wiki/S-expression), the nested lists of atoms that SMT-LIB is written in. Every item keeps its position in the text.

```toml
[dependencies]
smtlex = "0.2"
```

```rust
use smtlex::{Command, Script, Term};

let script = Script::read("(declare-const x Int) (assert (> x 0))")?;

for (_, command) in script.commands() {
    if let Command::Assert(term) = command
        && let Term::Apply { function, args } = script.term(*term)
    {
        println!("{} of {} terms", function.identifier.symbol.name, args.len());
    }
}
```

The terms that a term holds have smaller ids, so a pass over `script.terms()` meets them first. One vector indexed by the ids then maps a script into your own types.

The [examples](examples) print the S-expressions of a text as a tree (`sexps`), list the commands of a script with the signatures they declare (`script`), and evaluate assertions over literals in one bottom-up pass (`eval`). Run one with `cargo run --example eval`, optionally followed by `-- file.smt2`.

## License

GPL-3.0
