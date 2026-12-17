//! Reads SMT-LIB 2.6 scripts without recursion, into commands, terms and sorts
//! with [`Script`], or into plain S-expressions with [`Sexps`]. Each item keeps
//! its node, which gives its position in the text. A quoted symbol `|x|` is the
//! same symbol as `x`.
//!
//! ```
//! use smtlex::{Script, Term};
//!
//! let script = Script::read("(declare-const x Int) (assert (> (+ x 1) 0))")?;
//! let mut depths = Vec::new();
//! for (_, term) in script.terms() {
//!     let depth = match term {
//!         Term::Apply { args, .. } => args.iter().map(|&arg| depths[usize::from(arg)]).max(),
//!         _ => None,
//!     };
//!     depths.push(depth.unwrap_or(0) + 1);
//! }
//!
//! assert_eq!(depths, [1, 1, 2, 1, 3]);
//! # Ok::<(), smtlex::Error>(())
//! ```

/// Converts an id to and from its index.
macro_rules! id {
    ($id:ident) => {
        impl From<usize> for $id {
            fn from(index: usize) -> $id {
                $id(u32::try_from(index).expect("fewer items than bytes of text"))
            }
        }

        impl From<$id> for usize {
            fn from(id: $id) -> usize {
                id.0 as usize
            }
        }
    };
}

mod error;
mod parse;
mod script;
mod sexp;

pub use crate::error::{Error, Position, Problem};
pub use crate::script::{
    Attribute, Binding, Command, Constant, Constructor, Datatype, FunctionDef, Identifier, Index,
    MatchCase, Pattern, PropLiteral, QualIdentifier, Quantifier, Script, Selector, Sort, SortId,
    SortedVar, Symbol, Term, TermId,
};
pub use crate::sexp::{Atom, NodeId, Sexps};
