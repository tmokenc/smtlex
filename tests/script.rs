//! Reading text into commands, terms and sorts.

use smtlex::{
    Command, Constant, Index, Problem, PropLiteral, Quantifier, Script, Sort, SortId, Term, TermId,
};

fn read(text: &str) -> Script<'_> {
    Script::read(text).expect("a script")
}

fn command<'s, 't>(script: &'s Script<'t>, index: usize) -> &'s Command<'t> {
    script.commands().nth(index).expect("a command").1
}

fn asserted(script: &Script) -> TermId {
    let commands = script.commands().map(|(_, command)| command);
    let assertions = commands.filter_map(|command| match command {
        Command::Assert(term) => Some(*term),
        _ => None,
    });

    assertions.last().expect("an assertion")
}

/// The term `id` written back as text.
fn text(script: &Script, id: TermId) -> String {
    match script.term(id) {
        Term::Constant(
            Constant::Numeral(text)
            | Constant::Decimal(text)
            | Constant::Hexadecimal(text)
            | Constant::Binary(text)
            | Constant::String(text),
        ) => (*text).to_owned(),
        Term::Identifier(identifier) => identifier.identifier.symbol.name.to_owned(),
        Term::Apply { function, args } => {
            let args = args.iter().map(|&arg| text(script, arg));
            let words: Vec<_> = [function.identifier.symbol.name.to_owned()]
                .into_iter()
                .chain(args)
                .collect();

            format!("({})", words.join(" "))
        }
        Term::Let { bindings, body } => {
            let bindings: Vec<_> = bindings
                .iter()
                .map(|binding| format!("({} {})", binding.symbol.name, text(script, binding.term)))
                .collect();

            format!("(let ({}) {})", bindings.join(" "), text(script, body))
        }
        _ => "?".to_owned(),
    }
}

fn sort_name<'t>(script: &Script<'t>, id: SortId) -> &'t str {
    script.sort(id).identifier.symbol.name
}

fn error(text: &str) -> (usize, usize, Problem) {
    let error = Script::read(text).expect_err("an error");
    (error.position.line, error.position.column, error.problem)
}

fn invalid_at(text: &str) -> (usize, usize) {
    let (line, column, problem) = error(text);
    assert!(matches!(problem, Problem::Invalid(_)), "{problem:?}");

    (line, column)
}

#[test]
fn terms() {
    let script = read("(assert (let ((a (+ 1 x)) (b #x1f)) (f a b \"s\" 2.5)))");

    assert_eq!(
        text(&script, asserted(&script)),
        "(let ((a (+ 1 x)) (b #x1f)) (f a b \"s\" 2.5))"
    );
}

#[test]
fn parts_come_first() {
    let script = read(
        "(declare-const x Int) (assert (forall ((y Int)) (! (and (> x y) (match x (((c d) d) (e (as e Int))))) :pattern ((f y)))))",
    );
    let mut texts = Vec::new();

    for (id, term) in script.terms() {
        let parts: Vec<TermId> = match term {
            Term::Apply { args, .. } => args.to_vec(),
            Term::Quantified { body, .. } => vec![body],
            Term::Annotated { term, .. } => vec![term],
            Term::Match { term, cases } => [term]
                .into_iter()
                .chain(cases.iter().map(|case| case.term))
                .collect(),
            _ => Vec::new(),
        };

        assert!(parts.iter().all(|&part| part < id));
        texts.push(text(&script, id));
    }

    assert_eq!(texts.len(), 10);
    assert_eq!(&texts[..4], ["x", "y", "(> x y)", "x"]);
    assert_eq!(usize::from(asserted(&script)), 9);
}

#[test]
fn binders() {
    let script = read(
        "(assert (exists ((x Int) (y (Array Int Bool))) (match l ((nil true) ((cons h t) false)))))",
    );
    let Term::Quantified {
        quantifier, vars, ..
    } = script.term(asserted(&script))
    else {
        panic!("a quantifier");
    };

    assert_eq!(quantifier, Quantifier::Exists);
    assert_eq!(vars[0].symbol.name, "x");
    assert_eq!(sort_name(&script, vars[0].sort), "Int");

    let Sort { identifier, args } = script.sort(vars[1].sort);
    assert!(args.iter().all(|&arg| arg < vars[1].sort));

    let args: Vec<_> = args.iter().map(|&arg| sort_name(&script, arg)).collect();
    assert_eq!(identifier.symbol.name, "Array");
    assert_eq!(args, ["Int", "Bool"]);

    let cases = script
        .terms()
        .find_map(|(_, term)| match term {
            Term::Match { cases, .. } => Some(cases),
            _ => None,
        })
        .expect("a match");

    let patterns: Vec<_> = cases
        .iter()
        .map(|case| {
            let vars = case.pattern.vars.iter().map(|var| var.name);

            [case.pattern.constructor.name]
                .into_iter()
                .chain(vars)
                .collect::<Vec<_>>()
        })
        .collect();
    assert_eq!(patterns, [vec!["nil"], vec!["cons", "h", "t"]]);
}

#[test]
fn identifiers() {
    let script = read("(assert ((_ extract 7 0) (as const (_ BitVec 8)) (_ bv5 8) ((_ f a) x)))");
    let Term::Apply { function, args } = script.term(asserted(&script)) else {
        panic!("an application");
    };

    let indices = &function.identifier.indices;
    assert_eq!(function.identifier.symbol.name, "extract");
    assert_eq!(**indices, [Index::Numeral("7"), Index::Numeral("0")]);

    let Term::Identifier(qualified) = script.term(args[0]) else {
        panic!("an identifier");
    };

    let sort = script.sort(qualified.sort.expect("a sort"));
    assert_eq!(qualified.identifier.symbol.name, "const");
    assert_eq!(sort.identifier.symbol.name, "BitVec");
    assert_eq!(*sort.identifier.indices, [Index::Numeral("8")]);
    assert!(matches!(script.term(args[1]), Term::Identifier(_)));

    let Term::Apply { function, .. } = script.term(args[2]) else {
        panic!("an application");
    };

    assert!(matches!(function.identifier.indices[0], Index::Symbol(symbol) if symbol.name == "a"));
}

#[test]
fn commands() {
    let text = "
        (set-logic ALL) (set-option :produce-models true) (set-info :status sat)
        (declare-sort U 1) (define-sort S (X) (U X)) (declare-fun f (Int Bool) Int)
        (declare-const |c d| Int) (define-fun g ((x Int)) Int (f x true))
        (define-fun-rec h ((x Int)) Int (h x))
        (define-funs-rec ((p ((x Int)) Bool) (q () Bool)) ((p x) q))
        (declare-datatype Pair (par (A B) ((pair (first A) (second B)))))
        (declare-datatypes ((List 1) (Unit 0)) ((par (T) ((nil) (cons (head T) (tail (List T))))) ((unit))))
        (push 2) (pop 1) (assert (! true :named n)) (check-sat) (check-sat-assuming (n (not m)))
        (get-value (c (g 1))) (get-model) (get-assertions) (get-assignment) (get-proof)
        (get-unsat-core) (get-unsat-assumptions) (get-info :name) (get-option :verbosity)
        (echo \"hi\") (reset-assertions) (reset) (exit) (unknown command after exit)";
    let script = read(text);

    assert_eq!(script.commands().len(), 30);
    assert_eq!(*command(&script, 29), Command::Exit);

    let Command::SetOption(option) = command(&script, 1) else {
        panic!("an option");
    };

    assert_eq!(option.keyword, ":produce-models");
    assert_eq!(
        script.sexps().symbol(option.value.expect("a value")),
        Some("true")
    );

    let Command::DeclareSort { symbol, arity } = command(&script, 3) else {
        panic!("a sort");
    };

    assert_eq!((symbol.name, *arity), ("U", 1));

    let Command::DeclareConst { symbol, .. } = command(&script, 6) else {
        panic!("a constant");
    };

    assert_eq!(symbol.name, "c d");

    let Command::DefineFunsRec(functions) = command(&script, 9) else {
        panic!("functions");
    };

    let defined: Vec<_> = functions
        .iter()
        .map(|function| function.symbol.name)
        .collect();

    assert_eq!(defined, ["p", "q"]);
    assert_eq!(functions[1].params.len(), 0);

    let Command::DeclareDatatypes(datatypes) = command(&script, 11) else {
        panic!("datatypes");
    };

    let list = &datatypes[0];
    assert_eq!(list.params[0].name, "T");
    assert_eq!(list.constructors[1].selectors[1].symbol.name, "tail");
    assert_eq!(datatypes[1].constructors[0].selectors.len(), 0);

    let Command::CheckSatAssuming(literals) = command(&script, 16) else {
        panic!("literals");
    };

    let literals: Vec<_> = literals
        .iter()
        .map(|PropLiteral { symbol, is_negated }| (symbol.name, *is_negated))
        .collect();

    assert_eq!(literals, [("n", false), ("m", true)]);
    assert_eq!(*command(&script, 26), Command::Echo("\"hi\""));
}

#[test]
fn errors() {
    assert_eq!(invalid_at("(assert)"), (1, 1));
    assert_eq!(invalid_at("assert"), (1, 1));
    assert_eq!(invalid_at("(check-sat)\n(frobnicate 1)"), (2, 1));
    assert_eq!(invalid_at("(declare-const let Int)"), (1, 16));
    assert_eq!(invalid_at("(assert (f))"), (1, 9));
    assert_eq!(invalid_at("(assert (let () x))"), (1, 14));
    assert_eq!(invalid_at("(assert (let ((x)) x))"), (1, 15));
    assert_eq!(invalid_at("(assert (! x))"), (1, 9));
    assert_eq!(invalid_at("(assert (! x y))"), (1, 14));
    assert_eq!(invalid_at("(assert (f :k))"), (1, 12));
    assert_eq!(invalid_at("(assert ((f x) y))"), (1, 10));
    assert_eq!(invalid_at("(declare-const x (Array))"), (1, 18));
    assert_eq!(invalid_at("(set-info :a 1 :b 2)"), (1, 1));
    assert_eq!(invalid_at("(declare-datatypes ((L 1)) (((nil))))"), (1, 29));

    let (line, column, problem) = error("(push 4294967296)");
    assert_eq!((line, column), (1, 7));
    assert!(matches!(problem, Problem::Unsupported(_)));

    read("(declare-const |let| Int) (assert (= |let| 0))");
}

#[test]
fn nested() {
    let depth = 1_000_000;
    let text = format!(
        "(assert {}true{})",
        "(not ".repeat(depth),
        ")".repeat(depth)
    );
    let script = read(&text);

    assert_eq!(script.terms().count(), depth + 1);
    assert_eq!(usize::from(asserted(&script)), depth);
}
