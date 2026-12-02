//! Turns source text into tokens. Indentation is handled afterwards by
//! [`super::layout`].

use super::{Error, R};

#[derive(Debug, Clone, PartialEq)]
pub enum StrPart {
    Lit(String),
    /// Raw text between `{` and `}`, and where it starts.
    Hole(String, u32, u32),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    Int(i64),
    Float(f64),
    Str(Vec<StrPart>),
    Char(char),
    Ident(String),
    Upper(String),
    // keywords
    If,
    Then,
    Else,
    Match,
    Enum,
    And,
    Or,
    Not,
    In,
    As,
    True,
    False,
    // punctuation
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    HashBrace,
    Comma,
    Semi,
    Colon,
    Assign,
    EqEq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    PlusPlus,
    DotDot,
    DotDotEq,
    Dot,
    Arrow,
    Pipe,
    Compose,
    Question,
    Underscore,
    Caret,
    // produced by the layout pass
    Newline,
    Indent,
    Dedent,
    Eof,
}

impl Tok {
    /// Tokens that can end an operand (used to tell `a -1` from `a-1`).
    pub fn ends_atom(&self) -> bool {
        use Tok::*;
        matches!(
            self,
            Int(_) | Float(_) | Str(_) | Char(_) | Ident(_) | Upper(_) | True | False | RParen
                | RBracket | RBrace | Question | Underscore
        )
    }

    pub fn is_binop(&self) -> bool {
        use Tok::*;
        matches!(
            self,
            Plus | Minus | Star | Slash | Percent | PlusPlus | EqEq | Ne | Lt | Le | Gt | Ge | And
                | Or | In | Pipe | Compose | DotDot | DotDotEq
        )
    }

    pub fn describe(&self) -> String {
        use Tok::*;
        let s = match self {
            Int(n) => return format!("`{n}`"),
            Float(x) => return format!("`{x}`"),
            Str(_) => return "a string".into(),
            Char(c) => return format!("`{c:?}`"),
            Ident(s) | Upper(s) => return format!("`{s}`"),
            Newline => return "end of line".into(),
            Indent => return "an indented block".into(),
            Dedent => return "end of block".into(),
            Eof => return "end of file".into(),
            If => "if",
            Then => "then",
            Else => "else",
            Match => "match",
            Enum => "enum",
            And => "and",
            Or => "or",
            Not => "not",
            In => "in",
            As => "as",
            True => "true",
            False => "false",
            LParen => "(",
            RParen => ")",
            LBracket => "[",
            RBracket => "]",
            LBrace => "{",
            RBrace => "}",
            HashBrace => "#{",
            Comma => ",",
            Semi => ";",
            Colon => ":",
            Assign => "=",
            EqEq => "==",
            Ne => "!=",
            Lt => "<",
            Le => "<=",
            Gt => ">",
            Ge => ">=",
            Plus => "+",
            Minus => "-",
            Star => "*",
            Slash => "/",
            Percent => "%",
            PlusPlus => "++",
            DotDot => "..",
            DotDotEq => "..=",
            Dot => ".",
            Arrow => "->",
            Pipe => "|",
            Compose => ">>",
            Question => "?",
            Underscore => "_",
            Caret => "^",
        };
        format!("`{s}`")
    }
}

#[derive(Debug, Clone)]
pub struct Token {
    pub tok: Tok,
    pub line: u32,
    /// 0-based column (characters).
    pub col: u32,
    /// Line the token ends on (differs from `line` only for odd cases).
    pub end_line: u32,
    /// Whether whitespace (or the start of a line) comes right before it.
    pub space_before: bool,
}

pub fn lex(src: &str) -> R<Vec<Token>> {
    lex_at(src, 1, 0)
}

/// Lexes `src` as if it started at `line`/`col` (used for string holes).
pub fn lex_at(src: &str, line: u32, col: u32) -> R<Vec<Token>> {
    let mut lx = Lx { cs: src.chars().collect(), i: 0, line, col };
    let mut toks: Vec<Token> = Vec::new();
    let mut space = true;
    let mut line_start = true;
    while let Some(c) = lx.peek(0) {
        if c == '\n' {
            lx.bump();
            space = true;
            line_start = true;
            continue;
        }
        if c == '\t' && line_start {
            return Err(Error::new("tabs are not allowed in indentation; use spaces")
                .at(lx.line, lx.col));
        }
        if c.is_whitespace() {
            lx.bump();
            space = true;
            continue;
        }
        if c == '/' && lx.peek(1) == Some('/') {
            while lx.peek(0).is_some_and(|c| c != '\n') {
                lx.bump();
            }
            continue;
        }
        line_start = false;
        let (tl, tc) = (lx.line, lx.col);
        let prev_ends_atom = toks.last().is_some_and(|t| t.tok.ends_atom());
        let prev_dot = toks.last().is_some_and(|t| t.tok == Tok::Dot);
        let negative = c == '-'
            && lx.peek(1).is_some_and(|d| d.is_ascii_digit())
            && (space || !prev_ends_atom);
        let tok = if c.is_ascii_digit() || negative {
            lx.number(prev_dot)?
        } else if c == '"' {
            lx.string()?
        } else if c == '\'' {
            lx.char_lit()?
        } else if c.is_alphabetic() || c == '_' {
            lx.ident()
        } else {
            lx.op()?
        };
        toks.push(Token { tok, line: tl, col: tc, end_line: lx.line, space_before: space });
        space = false;
    }
    Ok(toks)
}

struct Lx {
    cs: Vec<char>,
    i: usize,
    line: u32,
    col: u32,
}

impl Lx {
    fn peek(&self, k: usize) -> Option<char> {
        self.cs.get(self.i + k).copied()
    }

    fn bump(&mut self) -> char {
        let c = self.cs[self.i];
        self.i += 1;
        if c == '\n' {
            self.line += 1;
            self.col = 0;
        } else {
            self.col += 1;
        }
        c
    }

    fn err(&self, msg: &str) -> Error {
        Error::new(msg).at(self.line, self.col)
    }

    fn number(&mut self, after_dot: bool) -> R<Tok> {
        let mut s = String::new();
        if self.peek(0) == Some('-') {
            s.push(self.bump());
        }
        self.digits(&mut s);
        // `1..10` is a range, and `x.0.1` is two tuple indexes, not a float.
        if !after_dot && self.peek(0) == Some('.') && self.peek(1).is_some_and(|c| c.is_ascii_digit())
        {
            s.push(self.bump());
            self.digits(&mut s);
            return s.parse().map(Tok::Float).map_err(|_| self.err("bad float literal"));
        }
        s.parse().map(Tok::Int).map_err(|_| self.err("integer literal is too large for 64 bits"))
    }

    fn digits(&mut self, s: &mut String) {
        while let Some(c) = self.peek(0) {
            if c.is_ascii_digit() {
                s.push(self.bump());
            } else if c == '_' && self.peek(1).is_some_and(|d| d.is_ascii_digit()) {
                self.bump();
            } else {
                break;
            }
        }
    }

    fn escape(&mut self) -> R<char> {
        let Some(c) = self.peek(0) else { return Err(self.err("unfinished escape")) };
        self.bump();
        Ok(match c {
            'n' => '\n',
            't' => '\t',
            'r' => '\r',
            '0' => '\0',
            '\\' | '"' | '\'' | '{' | '}' => c,
            _ => return Err(self.err(&format!("unknown escape `\\{c}`"))),
        })
    }

    fn string(&mut self) -> R<Tok> {
        self.bump(); // opening quote
        let mut parts = Vec::new();
        let mut cur = String::new();
        loop {
            let c = match self.peek(0) {
                None | Some('\n') => return Err(self.err("unterminated string")),
                Some(c) => c,
            };
            self.bump();
            match c {
                '"' => break,
                '\\' => cur.push(self.escape()?),
                '{' if self.peek(0) == Some('{') => {
                    self.bump();
                    cur.push('{');
                }
                '}' if self.peek(0) == Some('}') => {
                    self.bump();
                    cur.push('}');
                }
                '{' => {
                    let (hl, hc) = (self.line, self.col);
                    let mut depth = 1;
                    let mut raw = String::new();
                    loop {
                        let c = match self.peek(0) {
                            None | Some('\n') => return Err(self.err("unclosed `{` in string")),
                            Some(c) => c,
                        };
                        self.bump();
                        if c == '{' {
                            depth += 1;
                        } else if c == '}' {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        raw.push(c);
                    }
                    if !cur.is_empty() {
                        parts.push(StrPart::Lit(std::mem::take(&mut cur)));
                    }
                    parts.push(StrPart::Hole(raw, hl, hc));
                }
                c => cur.push(c),
            }
        }
        if !cur.is_empty() || parts.is_empty() {
            parts.push(StrPart::Lit(cur));
        }
        Ok(Tok::Str(parts))
    }

    fn char_lit(&mut self) -> R<Tok> {
        self.bump(); // opening quote
        let c = match self.peek(0) {
            None | Some('\n') => return Err(self.err("unterminated char literal")),
            Some('\\') => {
                self.bump();
                self.escape()?
            }
            Some(c) => {
                self.bump();
                c
            }
        };
        if self.peek(0) != Some('\'') {
            return Err(self.err("char literal must hold exactly one character (use \"...\" for strings)"));
        }
        self.bump();
        Ok(Tok::Char(c))
    }

    fn ident(&mut self) -> Tok {
        let mut s = String::new();
        while let Some(c) = self.peek(0) {
            if c.is_alphanumeric() || c == '_' {
                s.push(self.bump());
            } else {
                break;
            }
        }
        match s.as_str() {
            "_" => Tok::Underscore,
            "if" => Tok::If,
            "then" => Tok::Then,
            "else" => Tok::Else,
            "match" => Tok::Match,
            "enum" => Tok::Enum,
            "and" => Tok::And,
            "or" => Tok::Or,
            "not" => Tok::Not,
            "in" => Tok::In,
            "as" => Tok::As,
            "true" => Tok::True,
            "false" => Tok::False,
            _ if s.starts_with(char::is_uppercase) => Tok::Upper(s),
            _ => Tok::Ident(s),
        }
    }

    fn op(&mut self) -> R<Tok> {
        let (l, c0) = (self.line, self.col);
        let c = self.bump();
        let n = self.peek(0);
        let two = |lx: &mut Lx, t: Tok| {
            lx.bump();
            Ok(t)
        };
        match (c, n) {
            ('=', Some('=')) => two(self, Tok::EqEq),
            ('!', Some('=')) => two(self, Tok::Ne),
            ('<', Some('=')) => two(self, Tok::Le),
            ('>', Some('=')) => two(self, Tok::Ge),
            ('>', Some('>')) => two(self, Tok::Compose),
            ('+', Some('+')) => two(self, Tok::PlusPlus),
            ('-', Some('>')) => two(self, Tok::Arrow),
            ('#', Some('{')) => two(self, Tok::HashBrace),
            ('.', Some('.')) => {
                self.bump();
                if self.peek(0) == Some('=') {
                    self.bump();
                    Ok(Tok::DotDotEq)
                } else {
                    Ok(Tok::DotDot)
                }
            }
            ('(', _) => Ok(Tok::LParen),
            (')', _) => Ok(Tok::RParen),
            ('[', _) => Ok(Tok::LBracket),
            (']', _) => Ok(Tok::RBracket),
            ('{', _) => Ok(Tok::LBrace),
            ('}', _) => Ok(Tok::RBrace),
            (',', _) => Ok(Tok::Comma),
            (';', _) => Ok(Tok::Semi),
            (':', _) => Ok(Tok::Colon),
            ('=', _) => Ok(Tok::Assign),
            ('<', _) => Ok(Tok::Lt),
            ('>', _) => Ok(Tok::Gt),
            ('+', _) => Ok(Tok::Plus),
            ('-', _) => Ok(Tok::Minus),
            ('*', _) => Ok(Tok::Star),
            ('/', _) => Ok(Tok::Slash),
            ('%', _) => Ok(Tok::Percent),
            ('.', _) => Ok(Tok::Dot),
            ('|', _) => Ok(Tok::Pipe),
            ('?', _) => Ok(Tok::Question),
            ('^', _) => Ok(Tok::Caret),
            _ => Err(Error::new(format!("unexpected character `{c}`")).at(l, c0)),
        }
    }
}
