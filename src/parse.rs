//! The reading of commands, terms and sorts from S-expressions, without
//! recursion.
//!
//! A term or sort is read in two steps. The first reads it and plans its parts,
//! which it holds by their positions among its parts. The parts are read next,
//! and the second step puts their ids in place of the positions and gives the
//! item its own id, so every part gets a smaller id than the item that holds it.
//! The term parts of an application are its arguments, which then go to the end
//! of the run of all arguments.

use typed_index_collections::TiVec;

use crate::error::{Error, Problem};
use crate::script::{
    Attribute, Binding, Command, Constant, Constructor, Datatype, FunctionDef, Identifier, Index,
    MatchCase, Pattern, PropLiteral, QualIdentifier, Quantifier, Script, Selector, Sort, SortId,
    SortedVar, Stored, Symbol, TermId,
};
use crate::sexp::{Atom, NodeId, Sexp, Sexps, narrow};

#[derive(Debug)]
enum Task {
    Term(NodeId),
    Sort(NodeId),
    /// Gives the innermost term read its id, once its parts have theirs.
    FinishTerm(Frame),
    FinishSort(Frame),
}

/// How many finished parts were waiting for their items when an item was read.
#[derive(Clone, Copy, Debug, Default)]
struct Frame {
    terms: usize,
    sorts: usize,
}

/// How many parts the item being read has planned.
#[derive(Debug, Default)]
struct Planned {
    terms: usize,
    sorts: usize,
}

/// The finished parts whose items are not finished, those of one item in a run
/// at the end.
#[derive(Debug, Default)]
struct Finished {
    terms: Vec<TermId>,
    sorts: Vec<SortId>,
}

#[derive(Debug)]
pub(crate) struct Parser<'s, 't> {
    sexps: &'s Sexps<'t>,
    terms: TiVec<TermId, Stored<'t>>,
    term_nodes: TiVec<TermId, NodeId>,
    args: Vec<TermId>,
    sorts: TiVec<SortId, Sort<'t>>,
    sort_nodes: TiVec<SortId, NodeId>,
    tasks: Vec<Task>,
    planned: Planned,
    /// The terms and sorts read whose parts are not finished, innermost last.
    reading_terms: Vec<(NodeId, Stored<'t>)>,
    reading_sorts: Vec<(NodeId, Sort<'t>)>,
    finished: Finished,
}

impl<'t> Parser<'_, 't> {
    pub(crate) fn read(sexps: Sexps<'t>) -> Result<Script<'t>, Error> {
        let mut parser = Parser {
            sexps: &sexps,
            terms: TiVec::new(),
            term_nodes: TiVec::new(),
            args: Vec::new(),
            sorts: TiVec::new(),
            sort_nodes: TiVec::new(),
            tasks: Vec::new(),
            planned: Planned::default(),
            reading_terms: Vec::new(),
            reading_sorts: Vec::new(),
            finished: Finished::default(),
        };
        let mut commands = Vec::new();

        for &node in sexps.top() {
            let command = parser.read_command(node)?;
            let is_exit = matches!(command, Command::Exit);
            commands.push((node, command));
            if is_exit {
                break;
            }
        }

        Ok(Script {
            commands,
            terms: parser.terms,
            term_nodes: parser.term_nodes,
            args: parser.args,
            sorts: parser.sorts,
            sort_nodes: parser.sort_nodes,
            sexps,
        })
    }

    /// The command `node`, with its parts read.
    fn read_command(&mut self, node: NodeId) -> Result<Command<'t>, Error> {
        let mut command = self.command(node)?;
        self.schedule(0);
        self.read_parts()?;
        self.parts(Frame::default()).command(&mut command);
        self.finished.terms.clear();
        self.finished.sorts.clear();

        Ok(command)
    }

    /// Reads the parts planned, and their parts in turn.
    fn read_parts(&mut self) -> Result<(), Error> {
        while let Some(task) = self.tasks.pop() {
            match task {
                Task::Term(node) => {
                    let frame = self.frame();
                    let start = self.tasks.len();
                    let term = self.term(node)?;

                    if self.tasks.len() == start {
                        self.finish_term(node, term);
                    } else {
                        self.reading_terms.push((node, term));
                        self.schedule(start);
                        self.tasks.insert(start, Task::FinishTerm(frame));
                    }
                }
                Task::Sort(node) => {
                    let frame = self.frame();
                    let start = self.tasks.len();
                    let sort = self.sort(node)?;

                    if self.tasks.len() == start {
                        self.finish_sort(node, sort);
                    } else {
                        self.reading_sorts.push((node, sort));
                        self.schedule(start);
                        self.tasks.insert(start, Task::FinishSort(frame));
                    }
                }
                Task::FinishTerm(frame) => {
                    let (node, mut term) = self.reading_terms.pop().expect("a term read");
                    self.parts(frame).term(&mut term);

                    if let Stored::Apply { args, .. } = &mut term {
                        let parts = &self.finished.terms[frame.terms..];
                        let start = narrow(self.args.len());
                        self.args.extend_from_slice(parts);
                        *args = start..narrow(self.args.len());
                    }

                    self.truncate(frame);
                    self.finish_term(node, term);
                }
                Task::FinishSort(frame) => {
                    let (node, mut sort) = self.reading_sorts.pop().expect("a sort read");
                    self.parts(frame).sort(&mut sort);
                    self.truncate(frame);
                    self.finish_sort(node, sort);
                }
            }
        }

        Ok(())
    }

    /// Gives the term `node`, whose parts have their ids, its own.
    fn finish_term(&mut self, node: NodeId, term: Stored<'t>) {
        self.term_nodes.push(node);
        let id = self.terms.push_and_get_key(term);
        self.finished.terms.push(id);
    }

    fn finish_sort(&mut self, node: NodeId, sort: Sort<'t>) {
        self.sort_nodes.push(node);
        let id = self.sorts.push_and_get_key(sort);
        self.finished.sorts.push(id);
    }

    /// Plans the term `node`, and returns its position among the term parts.
    fn plan_term(&mut self, node: NodeId) -> TermId {
        self.tasks.push(Task::Term(node));
        self.planned.terms += 1;

        TermId::from(self.planned.terms - 1)
    }

    /// Plans the sort `node`, and returns its position among the sort parts.
    fn plan_sort(&mut self, node: NodeId) -> SortId {
        self.tasks.push(Task::Sort(node));
        self.planned.sorts += 1;

        SortId::from(self.planned.sorts - 1)
    }

    /// Turns the parts planned since `start` around, so the first is read first.
    fn schedule(&mut self, start: usize) {
        self.tasks[start..].reverse();
        self.planned = Planned::default();
    }

    fn frame(&self) -> Frame {
        Frame {
            terms: self.finished.terms.len(),
            sorts: self.finished.sorts.len(),
        }
    }

    /// The parts of the item read at `frame`.
    fn parts(&self, frame: Frame) -> Parts<'_> {
        Parts {
            terms: &self.finished.terms[frame.terms..],
            sorts: &self.finished.sorts[frame.sorts..],
        }
    }

    fn truncate(&mut self, frame: Frame) {
        self.finished.terms.truncate(frame.terms);
        self.finished.sorts.truncate(frame.sorts);
    }

    fn command(&mut self, node: NodeId) -> Result<Command<'t>, Error> {
        let sexps = self.sexps;
        let items = sexps.list(node).unwrap_or_default();
        let Some(name) = items.first().and_then(|&head| sexps.word(head)) else {
            return Err(invalid(sexps, node, "expected a command"));
        };

        let command = match (name, &items[1..]) {
            ("assert", &[term]) => Command::Assert(self.plan_term(term)),
            ("check-sat", []) => Command::CheckSat,
            ("check-sat-assuming", &[literals]) => {
                Command::CheckSatAssuming(self.items(literals, Parser::prop_literal)?)
            }
            ("declare-const", &[symbol, sort]) => Command::DeclareConst {
                symbol: self.symbol(symbol)?,
                sort: self.plan_sort(sort),
            },
            ("declare-datatype", &[symbol, datatype]) => {
                let symbol = self.symbol(symbol)?;
                Command::DeclareDatatype(self.datatype(symbol, None, datatype)?)
            }
            ("declare-datatypes", &[sorts, datatypes]) => {
                Command::DeclareDatatypes(self.datatypes(sorts, datatypes)?)
            }
            ("declare-fun", &[symbol, params, sort]) => Command::DeclareFun {
                symbol: self.symbol(symbol)?,
                params: self.items(params, |this, param| Ok(this.plan_sort(param)))?,
                sort: self.plan_sort(sort),
            },
            ("declare-sort", &[symbol, arity]) => Command::DeclareSort {
                symbol: self.symbol(symbol)?,
                arity: self.numeral(arity)?,
            },
            ("define-fun", &[symbol, params, sort, body]) => {
                Command::DefineFun(self.function(symbol, params, sort, body)?)
            }
            ("define-fun-rec", &[symbol, params, sort, body]) => {
                Command::DefineFunRec(self.function(symbol, params, sort, body)?)
            }
            ("define-funs-rec", &[declarations, bodies]) => {
                Command::DefineFunsRec(self.functions(declarations, bodies)?)
            }
            ("define-sort", &[symbol, params, sort]) => Command::DefineSort {
                symbol: self.symbol(symbol)?,
                params: self.items(params, |this, param| this.symbol(param))?,
                sort: self.plan_sort(sort),
            },
            ("echo", &[string]) => Command::Echo(self.atom(string, Atom::String, "a string")?),
            ("exit", []) => Command::Exit,
            ("get-assertions", []) => Command::GetAssertions,
            ("get-assignment", []) => Command::GetAssignment,
            ("get-info", &[flag]) => {
                Command::GetInfo(self.atom(flag, Atom::Keyword, "a keyword")?)
            }
            ("get-model", []) => Command::GetModel,
            ("get-option", &[option]) => {
                Command::GetOption(self.atom(option, Atom::Keyword, "a keyword")?)
            }
            ("get-proof", []) => Command::GetProof,
            ("get-unsat-assumptions", []) => Command::GetUnsatAssumptions,
            ("get-unsat-core", []) => Command::GetUnsatCore,
            ("get-value", &[terms]) => {
                Command::GetValue(
                    self.nonempty(terms, "terms", |this, term| Ok(this.plan_term(term)))?,
                )
            }
            ("pop", &[count]) => Command::Pop(self.numeral(count)?),
            ("push", &[count]) => Command::Push(self.numeral(count)?),
            ("reset", []) => Command::Reset,
            ("reset-assertions", []) => Command::ResetAssertions,
            ("set-info", attribute @ [_, ..]) => Command::SetInfo(self.attribute(node, attribute)?),
            ("set-logic", &[symbol]) => Command::SetLogic(self.symbol(symbol)?),
            ("set-option", attribute @ [_, ..]) => {
                Command::SetOption(self.attribute(node, attribute)?)
            }
            _ if is_command(name) => {
                return Err(invalid(sexps, node, format!("wrong operands of `{name}`")));
            }
            _ => return Err(invalid(sexps, node, format!("unknown command `{name}`"))),
        };

        Ok(command)
    }

    fn term(&mut self, node: NodeId) -> Result<Stored<'t>, Error> {
        let sexps = self.sexps;
        let items = match sexps.get(node) {
            Sexp::Atom(atom, text) => return self.atom_term(node, atom, text),
            Sexp::List(items) => items,
        };

        let Some((&head, operands)) = items.split_first() else {
            return Err(invalid(sexps, node, "an empty list is not a term"));
        };

        let function = match sexps.get(head) {
            Sexp::Atom(Atom::Symbol, "let") => {
                let &[bindings, body] = operands else {
                    return Err(invalid(sexps, node, "a `let` has bindings and a body"));
                };

                return Ok(Stored::Let {
                    bindings: self.nonempty(bindings, "bindings", Parser::binding)?,
                    body: self.plan_term(body),
                });
            }
            Sexp::Atom(Atom::Symbol, word @ ("forall" | "exists")) => {
                let &[vars, body] = operands else {
                    return Err(invalid(
                        sexps,
                        node,
                        "a quantifier has variables and a body",
                    ));
                };

                let quantifier = if word == "forall" {
                    Quantifier::Forall
                } else {
                    Quantifier::Exists
                };

                return Ok(Stored::Quantified {
                    quantifier,
                    vars: self.nonempty(vars, "variables", Parser::sorted_var)?,
                    body: self.plan_term(body),
                });
            }
            Sexp::Atom(Atom::Symbol, "match") => {
                let &[term, cases] = operands else {
                    return Err(invalid(sexps, node, "a `match` has a term and cases"));
                };

                return Ok(Stored::Match {
                    term: self.plan_term(term),
                    cases: self.nonempty(cases, "cases", Parser::case)?,
                });
            }
            Sexp::Atom(Atom::Symbol, "!") => {
                let [term, attributes @ ..] = operands else {
                    return Err(invalid(sexps, node, "an annotation has a term"));
                };

                if attributes.is_empty() {
                    return Err(invalid(sexps, node, "an annotation has attributes"));
                }

                return Ok(Stored::Annotated {
                    term: self.plan_term(*term),
                    attributes: self.attributes(attributes)?,
                });
            }
            Sexp::Atom(Atom::Symbol, "_" | "as") => {
                return self.qual_identifier(node, items).map(Stored::Identifier);
            }
            Sexp::Atom(atom, text) => plain(self.symbol_of(head, atom, text)?),
            Sexp::List(head_items) => self.qual_identifier(head, head_items)?,
        };

        if operands.is_empty() {
            return Err(invalid(sexps, node, "an application has arguments"));
        }

        for &arg in operands {
            self.plan_term(arg);
        }

        Ok(Stored::Apply {
            function,
            args: 0..0,
        })
    }

    fn atom_term(&self, node: NodeId, atom: Atom, text: &'t str) -> Result<Stored<'t>, Error> {
        let constant = match atom {
            Atom::Numeral => Constant::Numeral(text),
            Atom::Decimal => Constant::Decimal(text),
            Atom::Hexadecimal => Constant::Hexadecimal(text),
            Atom::Binary => Constant::Binary(text),
            Atom::String => Constant::String(text),
            Atom::Keyword => return Err(invalid(self.sexps, node, "a keyword is not a term")),
            Atom::Symbol | Atom::QuotedSymbol => {
                return Ok(Stored::Identifier(plain(self.symbol_of(node, atom, text)?)));
            }
        };

        Ok(Stored::Constant(constant))
    }

    fn sort(&mut self, node: NodeId) -> Result<Sort<'t>, Error> {
        let sexps = self.sexps;

        let items = match sexps.get(node) {
            Sexp::Atom(atom, text) => {
                return Ok(Sort {
                    identifier: Identifier {
                        symbol: self.symbol_of(node, atom, text)?,
                        indices: Box::default(),
                    },
                    args: Box::default(),
                });
            }
            Sexp::List(items) => items,
        };

        match items.split_first() {
            Some((&head, args)) if sexps.word(head) != Some("_") => {
                if args.is_empty() {
                    return Err(invalid(sexps, node, "expected a sort"));
                }

                let identifier = self.identifier(head)?;
                let args = args.iter().map(|&arg| self.plan_sort(arg));

                Ok(Sort {
                    identifier,
                    args: args.collect(),
                })
            }
            _ => Ok(Sort {
                identifier: self.indexed(node, items)?,
                args: Box::default(),
            }),
        }
    }

    /// The list `node` of `items`, `(as identifier sort)` or `(_ symbol index+)`.
    fn qual_identifier(
        &mut self,
        node: NodeId,
        items: &[NodeId],
    ) -> Result<QualIdentifier<'t>, Error> {
        let sexps = self.sexps;

        if items.first().and_then(|&head| sexps.word(head)) != Some("as") {
            return Ok(QualIdentifier {
                identifier: self.indexed(node, items)?,
                sort: None,
                node,
            });
        }

        let &[_, identifier, sort] = items else {
            return Err(invalid(sexps, node, "an `as` has an identifier and a sort"));
        };

        Ok(QualIdentifier {
            identifier: self.identifier(identifier)?,
            sort: Some(self.plan_sort(sort)),
            node,
        })
    }

    /// `node`, a symbol or `(_ symbol index+)`.
    fn identifier(&self, node: NodeId) -> Result<Identifier<'t>, Error> {
        match self.sexps.get(node) {
            Sexp::Atom(atom, text) => Ok(Identifier {
                symbol: self.symbol_of(node, atom, text)?,
                indices: Box::default(),
            }),
            Sexp::List(items) => self.indexed(node, items),
        }
    }

    /// The list `node` of `items`, `(_ symbol index+)`.
    fn indexed(&self, node: NodeId, items: &[NodeId]) -> Result<Identifier<'t>, Error> {
        let sexps = self.sexps;
        let [underscore, symbol, indices @ ..] = items else {
            return Err(invalid(sexps, node, "expected an identifier"));
        };

        if sexps.word(*underscore) != Some("_") || indices.is_empty() {
            return Err(invalid(sexps, node, "expected an identifier"));
        }

        let indices = indices.iter().map(|&index| match sexps.get(index) {
            Sexp::Atom(Atom::Numeral, text) => Ok(Index::Numeral(text)),
            _ => self.symbol(index).map(Index::Symbol),
        });

        Ok(Identifier {
            symbol: self.symbol(*symbol)?,
            indices: indices.collect::<Result<_, _>>()?,
        })
    }

    fn symbol(&self, node: NodeId) -> Result<Symbol<'t>, Error> {
        match self.sexps.get(node) {
            Sexp::Atom(atom, text) => self.symbol_of(node, atom, text),
            Sexp::List(_) => Err(invalid(self.sexps, node, "expected a symbol")),
        }
    }

    /// The symbol `node`, an atom of kind `atom` with the text `text`.
    fn symbol_of(&self, node: NodeId, atom: Atom, text: &'t str) -> Result<Symbol<'t>, Error> {
        match atom {
            Atom::Symbol if is_reserved(text) => {
                let message = format!("the reserved word `{text}` is not a symbol");
                Err(invalid(self.sexps, node, message))
            }
            Atom::Symbol | Atom::QuotedSymbol => Ok(Symbol { name: text, node }),
            _ => Err(invalid(self.sexps, node, "expected a symbol")),
        }
    }

    /// The text of the atom `node` of kind `atom`, which the error calls `what`.
    fn atom(&self, node: NodeId, atom: Atom, what: &str) -> Result<&'t str, Error> {
        match self.sexps.atom(node) {
            Some((found, text)) if found == atom => Ok(text),
            _ => Err(invalid(self.sexps, node, format!("expected {what}"))),
        }
    }

    fn numeral(&self, node: NodeId) -> Result<u32, Error> {
        let text = self.atom(node, Atom::Numeral, "a numeral")?;

        text.parse().map_err(|_| {
            let problem = Problem::Unsupported("a numeral of 2^32 and more".to_owned());
            self.sexps.error(node, problem)
        })
    }

    /// The items of the list `node`, each read by `item`.
    fn items<T>(
        &mut self,
        node: NodeId,
        mut item: impl FnMut(&mut Self, NodeId) -> Result<T, Error>,
    ) -> Result<Box<[T]>, Error> {
        let items = self
            .sexps
            .list(node)
            .ok_or_else(|| invalid(self.sexps, node, "expected a list"))?;

        items.iter().map(|&node| item(self, node)).collect()
    }

    /// The [`items`](Parser::items) of a list of `what` that is not empty.
    fn nonempty<T>(
        &mut self,
        node: NodeId,
        what: &str,
        item: impl FnMut(&mut Self, NodeId) -> Result<T, Error>,
    ) -> Result<Box<[T]>, Error> {
        if self.sexps.list(node).is_none_or(<[_]>::is_empty) {
            let message = format!("expected a list of {what}");
            return Err(invalid(self.sexps, node, message));
        }

        self.items(node, item)
    }

    /// The `N` items of the list `node`, which the error calls `what`.
    fn exactly<const N: usize>(&self, node: NodeId, what: &str) -> Result<[NodeId; N], Error> {
        self.sexps
            .list(node)
            .and_then(|items| <[NodeId; N]>::try_from(items).ok())
            .ok_or_else(|| invalid(self.sexps, node, format!("expected {what}")))
    }

    fn binding(&mut self, node: NodeId) -> Result<Binding<'t>, Error> {
        let [symbol, term] = self.exactly(node, "a binding `(symbol term)`")?;

        Ok(Binding {
            symbol: self.symbol(symbol)?,
            term: self.plan_term(term),
            node,
        })
    }

    fn sorted_var(&mut self, node: NodeId) -> Result<SortedVar<'t>, Error> {
        let [symbol, sort] = self.exactly(node, "a variable `(symbol sort)`")?;

        Ok(SortedVar {
            symbol: self.symbol(symbol)?,
            sort: self.plan_sort(sort),
            node,
        })
    }

    fn case(&mut self, node: NodeId) -> Result<MatchCase<'t>, Error> {
        let [pattern, term] = self.exactly(node, "a case `(pattern term)`")?;

        let pattern = match self.sexps.list(pattern) {
            None => Pattern {
                constructor: self.symbol(pattern)?,
                vars: Box::default(),
            },
            Some([constructor, vars @ ..]) if !vars.is_empty() => Pattern {
                constructor: self.symbol(*constructor)?,
                vars: vars
                    .iter()
                    .map(|&var| self.symbol(var))
                    .collect::<Result<_, _>>()?,
            },
            Some(_) => return Err(invalid(self.sexps, pattern, "expected a pattern")),
        };

        Ok(MatchCase {
            pattern,
            term: self.plan_term(term),
        })
    }

    /// The attributes `items`, each a keyword and the value after it, if any.
    fn attributes(&self, items: &[NodeId]) -> Result<Box<[Attribute<'t>]>, Error> {
        let sexps = self.sexps;
        let is_keyword = |node| matches!(sexps.atom(node), Some((Atom::Keyword, _)));
        let mut items = items.iter().copied().peekable();
        let mut attributes = Vec::new();

        while let Some(node) = items.next() {
            let keyword = self.atom(node, Atom::Keyword, "a keyword")?;
            let value = items.next_if(|&value| !is_keyword(value));
            attributes.push(Attribute {
                keyword,
                value,
                node,
            });
        }

        Ok(attributes.into_boxed_slice())
    }

    /// The one attribute `items` of the command `node`.
    fn attribute(&self, node: NodeId, items: &[NodeId]) -> Result<Attribute<'t>, Error> {
        match *self.attributes(items)? {
            [attribute] => Ok(attribute),
            _ => Err(invalid(self.sexps, node, "expected one attribute")),
        }
    }

    fn prop_literal(&mut self, node: NodeId) -> Result<PropLiteral<'t>, Error> {
        let Some(items) = self.sexps.list(node) else {
            return Ok(PropLiteral {
                symbol: self.symbol(node)?,
                is_negated: false,
            });
        };

        match *items {
            [not, symbol] if self.sexps.word(not) == Some("not") => Ok(PropLiteral {
                symbol: self.symbol(symbol)?,
                is_negated: true,
            }),
            _ => Err(invalid(
                self.sexps,
                node,
                "expected a symbol or `(not symbol)`",
            )),
        }
    }

    fn function(
        &mut self,
        symbol: NodeId,
        params: NodeId,
        sort: NodeId,
        body: NodeId,
    ) -> Result<FunctionDef<'t>, Error> {
        Ok(FunctionDef {
            symbol: self.symbol(symbol)?,
            params: self.items(params, Parser::sorted_var)?,
            sort: self.plan_sort(sort),
            body: self.plan_term(body),
        })
    }

    /// The functions of `define-funs-rec`, from their declarations and bodies.
    fn functions(
        &mut self,
        declarations: NodeId,
        bodies: NodeId,
    ) -> Result<Box<[FunctionDef<'t>]>, Error> {
        let sexps = self.sexps;
        let declared = sexps.list(declarations).unwrap_or_default();
        let defined = sexps.list(bodies).unwrap_or_default();
        if declared.is_empty() || declared.len() != defined.len() {
            let message = "expected as many function declarations as bodies";
            return Err(invalid(sexps, declarations, message));
        }

        declared
            .iter()
            .zip(defined)
            .map(|(&declaration, &body)| {
                let [symbol, params, sort] =
                    self.exactly(declaration, "a declaration `(symbol (var*) sort)`")?;

                self.function(symbol, params, sort, body)
            })
            .collect()
    }

    /// The datatype `symbol` of `node`, which must have `arity` parameters if
    /// that is given.
    fn datatype(
        &mut self,
        symbol: Symbol<'t>,
        arity: Option<u32>,
        node: NodeId,
    ) -> Result<Datatype<'t>, Error> {
        let sexps = self.sexps;

        let (params, constructors) = match *sexps.list(node).unwrap_or_default() {
            [par, params, constructors] if sexps.word(par) == Some("par") => {
                let params = self.nonempty(params, "parameters", |this, param| this.symbol(param));
                (params?, constructors)
            }
            _ => (Box::default(), node),
        };

        if let Some(arity) = arity
            && params.len() != arity as usize
        {
            let message = format!("`{}` takes {arity} parameters", symbol.name);
            return Err(invalid(sexps, node, message));
        }

        Ok(Datatype {
            symbol,
            params,
            constructors: self.nonempty(constructors, "constructors", Parser::constructor)?,
        })
    }

    /// The datatypes of `declare-datatypes`, from their sorts and declarations.
    fn datatypes(
        &mut self,
        sorts: NodeId,
        datatypes: NodeId,
    ) -> Result<Box<[Datatype<'t>]>, Error> {
        let sexps = self.sexps;
        let declared = sexps.list(sorts).unwrap_or_default();
        let defined = sexps.list(datatypes).unwrap_or_default();
        if declared.is_empty() || declared.len() != defined.len() {
            return Err(invalid(sexps, sorts, "expected as many sorts as datatypes"));
        }

        declared
            .iter()
            .zip(defined)
            .map(|(&sort, &datatype)| {
                let [symbol, arity] = self.exactly(sort, "a sort `(symbol arity)`")?;
                let symbol = self.symbol(symbol)?;
                let arity = self.numeral(arity)?;

                self.datatype(symbol, Some(arity), datatype)
            })
            .collect()
    }

    fn constructor(&mut self, node: NodeId) -> Result<Constructor<'t>, Error> {
        let sexps = self.sexps;
        let Some((&symbol, selectors)) = sexps.list(node).and_then(<[_]>::split_first) else {
            return Err(invalid(sexps, node, "expected a constructor"));
        };

        let symbol = self.symbol(symbol)?;
        let selectors = selectors.iter().map(|&selector| {
            let [symbol, sort] = self.exactly(selector, "a selector `(symbol sort)`")?;

            Ok(Selector {
                symbol: self.symbol(symbol)?,
                sort: self.plan_sort(sort),
            })
        });

        Ok(Constructor {
            symbol,
            selectors: selectors.collect::<Result<_, Error>>()?,
        })
    }
}

/// The ids of the parts of one item, by their positions in it.
struct Parts<'a> {
    terms: &'a [TermId],
    sorts: &'a [SortId],
}

impl Parts<'_> {
    fn term_id(&self, id: &mut TermId) {
        *id = self.terms[usize::from(*id)];
    }

    fn sort_id(&self, id: &mut SortId) {
        *id = self.sorts[usize::from(*id)];
    }

    fn term(&self, term: &mut Stored) {
        match term {
            Stored::Constant(_) => {}
            Stored::Identifier(identifier) => self.qual_identifier(identifier),
            Stored::Apply { function, .. } => self.qual_identifier(function),
            Stored::Let { bindings, body } => {
                for binding in bindings {
                    self.term_id(&mut binding.term);
                }

                self.term_id(body);
            }
            Stored::Quantified { vars, body, .. } => {
                for var in vars {
                    self.sort_id(&mut var.sort);
                }

                self.term_id(body);
            }
            Stored::Match { term, cases } => {
                self.term_id(term);
                for case in cases {
                    self.term_id(&mut case.term);
                }
            }
            Stored::Annotated { term, .. } => self.term_id(term),
        }
    }

    fn qual_identifier(&self, identifier: &mut QualIdentifier) {
        if let Some(sort) = &mut identifier.sort {
            self.sort_id(sort);
        }
    }

    fn sort(&self, sort: &mut Sort) {
        sort.args.iter_mut().for_each(|arg| self.sort_id(arg));
    }

    fn command(&self, command: &mut Command) {
        match command {
            Command::Assert(term) => self.term_id(term),
            Command::DeclareConst { sort, .. } | Command::DefineSort { sort, .. } => {
                self.sort_id(sort);
            }
            Command::DeclareDatatype(datatype) => self.datatype(datatype),
            Command::DeclareDatatypes(datatypes) => {
                for datatype in datatypes {
                    self.datatype(datatype);
                }
            }
            Command::DeclareFun { params, sort, .. } => {
                params.iter_mut().for_each(|param| self.sort_id(param));
                self.sort_id(sort);
            }
            Command::DefineFun(function) | Command::DefineFunRec(function) => {
                self.function(function);
            }
            Command::DefineFunsRec(functions) => {
                for function in functions {
                    self.function(function);
                }
            }
            Command::GetValue(terms) => terms.iter_mut().for_each(|term| self.term_id(term)),
            Command::CheckSat
            | Command::CheckSatAssuming(_)
            | Command::DeclareSort { .. }
            | Command::Echo(_)
            | Command::Exit
            | Command::GetAssertions
            | Command::GetAssignment
            | Command::GetInfo(_)
            | Command::GetModel
            | Command::GetOption(_)
            | Command::GetProof
            | Command::GetUnsatAssumptions
            | Command::GetUnsatCore
            | Command::Pop(_)
            | Command::Push(_)
            | Command::Reset
            | Command::ResetAssertions
            | Command::SetInfo(_)
            | Command::SetLogic(_)
            | Command::SetOption(_) => {}
        }
    }

    fn function(&self, function: &mut FunctionDef) {
        for param in &mut function.params {
            self.sort_id(&mut param.sort);
        }

        self.sort_id(&mut function.sort);
        self.term_id(&mut function.body);
    }

    fn datatype(&self, datatype: &mut Datatype) {
        datatype
            .constructors
            .iter_mut()
            .flat_map(|constructor| &mut constructor.selectors)
            .for_each(|selector| self.sort_id(&mut selector.sort));
    }
}

/// The identifier `symbol`, without indices or a sort.
fn plain(symbol: Symbol<'_>) -> QualIdentifier<'_> {
    QualIdentifier {
        identifier: Identifier {
            symbol,
            indices: Box::default(),
        },
        sort: None,
        node: symbol.node,
    }
}

fn invalid(sexps: &Sexps, node: NodeId, message: impl Into<String>) -> Error {
    sexps.error(node, Problem::Invalid(message.into()))
}

fn is_command(name: &str) -> bool {
    matches!(
        name,
        "assert"
            | "check-sat"
            | "check-sat-assuming"
            | "declare-const"
            | "declare-datatype"
            | "declare-datatypes"
            | "declare-fun"
            | "declare-sort"
            | "define-fun"
            | "define-fun-rec"
            | "define-funs-rec"
            | "define-sort"
            | "echo"
            | "exit"
            | "get-assertions"
            | "get-assignment"
            | "get-info"
            | "get-model"
            | "get-option"
            | "get-proof"
            | "get-unsat-assumptions"
            | "get-unsat-core"
            | "get-value"
            | "pop"
            | "push"
            | "reset"
            | "reset-assertions"
            | "set-info"
            | "set-logic"
            | "set-option"
    )
}

/// Whether `name` is a reserved word, which is no symbol when written plain.
fn is_reserved(name: &str) -> bool {
    is_command(name)
        || matches!(
            name,
            "!" | "_"
                | "as"
                | "BINARY"
                | "DECIMAL"
                | "exists"
                | "forall"
                | "HEXADECIMAL"
                | "let"
                | "match"
                | "NUMERAL"
                | "par"
                | "STRING"
        )
}
