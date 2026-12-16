//! Reads SMT-LIB 2.6 text into S-expressions, without recursion. A quoted
//! symbol `|x|` is the same symbol as `x`.
//!
//! ```
//! use smtlex::Sexps;
//!
//! let sexps = Sexps::read("(assert (> |x y| 0)) ; a comment")?;
//! let [command] = sexps.top() else { panic!("one command") };
//! let items = sexps.list(*command).expect("a list");
//! assert_eq!(sexps.symbol(items[0]), Some("assert"));
//! let atom = sexps.list(items[1]).expect("a list")[1];
//! assert_eq!(sexps.symbol(atom), Some("x y"));
//! # Ok::<(), smtlex::Error>(())
//! ```

mod error;
mod sexp;

pub use crate::error::{Error, Position, Problem};
pub use crate::sexp::{Atom, NodeId, Sexps};
