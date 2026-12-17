//! The S-expressions of a script, read into an arena without recursion.

use typed_index_collections::TiVec;

use crate::error::{Error, Problem};

/// A node of [`Sexps`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NodeId(u32);

id!(NodeId);

/// The kind of an atom.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Atom {
    /// A numeral such as `42`.
    Numeral,
    /// A decimal such as `2.6`.
    Decimal,
    /// A hexadecimal such as `#x1f`.
    Hexadecimal,
    /// A binary such as `#b101`.
    Binary,
    /// A string literal, such as `"say ""hi"""`.
    String,
    /// A symbol written plain, such as `x`.
    Symbol,
    /// A symbol written between bars, such as `|x y|`.
    QuotedSymbol,
    /// A keyword such as `:status`.
    Keyword,
}

/// A list or an atom of [`Sexps`], read in one lookup.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Sexp<'s, 't> {
    List(&'s [NodeId]),
    Atom(Atom, &'t str),
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Atom { atom: Atom, end: u32 },
    List { first: u32, len: u32 },
}

#[derive(Clone, Copy, Debug)]
struct Node {
    kind: Kind,
    start: u32,
}

/// The S-expressions of a text.
#[derive(Debug)]
pub struct Sexps<'t> {
    text: &'t str,
    nodes: TiVec<NodeId, Node>,
    /// The children of every list, those of one list in one run.
    children: Vec<NodeId>,
    top: Vec<NodeId>,
}

impl<'t> Sexps<'t> {
    /// The S-expressions of `text`.
    ///
    /// # Errors
    ///
    /// [`Invalid`](Problem::Invalid) for a character that starts no token, a
    /// malformed token, or unbalanced parentheses, and
    /// [`Unsupported`](Problem::Unsupported) for a text of 4 GiB or more.
    pub fn read(text: &'t str) -> Result<Sexps<'t>, Error> {
        if u32::try_from(text.len()).is_err() {
            let problem = Problem::Unsupported("a script of 4 GiB or more".to_owned());
            return Err(Error::new(text, 0, problem));
        }

        let mut sexps = Sexps {
            text,
            nodes: TiVec::new(),
            children: Vec::new(),
            top: Vec::new(),
        };
        // The nodes read whose list is not closed yet.
        let mut pending = Vec::new();
        let mut open: Vec<OpenList> = Vec::new();
        let mut lexer = Lexer { text, at: 0 };

        while let Some((start, token)) = lexer.token()? {
            let node = match token {
                Token::Open => {
                    open.push(OpenList {
                        first: pending.len(),
                        start,
                    });

                    continue;
                }
                Token::Close => {
                    let Some(list) = open.pop() else {
                        let problem = Problem::Invalid("a `)` that closes no list".to_owned());
                        return Err(Error::new(text, start, problem));
                    };

                    let first = sexps.children.len();
                    sexps.children.extend(pending.drain(list.first..));
                    let kind = Kind::List {
                        first: narrow(first),
                        len: narrow(sexps.children.len() - first),
                    };

                    Node {
                        kind,
                        start: narrow(list.start),
                    }
                }
                Token::Atom(atom) => Node {
                    kind: Kind::Atom {
                        atom,
                        end: narrow(lexer.at),
                    },
                    start: narrow(start),
                },
            };

            pending.push(sexps.nodes.push_and_get_key(node));
        }

        if let Some(list) = open.last() {
            let problem = Problem::Invalid("a `(` that is never closed".to_owned());
            return Err(Error::new(text, list.start, problem));
        }

        sexps.top = pending;

        Ok(sexps)
    }

    /// The S-expressions at the top of the text, in order.
    #[must_use]
    pub fn top(&self) -> &[NodeId] {
        &self.top
    }

    /// The items of a list, or `None` for an atom.
    #[must_use]
    pub fn list(&self, id: NodeId) -> Option<&[NodeId]> {
        match self.get(id) {
            Sexp::List(items) => Some(items),
            Sexp::Atom(..) => None,
        }
    }

    /// The kind and the text of an atom, or `None` for a list. The text of a
    /// quoted symbol is without its bars, and that of a string is as written.
    #[must_use]
    pub fn atom(&self, id: NodeId) -> Option<(Atom, &'t str)> {
        match self.get(id) {
            Sexp::Atom(atom, text) => Some((atom, text)),
            Sexp::List(_) => None,
        }
    }

    pub(crate) fn get(&self, id: NodeId) -> Sexp<'_, 't> {
        let node = self.nodes[id];

        match node.kind {
            Kind::List { first, len } => {
                Sexp::List(&self.children[first as usize..first as usize + len as usize])
            }
            Kind::Atom { atom, end } => {
                let span = if atom == Atom::QuotedSymbol {
                    node.start as usize + 1..end as usize - 1
                } else {
                    node.start as usize..end as usize
                };

                Sexp::Atom(atom, &self.text[span])
            }
        }
    }

    /// The text of a plain or quoted symbol.
    #[must_use]
    pub fn symbol(&self, id: NodeId) -> Option<&'t str> {
        match self.atom(id)? {
            (Atom::Symbol | Atom::QuotedSymbol, text) => Some(text),
            _ => None,
        }
    }

    /// The text of a plain symbol. Reserved words such as `let` are plain, and
    /// `|let|` is a symbol of its own.
    #[must_use]
    pub fn word(&self, id: NodeId) -> Option<&'t str> {
        match self.atom(id)? {
            (Atom::Symbol, text) => Some(text),
            _ => None,
        }
    }

    /// The byte offset where `id` starts.
    #[must_use]
    pub fn offset(&self, id: NodeId) -> usize {
        self.nodes[id].start as usize
    }

    /// The error `problem` at the start of `id`.
    #[must_use]
    pub fn error(&self, id: NodeId, problem: Problem) -> Error {
        Error::new(self.text, self.offset(id), problem)
    }
}

/// A list whose `)` is not read yet.
struct OpenList {
    /// The index of its first item in the pending nodes.
    first: usize,
    /// The offset of its `(`.
    start: usize,
}

/// A count or offset below 4 GiB, as the text is.
pub(crate) fn narrow(value: usize) -> u32 {
    u32::try_from(value).expect("offsets and counts stay below the length of the text")
}

enum Token {
    Open,
    Close,
    Atom(Atom),
}

/// Whether `byte` may be part of a plain symbol, which letters, digits and
/// `~!@$%^&*_-+=<>.?/` may be.
fn is_symbol_byte(byte: u8) -> bool {
    matches!(
        byte,
        b'a'..=b'z'
            | b'A'..=b'Z'
            | b'0'..=b'9'
            | b'~'
            | b'!'
            | b'@'
            | b'$'
            | b'%'
            | b'^'
            | b'&'
            | b'*'
            | b'_'
            | b'-'
            | b'+'
            | b'='
            | b'<'
            | b'>'
            | b'.'
            | b'?'
            | b'/'
    )
}

struct Lexer<'t> {
    text: &'t str,
    at: usize,
}

impl Lexer<'_> {
    /// The next token and the byte offset where it starts, or `None` at the end.
    fn token(&mut self) -> Result<Option<(usize, Token)>, Error> {
        self.skip_blanks();
        let start = self.at;
        let Some(&byte) = self.text.as_bytes().get(start) else {
            return Ok(None);
        };

        self.at += 1;

        let token = match byte {
            b'(' => Token::Open,
            b')' => Token::Close,
            b'|' => {
                let end = self.find(start, |byte| matches!(byte, b'|' | b'\\'), "quoted symbol")?;
                if self.text.as_bytes()[end] == b'\\' {
                    return Err(self.error(end, "a `\\` in a quoted symbol"));
                }

                self.at = end + 1;

                Token::Atom(Atom::QuotedSymbol)
            }
            b'"' => {
                // A doubled quote stands for one quote and goes on with the string.
                loop {
                    let end = self.find(start, |byte| byte == b'"', "string")?;
                    self.at = end + 1;
                    if self.text.as_bytes().get(self.at) != Some(&b'"') {
                        break;
                    }

                    self.at += 1;
                }

                Token::Atom(Atom::String)
            }
            b':' => {
                if self.skip(is_symbol_byte) == 0 {
                    return Err(self.error(start, "a keyword without a name"));
                }

                Token::Atom(Atom::Keyword)
            }
            b'#' => {
                let (atom, is_digit): (Atom, fn(u8) -> bool) =
                    match self.text.as_bytes().get(self.at) {
                        Some(b'x') => (Atom::Hexadecimal, |byte| byte.is_ascii_hexdigit()),
                        Some(b'b') => (Atom::Binary, |byte| matches!(byte, b'0' | b'1')),
                        _ => return Err(self.error(start, "a `#` that starts no literal")),
                    };

                self.at += 1;
                if self.skip(is_digit) == 0 {
                    return Err(self.error(start, "a literal without digits"));
                }

                self.end_of_literal(start)?;

                Token::Atom(atom)
            }
            b'0'..=b'9' => {
                let digits = 1 + self.skip(|byte| byte.is_ascii_digit());
                if byte == b'0' && digits > 1 {
                    return Err(self.error(start, "a numeral with a leading zero"));
                }

                let atom = if self.text.as_bytes().get(self.at) == Some(&b'.') {
                    self.at += 1;
                    if self.skip(|byte| byte.is_ascii_digit()) == 0 {
                        return Err(self.error(start, "a decimal without digits after the point"));
                    }

                    Atom::Decimal
                } else {
                    Atom::Numeral
                };

                self.end_of_literal(start)?;

                Token::Atom(atom)
            }
            _ if is_symbol_byte(byte) => {
                self.skip(is_symbol_byte);
                Token::Atom(Atom::Symbol)
            }
            _ => {
                let character = self.text[start..].chars().next().unwrap_or_default();

                return Err(self.error(
                    start,
                    format!("a character {character:?} that starts no token"),
                ));
            }
        };

        Ok(Some((start, token)))
    }

    /// Skips white space and comments.
    fn skip_blanks(&mut self) {
        loop {
            self.skip(|byte| matches!(byte, b' ' | b'\t' | b'\n' | b'\r'));
            if self.text.as_bytes().get(self.at) != Some(&b';') {
                return;
            }

            self.skip(|byte| !matches!(byte, b'\n' | b'\r'));
        }
    }

    /// Skips the bytes that `accept`, and returns how many there were.
    fn skip(&mut self, accept: impl Fn(u8) -> bool) -> usize {
        let count = self.text.as_bytes()[self.at..]
            .iter()
            .take_while(|&&byte| accept(byte))
            .count();

        self.at += count;

        count
    }

    /// The offset of the next byte that `stop` accepts, which ends the `what`
    /// that starts at `start`.
    fn find(&self, start: usize, stop: impl Fn(u8) -> bool, what: &str) -> Result<usize, Error> {
        self.text.as_bytes()[self.at..]
            .iter()
            .position(|&byte| stop(byte))
            .map(|index| self.at + index)
            .ok_or_else(|| self.error(start, format!("a {what} that never ends")))
    }

    /// Checks that a numeric literal is not followed by the bytes of a symbol,
    /// as in `12ab`.
    fn end_of_literal(&self, start: usize) -> Result<(), Error> {
        match self.text.as_bytes().get(self.at) {
            Some(&byte) if is_symbol_byte(byte) || byte == b'#' => {
                Err(self.error(start, "a literal followed by symbol characters"))
            }
            _ => Ok(()),
        }
    }

    fn error(&self, offset: usize, message: impl Into<String>) -> Error {
        Error::new(self.text, offset, Problem::Invalid(message.into()))
    }
}
