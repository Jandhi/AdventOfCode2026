//! Syntax tree for Nog programs.

use std::rc::Rc;

use super::lexer::StrPart;
use super::value::Value;
use super::{Error, Sym};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Concat,
    Range,
    RangeIncl,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    In,
    NotIn,
    And,
    Or,
    Compose,
}

impl BinOp {
    pub fn sym(self) -> &'static str {
        use BinOp::*;
        match self {
            Add => "+",
            Sub => "-",
            Mul => "*",
            Div => "/",
            Mod => "%",
            Concat => "++",
            Range => "..",
            RangeIncl => "..=",
            Eq => "==",
            Ne => "!=",
            Lt => "<",
            Le => "<=",
            Gt => ">",
            Ge => ">=",
            In => "in",
            NotIn => "not in",
            And => "and",
            Or => "or",
            Compose => ">>",
        }
    }
}

pub struct Expr {
    pub kind: EK,
    pub line: u32,
    pub col: u32,
}

pub enum SPart {
    Lit(String),
    Expr(Expr),
}

pub enum Elem {
    Item(Expr),
    /// `..xs` in a list literal; `None` is a bare `..` (only valid as a pattern).
    Spread(Option<Expr>),
}

pub enum EK {
    Lit(Value),
    /// A string with `{...}` holes. `raw` is kept so the same literal can be
    /// read as a template pattern when it turns out to be a lambda parameter.
    Str {
        raw: Vec<StrPart>,
        parts: Result<Vec<SPart>, Error>,
    },
    Var(Sym),
    Ctor(Sym),
    /// `?`, numbered by source position.
    Placeholder(u32),
    /// `_` (only valid as a pattern).
    Wild,
    /// `^x` (only valid as a pattern).
    Pin(Sym),
    Tuple(Vec<Expr>),
    List(Vec<Elem>),
    /// Fields, and whether a `..` rest marker was present (patterns only).
    Record(Vec<(Sym, Expr)>, bool),
    MapLit(Vec<(Expr, Expr)>),
    Lambda(Rc<Lambda>),
    App(Box<Expr>, Vec<Expr>),
    Pipe(Box<Expr>, Box<Expr>),
    /// `x.name`: a field if `x` has one, otherwise method call syntax.
    Method(Box<Expr>, Sym),
    TupleIndex(Box<Expr>, usize),
    Index(Box<Expr>, Box<Expr>),
    /// `xs[lo..hi]`, `xs[lo..=hi]`, with either end left out.
    Slice(Box<Expr>, Option<Box<Expr>>, Option<Box<Expr>>, bool),
    Bin(BinOp, Box<Expr>, Box<Expr>),
    Neg(Box<Expr>),
    Not(Box<Expr>),
    Fallback(Box<Expr>, Box<Expr>),
    If(Box<Expr>, Box<Expr>, Box<Expr>),
    /// `match subject ...`, or `match ...` without a subject (a function).
    Match(Option<Box<Expr>>, Rc<MatchDef>),
    Block(Vec<Stmt>, Box<Expr>),
    /// `(+)` and friends.
    OpFunc(BinOp),
}

pub struct Lambda {
    pub params: Vec<Pat>,
    pub body: Expr,
}

pub struct MatchDef {
    pub arms: Vec<Arm>,
}

pub struct Arm {
    pub pat: Pat,
    pub guard: Option<Expr>,
    pub body: Expr,
}

/// A binding `pattern = expr`.
pub struct Stmt {
    pub pat: Pat,
    pub expr: Expr,
    pub line: u32,
    pub col: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HoleTy {
    Str,
    Int,
    Float,
    Char,
    Ints,
}

pub enum TPart {
    Lit(String),
    Hole(Option<Sym>, HoleTy),
}

pub enum Pat {
    Wild,
    Bind(Sym),
    Lit(Value),
    Tuple(Vec<Pat>),
    /// `[a, b, ..rest, z]`: `rest` is `None` without `..`, `Some(None)` for a bare `..`.
    List {
        before: Vec<Pat>,
        rest: Option<Option<Sym>>,
        after: Vec<Pat>,
    },
    Variant(Sym, Vec<Pat>),
    VariantRec(Sym, Vec<(Sym, Pat)>, bool),
    Record(Vec<(Sym, Pat)>, bool),
    Range(Value, Value, bool),
    Or(Vec<Pat>),
    As(Box<Pat>, Sym),
    Pin(Sym),
    Template(Vec<TPart>),
}

impl Pat {
    /// Names this pattern binds, in order.
    pub fn binds(&self, out: &mut Vec<Sym>) {
        match self {
            Pat::Bind(s) => out.push(*s),
            Pat::Tuple(ps) | Pat::Variant(_, ps) => ps.iter().for_each(|p| p.binds(out)),
            Pat::List { before, rest, after } => {
                before.iter().for_each(|p| p.binds(out));
                if let Some(Some(s)) = rest {
                    out.push(*s);
                }
                after.iter().for_each(|p| p.binds(out));
            }
            Pat::VariantRec(_, fs, _) | Pat::Record(fs, _) => fs.iter().for_each(|(_, p)| p.binds(out)),
            Pat::Or(ps) => {
                if let Some(p) = ps.first() {
                    p.binds(out);
                }
            }
            Pat::As(p, s) => {
                p.binds(out);
                out.push(*s);
            }
            Pat::Template(parts) => {
                for p in parts {
                    if let TPart::Hole(Some(s), _) = p {
                        out.push(*s);
                    }
                }
            }
            Pat::Wild | Pat::Lit(_) | Pat::Range(..) | Pat::Pin(_) => {}
        }
    }
}

/// Visits `e` and every expression inside it.
pub fn walk(e: &Expr, f: &mut dyn FnMut(&Expr)) {
    f(e);
    match &e.kind {
        EK::Str { parts: Ok(ps), .. } => {
            for p in ps {
                if let SPart::Expr(x) = p {
                    walk(x, f);
                }
            }
        }
        EK::Tuple(xs) => xs.iter().for_each(|x| walk(x, f)),
        EK::List(es) => {
            for el in es {
                if let Elem::Item(x) | Elem::Spread(Some(x)) = el {
                    walk(x, f);
                }
            }
        }
        EK::Record(fs, _) => fs.iter().for_each(|(_, x)| walk(x, f)),
        EK::MapLit(kvs) => {
            for (k, v) in kvs {
                walk(k, f);
                walk(v, f);
            }
        }
        EK::Lambda(l) => walk(&l.body, f),
        EK::App(h, args) => {
            walk(h, f);
            args.iter().for_each(|a| walk(a, f));
        }
        EK::Pipe(a, b) | EK::Index(a, b) | EK::Bin(_, a, b) | EK::Fallback(a, b) => {
            walk(a, f);
            walk(b, f);
        }
        EK::Method(a, _) | EK::TupleIndex(a, _) | EK::Neg(a) | EK::Not(a) => walk(a, f),
        EK::Slice(c, lo, hi, _) => {
            walk(c, f);
            lo.iter().chain(hi).for_each(|e| walk(e, f));
        }
        EK::If(a, b, c) => {
            walk(a, f);
            walk(b, f);
            walk(c, f);
        }
        EK::Match(s, d) => {
            if let Some(s) = s {
                walk(s, f);
            }
            for arm in &d.arms {
                if let Some(g) = &arm.guard {
                    walk(g, f);
                }
                walk(&arm.body, f);
            }
        }
        EK::Block(stmts, last) => {
            stmts.iter().for_each(|s| walk(&s.expr, f));
            walk(last, f);
        }
        _ => {}
    }
}

/// Like [`walk`], but mutable. Only used while parsing, when every `Rc` in the
/// tree is still uniquely owned.
pub fn walk_mut(e: &mut Expr, f: &mut dyn FnMut(&mut Expr)) {
    f(e);
    match &mut e.kind {
        EK::Str { parts: Ok(ps), .. } => {
            for p in ps {
                if let SPart::Expr(x) = p {
                    walk_mut(x, f);
                }
            }
        }
        EK::Tuple(xs) => xs.iter_mut().for_each(|x| walk_mut(x, f)),
        EK::List(es) => {
            for el in es {
                if let Elem::Item(x) | Elem::Spread(Some(x)) = el {
                    walk_mut(x, f);
                }
            }
        }
        EK::Record(fs, _) => fs.iter_mut().for_each(|(_, x)| walk_mut(x, f)),
        EK::MapLit(kvs) => {
            for (k, v) in kvs {
                walk_mut(k, f);
                walk_mut(v, f);
            }
        }
        EK::Lambda(l) => {
            if let Some(l) = Rc::get_mut(l) {
                walk_mut(&mut l.body, f);
            }
        }
        EK::App(h, args) => {
            walk_mut(h, f);
            args.iter_mut().for_each(|a| walk_mut(a, f));
        }
        EK::Pipe(a, b) | EK::Index(a, b) | EK::Bin(_, a, b) | EK::Fallback(a, b) => {
            walk_mut(a, f);
            walk_mut(b, f);
        }
        EK::Method(a, _) | EK::TupleIndex(a, _) | EK::Neg(a) | EK::Not(a) => walk_mut(a, f),
        EK::Slice(c, lo, hi, _) => {
            walk_mut(c, f);
            lo.iter_mut().chain(hi).for_each(|e| walk_mut(e, f));
        }
        EK::If(a, b, c) => {
            walk_mut(a, f);
            walk_mut(b, f);
            walk_mut(c, f);
        }
        EK::Match(s, d) => {
            if let Some(s) = s {
                walk_mut(s, f);
            }
            if let Some(d) = Rc::get_mut(d) {
                for arm in &mut d.arms {
                    if let Some(g) = &mut arm.guard {
                        walk_mut(g, f);
                    }
                    walk_mut(&mut arm.body, f);
                }
            }
        }
        EK::Block(stmts, last) => {
            stmts.iter_mut().for_each(|s| walk_mut(&mut s.expr, f));
            walk_mut(last, f);
        }
        _ => {}
    }
}
