# smtlex

A non-recursive SMT-LIB 2.6 parser. It reads a script into [S-expressions](https://en.wikipedia.org/wiki/S-expression), the nested lists of atoms that SMT-LIB is written in, each keeping its position in the text.

```toml
[dependencies]
smtlex = "0.1"
```

```rust
let sexps = smtlex::Sexps::read("(declare-const x Int) (assert (> x 0))")?;

for &command in sexps.top() {
    let items = sexps.list(command).unwrap_or_default();
    println!("{:?}", items.first().and_then(|&head| sexps.symbol(head)));
}
```

## License

GPL-3.0
