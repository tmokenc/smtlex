//! Scripts read into commands, terms and sorts.

use std::ops::Range;

use typed_index_collections::TiVec;

use crate::error::Error;
use crate::parse::Parser;
use crate::sexp::{NodeId, Sexps};

/// A term of a [`Script`]. The terms that a term holds have smaller ids, so the
/// terms by ascending id come after the terms that they hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TermId(u32);

/// A sort of a [`Script`]. The sorts that a sort holds have smaller ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SortId(u32);

id!(TermId);
id!(SortId);

/// A script read into its commands, terms and sorts.
#[derive(Debug)]
pub struct Script<'t> {
    pub(crate) sexps: Sexps<'t>,
    pub(crate) commands: Vec<(NodeId, Command<'t>)>,
    pub(crate) terms: TiVec<TermId, Stored<'t>>,
    pub(crate) term_nodes: TiVec<TermId, NodeId>,
    /// The arguments of the applications, those of each in a run.
    pub(crate) args: Vec<TermId>,
    pub(crate) sorts: TiVec<SortId, Sort<'t>>,
    pub(crate) sort_nodes: TiVec<SortId, NodeId>,
}

impl<'t> Script<'t> {
    /// The script `text`, up to its `exit` command.
    ///
    /// # Errors
    ///
    /// The first error of [`Sexps::read`], or [`Invalid`](crate::Problem::Invalid)
    /// for a command that is not SMT-LIB 2.6 and
    /// [`Unsupported`](crate::Problem::Unsupported) for a numeral of a command
    /// that is 2^32 or more.
    pub fn read(text: &'t str) -> Result<Script<'t>, Error> {
        Parser::read(Sexps::read(text)?)
    }

    /// The S-expressions of the text, which hold the nodes.
    #[must_use]
    pub fn sexps(&self) -> &Sexps<'t> {
        &self.sexps
    }

    /// The commands in order, each with its node.
    pub fn commands(&self) -> impl ExactSizeIterator<Item = (NodeId, &Command<'t>)> {
        self.commands.iter().map(|(node, command)| (*node, command))
    }

    /// The term `id`.
    #[must_use]
    pub fn term(&self, id: TermId) -> Term<'_> {
        self.view(&self.terms[id])
    }

    /// The node of the term `id`.
    #[must_use]
    pub fn term_node(&self, id: TermId) -> NodeId {
        self.term_nodes[id]
    }

    /// The terms by ascending id.
    pub fn terms(&self) -> impl DoubleEndedIterator<Item = (TermId, Term<'_>)> {
        self.terms
            .iter_enumerated()
            .map(|(id, stored)| (id, self.view(stored)))
    }

    fn view<'a>(&'a self, stored: &'a Stored<'t>) -> Term<'a> {
        match stored {
            Stored::Constant(constant) => Term::Constant(*constant),
            Stored::Identifier(identifier) => Term::Identifier(identifier),
            Stored::Apply { function, args } => Term::Apply {
                function,
                args: &self.args[args.start as usize..args.end as usize],
            },
            Stored::Let { bindings, body } => Term::Let {
                bindings,
                body: *body,
            },
            Stored::Quantified {
                quantifier,
                vars,
                body,
            } => Term::Quantified {
                quantifier: *quantifier,
                vars,
                body: *body,
            },
            Stored::Match { term, cases } => Term::Match { term: *term, cases },
            Stored::Annotated { term, attributes } => Term::Annotated {
                term: *term,
                attributes,
            },
        }
    }

    /// The sort `id`.
    #[must_use]
    pub fn sort(&self, id: SortId) -> &Sort<'t> {
        &self.sorts[id]
    }

    /// The node of the sort `id`.
    #[must_use]
    pub fn sort_node(&self, id: SortId) -> NodeId {
        self.sort_nodes[id]
    }

    /// The sorts by ascending id.
    pub fn sorts(&self) -> impl DoubleEndedIterator<Item = (SortId, &Sort<'t>)> {
        self.sorts.iter_enumerated()
    }
}

/// A plain or quoted symbol.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Symbol<'t> {
    /// The name, without the bars of a quoted symbol.
    pub name: &'t str,
    /// The node of the symbol.
    pub node: NodeId,
}

/// A literal as written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Constant<'t> {
    /// `42`
    Numeral(&'t str),
    /// `2.6`
    Decimal(&'t str),
    /// `#x1f`
    Hexadecimal(&'t str),
    /// `#b101`
    Binary(&'t str),
    /// `"say ""hi"""`
    String(&'t str),
}

/// An index of an identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Index<'t> {
    /// A numeral as written.
    Numeral(&'t str),
    /// A symbol.
    Symbol(Symbol<'t>),
}

/// A symbol, or an indexed one `(_ symbol index+)`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Identifier<'t> {
    /// The symbol, which is indexed if there are indices.
    pub symbol: Symbol<'t>,
    /// The indices, or none for a plain symbol.
    pub indices: Box<[Index<'t>]>,
}

/// An identifier, or one with a sort `(as identifier sort)`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct QualIdentifier<'t> {
    /// The identifier.
    pub identifier: Identifier<'t>,
    /// The sort of `as`, if given.
    pub sort: Option<SortId>,
    /// The node of the identifier, or of the `as`.
    pub node: NodeId,
}

/// An identifier, applied to sorts `(identifier sort+)` if it has arguments.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Sort<'t> {
    /// The identifier of the sort.
    pub identifier: Identifier<'t>,
    /// The sorts it is applied to, or none.
    pub args: Box<[SortId]>,
}

/// A term, borrowed from its [`Script`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Term<'a> {
    /// A literal.
    Constant(Constant<'a>),
    /// A constant or a variable.
    Identifier(&'a QualIdentifier<'a>),
    /// `(function arg+)`
    Apply {
        /// The function applied.
        function: &'a QualIdentifier<'a>,
        /// The arguments, at least one.
        args: &'a [TermId],
    },
    /// `(let (binding+) body)`
    Let {
        /// The bindings, at least one.
        bindings: &'a [Binding<'a>],
        /// The term in which the bindings hold.
        body: TermId,
    },
    /// `(forall (var+) body)` or `(exists (var+) body)`
    Quantified {
        /// Whether it is `forall` or `exists`.
        quantifier: Quantifier,
        /// The bound variables, at least one.
        vars: &'a [SortedVar<'a>],
        /// The term quantified.
        body: TermId,
    },
    /// `(match term (case+))`
    Match {
        /// The term matched.
        term: TermId,
        /// The cases in order, at least one.
        cases: &'a [MatchCase<'a>],
    },
    /// `(! term attribute+)`
    Annotated {
        /// The term annotated.
        term: TermId,
        /// The attributes, at least one.
        attributes: &'a [Attribute<'a>],
    },
}

/// A term as a [`Script`] keeps it, the arguments of an application in a run of
/// the arguments of all.
#[derive(Debug)]
pub(crate) enum Stored<'t> {
    Constant(Constant<'t>),
    Identifier(QualIdentifier<'t>),
    Apply {
        function: QualIdentifier<'t>,
        args: Range<u32>,
    },
    Let {
        bindings: Box<[Binding<'t>]>,
        body: TermId,
    },
    Quantified {
        quantifier: Quantifier,
        vars: Box<[SortedVar<'t>]>,
        body: TermId,
    },
    Match {
        term: TermId,
        cases: Box<[MatchCase<'t>]>,
    },
    Annotated {
        term: TermId,
        attributes: Box<[Attribute<'t>]>,
    },
}

/// The quantifier of a [`Quantified`](Term::Quantified) term.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Quantifier {
    /// `forall`
    Forall,
    /// `exists`
    Exists,
}

/// A binding `(symbol term)` of a `let`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Binding<'t> {
    /// The name bound.
    pub symbol: Symbol<'t>,
    /// The term bound to the name.
    pub term: TermId,
    /// The node of the binding.
    pub node: NodeId,
}

/// A variable `(symbol sort)` of a quantifier or a function.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SortedVar<'t> {
    /// The name of the variable.
    pub symbol: Symbol<'t>,
    /// The sort of the variable.
    pub sort: SortId,
    /// The node of the variable.
    pub node: NodeId,
}

/// A case `(pattern term)` of a `match`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MatchCase<'t> {
    /// The pattern that the case matches.
    pub pattern: Pattern<'t>,
    /// The term of the case.
    pub term: TermId,
}

/// A symbol, or a constructor applied to variables `(constructor var+)`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Pattern<'t> {
    /// The constructor, or the variable of a pattern without arguments.
    pub constructor: Symbol<'t>,
    /// The variables of the arguments, or none.
    pub vars: Box<[Symbol<'t>]>,
}

/// A keyword and its value, if it has one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Attribute<'t> {
    /// The keyword as written, such as `:named`.
    pub keyword: &'t str,
    /// The S-expression of the value.
    pub value: Option<NodeId>,
    /// The node of the keyword.
    pub node: NodeId,
}

/// A command. Strings and keywords are as written.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Command<'t> {
    /// `(assert term)`
    Assert(TermId),
    /// `(check-sat)`
    CheckSat,
    /// `(check-sat-assuming (literal*))`
    CheckSatAssuming(Box<[PropLiteral<'t>]>),
    /// `(declare-const symbol sort)`
    DeclareConst {
        /// The name of the constant.
        symbol: Symbol<'t>,
        /// The sort of the constant.
        sort: SortId,
    },
    /// `(declare-datatype symbol datatype)`
    DeclareDatatype(Datatype<'t>),
    /// `(declare-datatypes ((symbol arity)+) (datatype+))`
    DeclareDatatypes(Box<[Datatype<'t>]>),
    /// `(declare-fun symbol (param*) sort)`
    DeclareFun {
        /// The name of the function.
        symbol: Symbol<'t>,
        /// The sorts of the parameters.
        params: Box<[SortId]>,
        /// The sort of the result.
        sort: SortId,
    },
    /// `(declare-sort symbol arity)`
    DeclareSort {
        /// The name of the sort.
        symbol: Symbol<'t>,
        /// The number of parameters.
        arity: u32,
    },
    /// `(define-fun symbol (var*) sort body)`
    DefineFun(FunctionDef<'t>),
    /// `(define-fun-rec symbol (var*) sort body)`
    DefineFunRec(FunctionDef<'t>),
    /// `(define-funs-rec ((symbol (var*) sort)+) (body+))`
    DefineFunsRec(Box<[FunctionDef<'t>]>),
    /// `(define-sort symbol (param*) sort)`
    DefineSort {
        /// The name of the sort.
        symbol: Symbol<'t>,
        /// The names of the parameters.
        params: Box<[Symbol<'t>]>,
        /// The sort that it stands for.
        sort: SortId,
    },
    /// `(echo string)`
    Echo(&'t str),
    /// `(exit)`
    Exit,
    /// `(get-assertions)`
    GetAssertions,
    /// `(get-assignment)`
    GetAssignment,
    /// `(get-info keyword)`
    GetInfo(&'t str),
    /// `(get-model)`
    GetModel,
    /// `(get-option keyword)`
    GetOption(&'t str),
    /// `(get-proof)`
    GetProof,
    /// `(get-unsat-assumptions)`
    GetUnsatAssumptions,
    /// `(get-unsat-core)`
    GetUnsatCore,
    /// `(get-value (term+))`
    GetValue(Box<[TermId]>),
    /// `(pop count)`
    Pop(u32),
    /// `(push count)`
    Push(u32),
    /// `(reset)`
    Reset,
    /// `(reset-assertions)`
    ResetAssertions,
    /// `(set-info attribute)`
    SetInfo(Attribute<'t>),
    /// `(set-logic symbol)`
    SetLogic(Symbol<'t>),
    /// `(set-option attribute)`
    SetOption(Attribute<'t>),
}

impl Command<'_> {
    /// The name of the command, such as `assert`.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Command::Assert(_) => "assert",
            Command::CheckSat => "check-sat",
            Command::CheckSatAssuming(_) => "check-sat-assuming",
            Command::DeclareConst { .. } => "declare-const",
            Command::DeclareDatatype(_) => "declare-datatype",
            Command::DeclareDatatypes(_) => "declare-datatypes",
            Command::DeclareFun { .. } => "declare-fun",
            Command::DeclareSort { .. } => "declare-sort",
            Command::DefineFun(_) => "define-fun",
            Command::DefineFunRec(_) => "define-fun-rec",
            Command::DefineFunsRec(_) => "define-funs-rec",
            Command::DefineSort { .. } => "define-sort",
            Command::Echo(_) => "echo",
            Command::Exit => "exit",
            Command::GetAssertions => "get-assertions",
            Command::GetAssignment => "get-assignment",
            Command::GetInfo(_) => "get-info",
            Command::GetModel => "get-model",
            Command::GetOption(_) => "get-option",
            Command::GetProof => "get-proof",
            Command::GetUnsatAssumptions => "get-unsat-assumptions",
            Command::GetUnsatCore => "get-unsat-core",
            Command::GetValue(_) => "get-value",
            Command::Pop(_) => "pop",
            Command::Push(_) => "push",
            Command::Reset => "reset",
            Command::ResetAssertions => "reset-assertions",
            Command::SetInfo(_) => "set-info",
            Command::SetLogic(_) => "set-logic",
            Command::SetOption(_) => "set-option",
        }
    }
}

/// A symbol or its negation `(not symbol)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PropLiteral<'t> {
    /// The symbol.
    pub symbol: Symbol<'t>,
    /// Whether it is `(not symbol)`.
    pub is_negated: bool,
}

/// A datatype, `(constructor+)` or `(par (param+) (constructor+))`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Datatype<'t> {
    /// The name of the datatype.
    pub symbol: Symbol<'t>,
    /// The sort parameters, or none.
    pub params: Box<[Symbol<'t>]>,
    /// The constructors, at least one.
    pub constructors: Box<[Constructor<'t>]>,
}

/// A constructor `(symbol selector*)` of a datatype.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Constructor<'t> {
    /// The name of the constructor.
    pub symbol: Symbol<'t>,
    /// The selectors, or none.
    pub selectors: Box<[Selector<'t>]>,
}

/// A selector `(symbol sort)` of a constructor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Selector<'t> {
    /// The name of the selector.
    pub symbol: Symbol<'t>,
    /// The sort of the field.
    pub sort: SortId,
}

/// A function of `define-fun`, `define-fun-rec` or `define-funs-rec`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FunctionDef<'t> {
    /// The name of the function.
    pub symbol: Symbol<'t>,
    /// The parameters.
    pub params: Box<[SortedVar<'t>]>,
    /// The sort of the result.
    pub sort: SortId,
    /// The term that defines the function.
    pub body: TermId,
}
