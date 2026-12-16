//! Reading text into S-expressions.

use smtlex::{Atom, Problem, Sexps};

fn top_level(text: &str) -> usize {
    Sexps::read(text).expect("read").top().len()
}

fn error_at(text: &str) -> (usize, usize) {
    let error = Sexps::read(text).expect_err("an error");
    (error.position.line, error.position.column)
}

#[test]
fn quoted_symbols() {
    let sexps = Sexps::read("(|x| x |a b ( c|)").expect("read");
    let items = sexps.list(sexps.top()[0]).expect("a list");
    let names: Vec<_> = items.iter().map(|&item| sexps.symbol(item)).collect();

    assert_eq!(names, [Some("x"), Some("x"), Some("a b ( c")]);
    assert_eq!(sexps.word(items[0]), None);
    assert_eq!(sexps.word(items[1]), Some("x"));
}

#[test]
fn strings_and_comments() {
    let text = "(set-info :source \"a \"\" ( b\") ; ( not read\n(check-sat)";
    let sexps = Sexps::read(text).expect("read");
    let items = sexps.list(sexps.top()[0]).expect("a list");

    assert_eq!(sexps.top().len(), 2);
    assert_eq!(sexps.atom(items[1]), Some((Atom::Keyword, ":source")));
    assert_eq!(sexps.atom(items[2]), Some((Atom::String, "\"a \"\" ( b\"")));
}

#[test]
fn literals() {
    let sexps = Sexps::read("0 2.6 #x1F #b10 x.1").expect("read");
    let atoms: Vec<_> = sexps
        .top()
        .iter()
        .map(|&id| sexps.atom(id).expect("an atom"))
        .collect();

    assert_eq!(
        atoms,
        [
            (Atom::Numeral, "0"),
            (Atom::Decimal, "2.6"),
            (Atom::Hexadecimal, "#x1F"),
            (Atom::Binary, "#b10"),
            (Atom::Symbol, "x.1"),
        ]
    );
}

#[test]
fn nested() {
    let depth = 1_000_000;
    let text = format!("{}x{}", "(".repeat(depth), ")".repeat(depth));

    assert_eq!(top_level(&text), 1);
    assert_eq!(top_level("() (a) b"), 3);
}

#[test]
fn errors() {
    assert_eq!(error_at("(assert\n  (= x 01))"), (2, 8));
    assert_eq!(error_at("(a)\n{ (b)"), (2, 1));
    assert_eq!(error_at("(a))"), (1, 4));
    assert_eq!(error_at("(a\n (b)"), (1, 1));
    assert_eq!(error_at("(a \"b)"), (1, 4));
    assert_eq!(error_at("|a\\b|"), (1, 3));
    assert_eq!(error_at("12ab"), (1, 1));
    assert_eq!(error_at("1."), (1, 1));
    assert_eq!(error_at("#y"), (1, 1));
    assert_eq!(error_at(": x"), (1, 1));
    assert_eq!(error_at("(é é)"), (1, 2));
    assert_eq!(error_at("(x\n é)"), (2, 2));
}

#[test]
fn offsets() {
    let sexps = Sexps::read("(a\n  |b c|)").expect("read");
    let list = sexps.top()[0];
    let items = sexps.list(list).expect("a list");
    let error = sexps.error(items[1], Problem::Unsupported("b c".to_owned()));

    assert_eq!(
        [list, items[0], items[1]].map(|id| sexps.offset(id)),
        [0, 1, 5]
    );
    assert_eq!((error.position.line, error.position.column), (2, 3));
}
