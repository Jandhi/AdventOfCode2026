//! Nog: a small, mostly functional language for Advent of Code.
//! The language is described in `lang/SPEC.md`.
//!
//! Pipeline: [`lexer`] → [`layout`] (indentation → block tokens) → [`parser`]
//! (AST) → [`interp`] (tree-walking evaluator, with the standard library in
//! [`builtins`]).

#![allow(clippy::mutable_key_type)] // values hold functions with memo caches; their hash/eq never use those

mod ast;
mod builtins;
mod interp;
mod layout;
mod lexer;
mod parser;
mod value;

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::path::PathBuf;
use std::rc::Rc;

pub use interp::Interp;
pub use value::Value;

/// A parse or runtime error, with the source position it happened at.
#[derive(Debug, Clone)]
pub struct Error {
    pub msg: String,
    /// 1-based line; 0 when unknown.
    pub line: u32,
    /// 0-based column.
    pub col: u32,
    /// A lookup that missed (missing map key, index out of range, `None`).
    /// The `else` fallback catches these and nothing else.
    pub miss: bool,
}

impl Error {
    pub fn new(msg: impl Into<String>) -> Self {
        Error { msg: msg.into(), line: 0, col: 0, miss: false }
    }

    pub fn miss(msg: impl Into<String>) -> Self {
        Error { miss: true, ..Error::new(msg) }
    }

    /// Attaches a position, unless a more precise (inner) one is already set.
    pub fn at(mut self, line: u32, col: u32) -> Self {
        if self.line == 0 {
            self.line = line;
            self.col = col;
        }
        self
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if self.line > 0 {
            write!(f, "{}:{}: {}", self.line, self.col + 1, self.msg)
        } else {
            write!(f, "{}", self.msg)
        }
    }
}

pub type R<T> = Result<T, Error>;

/// An interned name.
pub type Sym = u32;

#[derive(Default)]
struct Interner {
    map: HashMap<Rc<str>, Sym>,
    names: Vec<Rc<str>>,
}

thread_local! {
    static INTERNER: RefCell<Interner> = RefCell::new(Interner::default());
}

pub fn intern(s: &str) -> Sym {
    INTERNER.with(|i| {
        let mut i = i.borrow_mut();
        if let Some(&id) = i.map.get(s) {
            return id;
        }
        let id = i.names.len() as Sym;
        let rc: Rc<str> = s.into();
        i.names.push(rc.clone());
        i.map.insert(rc, id);
        id
    })
}

pub fn sym_name(s: Sym) -> Rc<str> {
    INTERNER.with(|i| i.borrow().names[s as usize].clone())
}

/// Parses `src` and prepares it to run with `input` bound to the given text
/// (replacing any `input` the program defines). `read` paths are relative to
/// the current directory.
pub fn load(src: &str, input: &str) -> R<Interp> {
    let it = load_in(src, PathBuf::from("."))?;
    it.set_input(input);
    Ok(it)
}

/// Parses `src` for a program living in `dir`: `read` paths are relative to
/// `dir`. `input` is left to the program; bind it with [`Interp::set_input`].
/// Top-level bindings are evaluated lazily, on first use.
pub fn load_in(src: &str, dir: PathBuf) -> R<Interp> {
    let toks = layout::layout(lexer::lex(src)?)?;
    let program = parser::parse(toks)?;
    Interp::new(program, dir)
}
