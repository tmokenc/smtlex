//! Errors with their position in the text.

use std::fmt;

/// Where an error is in the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Position {
    /// The byte offset.
    pub offset: usize,
    /// The line, counted from 1.
    pub line: usize,
    /// The column in characters, counted from 1.
    pub column: usize,
}

impl Position {
    /// The position of the byte `offset` of `text`.
    ///
    /// # Panics
    ///
    /// If `offset` is not at a character boundary of `text`.
    #[must_use]
    pub fn new(text: &str, offset: usize) -> Position {
        let before = &text[..offset];
        let line_start = before.rfind('\n').map_or(0, |newline| newline + 1);

        Position {
            offset,
            line: before.matches('\n').count() + 1,
            column: before[line_start..].chars().count() + 1,
        }
    }
}

impl fmt::Display for Position {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}, column {}", self.line, self.column)
    }
}

/// An error in a script.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{position}: {problem}")]
pub struct Error {
    /// Where the problem is.
    pub position: Position,
    /// What it is.
    pub problem: Problem,
}

impl Error {
    /// The error `problem` at the byte `offset` of `text`.
    pub(crate) fn new(text: &str, offset: usize, problem: Problem) -> Error {
        Error {
            position: Position::new(text, offset),
            problem,
        }
    }
}

/// What is wrong with a script.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Problem {
    /// The text is not valid SMT-LIB.
    #[error("{0}")]
    Invalid(String),
    /// Valid SMT-LIB that is not supported.
    #[error("unsupported: {0}")]
    Unsupported(String),
}
