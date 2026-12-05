//! Recursive-descent / Pratt parser. See SPEC §4–5 for the rules on where
//! lambdas start and end and how `?` placeholders expand.

use std::collections::HashSet;
use std::rc::Rc;

use super::ast::*;
use super::builtins::BUILTINS;
use super::lexer::{lex_at, StrPart, Tok, Token};
use super::value::Value;
use super::{intern, Error, Sym, R};

pub struct Program {
    pub items: Vec<Item>,
}

pub enum Item {
    Bind(Stmt),
    Enum(EnumDecl),
}

pub struct EnumDecl {
    pub name: Sym,
    /// (name, field names, named fields?)
    pub variants: Vec<(Sym, Vec<Sym>, bool)>,
}

const PREC_PIPE: u8 = 1;
const PREC_COMPOSE: u8 = 10;
const PREC_OR: u8 = 15;
const PREC_AND: u8 = 20;
const PREC_CMP: u8 = 30;
const PREC_RANGE: u8 = 35;
const PREC_ADD: u8 = 40;
const PREC_MUL: u8 = 50;
const PREC_UNARY: u8 = 60;

#[derive(Clone, Copy, Default)]
struct Flags {
    /// Parsing the right side of `|`: argument lambdas stop at the next `|`.
    pipe_stage: bool,
    /// Inside the `then` branch of an `if`: a bare `else` belongs to the `if`.
    no_else: bool,
    /// Inside a match guard: `->` ends the guard.
    no_arrow: bool,
    /// Inside a match subject: `{` starts the arms.
    no_brace: bool,
    /// Inside the body of a pipe-stage `?` lambda: further `?` belong to it.
    in_ph_body: bool,
}

enum Op {
    Pipe,
    Bin(BinOp),
}

struct Parser {
    toks: Vec<Token>,
    pos: usize,
    fl: Flags,
    /// Builtins and top-level names: at the start of an expression,
    /// `memo x -> ...` applies `memo` to a lambda rather than taking two params.
    known: Rc<HashSet<Sym>>,
}

pub fn parse(toks: Vec<Token>) -> R<Program> {
    let mut known: HashSet<Sym> = BUILTINS.iter().map(|b| intern(b.name)).collect();
    // top-level `name = ...`
    let mut depth = 0i32;
    for i in 0..toks.len() {
        match toks[i].tok {
            Tok::LParen | Tok::LBracket | Tok::LBrace | Tok::HashBrace | Tok::Indent => depth += 1,
            Tok::RParen | Tok::RBracket | Tok::RBrace | Tok::Dedent => depth -= 1,
            Tok::Ident(ref name) if depth == 0 => {
                let starts_item = i == 0 || matches!(toks[i - 1].tok, Tok::Newline);
                if starts_item && matches!(toks.get(i + 1).map(|t| &t.tok), Some(Tok::Assign)) {
                    known.insert(intern(name));
                }
            }
            _ => {}
        }
    }
    let mut p = Parser { toks, pos: 0, fl: Flags::default(), known: Rc::new(known) };
    p.program()
}

fn mk(kind: EK, line: u32, col: u32) -> Expr {
    Expr { kind, line, col }
}

fn contains_ph(e: &Expr) -> bool {
    let mut found = false;
    walk(e, &mut |x| {
        if let EK::Placeholder(_) = x.kind {
            found = true;
        }
    });
    found
}

/// `?.a`, `?.a.0`: an accessor shorthand, its own lambda when used as an argument.
/// (A bare `?` is not: it belongs to the enclosing parentheses.)
fn is_accessor_ph(e: &Expr) -> bool {
    fn chain(e: &Expr) -> bool {
        match &e.kind {
            EK::Placeholder(_) => true,
            EK::Method(r, _) | EK::TupleIndex(r, _) => chain(r),
            _ => false,
        }
    }
    matches!(&e.kind, EK::Method(..) | EK::TupleIndex(..)) && chain(e)
}

/// Turns every bare `?` in `e` into a parameter, left to right.
fn make_ph_lambda(mut e: Expr) -> Expr {
    let mut ids = Vec::new();
    walk(&e, &mut |x| {
        if let EK::Placeholder(id) = x.kind {
            ids.push(id);
        }
    });
    ids.sort_unstable();
    ids.dedup();
    let syms: Vec<Sym> = (0..ids.len()).map(|i| intern(&format!("?{i}"))).collect();
    walk_mut(&mut e, &mut |x| {
        if let EK::Placeholder(id) = x.kind {
            let i = ids.binary_search(&id).unwrap();
            x.kind = EK::Var(syms[i]);
        }
    });
    let (line, col) = (e.line, e.col);
    let params = syms.into_iter().map(Pat::Bind).collect();
    mk(EK::Lambda(Rc::new(Lambda { params, body: e })), line, col)
}

fn wrap_ph(e: Expr) -> Expr {
    if contains_ph(&e) { make_ph_lambda(e) } else { e }
}

fn lambda(params: Vec<Expr>, body: Expr) -> R<Expr> {
    let (line, col) = params.first().map_or((body.line, body.col), |p| (p.line, p.col));
    let params = params.into_iter().map(to_pat).collect::<R<Vec<_>>>()?;
    Ok(mk(EK::Lambda(Rc::new(Lambda { params, body })), line, col))
}

/// Reads an expression (already parsed) as a lambda parameter pattern.
fn to_pat(e: Expr) -> R<Pat> {
    let err = |what: &str| Err(Error::new(format!("{what} can't be used as a lambda parameter")).at(e.line, e.col));
    Ok(match e.kind {
        EK::Var(s) => Pat::Bind(s),
        EK::Wild => Pat::Wild,
        EK::Pin(s) => Pat::Pin(s),
        EK::Lit(v) => Pat::Lit(v),
        EK::Neg(inner) => match inner.kind {
            EK::Lit(Value::Int(n)) => Pat::Lit(Value::Int(-n)),
            EK::Lit(Value::Float(x)) => Pat::Lit(Value::Float(-x)),
            _ => return err("this expression"),
        },
        EK::Str { raw, .. } => template(&raw, e.line, e.col)?,
        EK::Tuple(xs) => Pat::Tuple(xs.into_iter().map(to_pat).collect::<R<_>>()?),
        EK::List(elems) => {
            let (mut before, mut after, mut rest) = (Vec::new(), Vec::new(), None);
            for el in elems {
                match el {
                    Elem::Item(x) => {
                        let p = to_pat(x)?;
                        if rest.is_some() { after.push(p) } else { before.push(p) }
                    }
                    Elem::Spread(x) => {
                        if rest.is_some() {
                            return Err(Error::new("a list pattern can only have one `..`").at(e.line, e.col));
                        }
                        rest = Some(match x {
                            None => None,
                            Some(Expr { kind: EK::Var(s), .. }) => Some(s),
                            Some(Expr { kind: EK::Wild, .. }) => None,
                            Some(x) => return Err(Error::new("`..` in a pattern must be followed by a name").at(x.line, x.col)),
                        });
                    }
                }
            }
            Pat::List { before, rest, after }
        }
        EK::Record(fs, rest) => {
            Pat::Record(fs.into_iter().map(|(k, v)| Ok((k, to_pat(v)?))).collect::<R<_>>()?, rest)
        }
        EK::Ctor(s) => Pat::Variant(s, vec![]),
        EK::App(h, args) => match h.kind {
            EK::Ctor(s) => {
                if let [Expr { kind: EK::Record(..), .. }] = args.as_slice() {
                    let Some(Expr { kind: EK::Record(fs, rest), .. }) = args.into_iter().next() else { unreachable!() };
                    let fs = fs.into_iter().map(|(k, v)| Ok((k, to_pat(v)?))).collect::<R<_>>()?;
                    Pat::VariantRec(s, fs, rest)
                } else {
                    Pat::Variant(s, args.into_iter().map(to_pat).collect::<R<_>>()?)
                }
            }
            _ => return err("a function call"),
        },
        EK::Bin(op @ (BinOp::Range | BinOp::RangeIncl), a, b) => match (a.kind, b.kind) {
            (EK::Lit(lo), EK::Lit(hi)) => Pat::Range(lo, hi, op == BinOp::RangeIncl),
            _ => return err("this range"),
        },
        _ => return err("this expression"),
    })
}

fn template(raw: &[StrPart], line: u32, col: u32) -> R<Pat> {
    let mut parts = Vec::new();
    let mut has_hole = false;
    for p in raw {
        match p {
            StrPart::Lit(s) => parts.push(TPart::Lit(s.clone())),
            StrPart::Hole(h, hl, hc) => {
                has_hole = true;
                let (name, ty) = match h.split_once(':') {
                    Some((n, t)) => (n.trim(), t.trim()),
                    None => (h.trim(), ""),
                };
                let ty = match ty {
                    "" => HoleTy::Str,
                    "int" => HoleTy::Int,
                    "float" => HoleTy::Float,
                    "char" => HoleTy::Char,
                    "ints" => HoleTy::Ints,
                    other => {
                        return Err(Error::new(format!(
                            "unknown capture type `{other}` (expected int, float, char, or ints)"
                        ))
                        .at(*hl, *hc));
                    }
                };
                let valid = !name.is_empty()
                    && name.chars().all(|c| c.is_alphanumeric() || c == '_')
                    && !name.starts_with(|c: char| c.is_ascii_digit());
                if !valid {
                    return Err(Error::new(format!("`{{{h}}}` in a string pattern must be a name, like `{{x}}` or `{{n:int}}`")).at(*hl, *hc));
                }
                let name = if name == "_" { None } else { Some(intern(name)) };
                parts.push(TPart::Hole(name, ty));
            }
        }
    }
    if !has_hole {
        let s: String = parts.iter().map(|p| if let TPart::Lit(s) = p { s.as_str() } else { "" }).collect();
        return Ok(Pat::Lit(Value::str(s)));
    }
    let _ = (line, col);
    Ok(Pat::Template(parts))
}

impl Parser {
    // ---------- token helpers ----------

    fn peek(&self) -> &Tok {
        &self.toks[self.pos].tok
    }

    fn peek_at(&self, k: usize) -> &Tok {
        self.toks.get(self.pos + k).map_or(&Tok::Eof, |t| &t.tok)
    }

    fn cur(&self) -> &Token {
        &self.toks[self.pos]
    }

    fn advance(&mut self) -> Token {
        let t = self.toks[self.pos].clone();
        if self.pos + 1 < self.toks.len() {
            self.pos += 1;
        }
        t
    }

    fn eat(&mut self, t: &Tok) -> bool {
        if std::mem::discriminant(self.peek()) == std::mem::discriminant(t) {
            self.advance();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, t: Tok, what: &str) -> R<Token> {
        if std::mem::discriminant(self.peek()) == std::mem::discriminant(&t) {
            Ok(self.advance())
        } else {
            self.err(&format!("expected {what}, found {}", self.peek().describe()))
        }
    }

    fn err<T>(&self, msg: &str) -> R<T> {
        let t = self.cur();
        Err(Error::new(msg).at(t.line, t.col))
    }

    fn skip_newlines(&mut self) {
        while matches!(self.peek(), Tok::Newline | Tok::Semi) {
            self.advance();
        }
    }

    /// Runs `f` with fresh flags (inside brackets and new blocks).
    fn nested<T>(&mut self, f: impl FnOnce(&mut Self) -> R<T>) -> R<T> {
        let saved = self.fl;
        self.fl = Flags::default();
        let r = f(self);
        self.fl = saved;
        r
    }

    fn with_flags<T>(&mut self, fl: Flags, f: impl FnOnce(&mut Self) -> R<T>) -> R<T> {
        let saved = self.fl;
        self.fl = fl;
        let r = f(self);
        self.fl = saved;
        r
    }

    // ---------- program, blocks, bindings ----------

    fn program(&mut self) -> R<Program> {
        let mut items = Vec::new();
        self.skip_newlines();
        while !matches!(self.peek(), Tok::Eof) {
            if matches!(self.peek(), Tok::Enum) {
                items.push(Item::Enum(self.enum_decl()?));
            } else if self.is_binding_ahead() {
                items.push(Item::Bind(self.binding()?));
            } else {
                return self.err("top-level lines must be definitions like `name = ...` or `enum Name ...`");
            }
            if !matches!(self.peek(), Tok::Newline | Tok::Eof | Tok::Semi) {
                return self.err(&format!("unexpected {} after the end of a definition", self.peek().describe()));
            }
            self.skip_newlines();
        }
        Ok(Program { items })
    }

    /// Is there a `=` at this nesting level before the end of the item?
    fn is_binding_ahead(&self) -> bool {
        let mut depth = 0i32;
        for t in &self.toks[self.pos..] {
            match t.tok {
                Tok::LParen | Tok::LBracket | Tok::LBrace | Tok::HashBrace | Tok::Indent => depth += 1,
                Tok::RParen | Tok::RBracket | Tok::RBrace | Tok::Dedent => {
                    if depth == 0 {
                        return false;
                    }
                    depth -= 1;
                }
                Tok::Newline | Tok::Semi | Tok::Comma | Tok::Eof | Tok::Arrow if depth == 0 => return false,
                Tok::Assign if depth == 0 => return true,
                _ => {}
            }
        }
        false
    }

    fn binding(&mut self) -> R<Stmt> {
        let (line, col) = (self.cur().line, self.cur().col);
        let pat = self.pattern()?;
        self.expect(Tok::Assign, "`=`")?;
        let expr = self.rhs()?;
        Ok(Stmt { pat, expr, line, col })
    }

    /// The right side of `=`: an indented block or an expression.
    fn rhs(&mut self) -> R<Expr> {
        if matches!(self.peek(), Tok::Indent) {
            self.indented_block()
        } else {
            let e = self.expr(0, true)?;
            Ok(wrap_ph(e))
        }
    }

    fn indented_block(&mut self) -> R<Expr> {
        self.expect(Tok::Indent, "an indented block")?;
        let e = self.nested(|p| p.block_items(|t| matches!(t, Tok::Dedent)))?;
        self.expect(Tok::Dedent, "end of block")?;
        Ok(e)
    }

    /// Bindings followed by a final expression, up to (not including) the end token.
    fn block_items(&mut self, is_end: fn(&Tok) -> bool) -> R<Expr> {
        let mut stmts = Vec::new();
        self.skip_newlines();
        loop {
            if self.is_binding_ahead() {
                stmts.push(self.binding()?);
                if !matches!(self.peek(), Tok::Newline | Tok::Semi) {
                    return self.err("a block must end with an expression (its value)");
                }
                self.skip_newlines();
                if is_end(self.peek()) {
                    return self.err("a block must end with an expression (its value)");
                }
                continue;
            }
            let e = wrap_ph(self.expr(0, true)?);
            self.skip_newlines();
            if !is_end(self.peek()) {
                return self.err(&format!(
                    "unexpected {}: only the last line of a block can be a plain expression",
                    self.peek().describe()
                ));
            }
            if stmts.is_empty() {
                return Ok(e);
            }
            let (line, col) = (e.line, e.col);
            return Ok(mk(EK::Block(stmts, Box::new(e)), line, col));
        }
    }

    fn enum_decl(&mut self) -> R<EnumDecl> {
        self.expect(Tok::Enum, "`enum`")?;
        let name = match self.advance().tok {
            Tok::Upper(n) => intern(&n),
            _ => return self.err("expected an enum name starting with a capital letter"),
        };
        let mut variants = Vec::new();
        if self.eat(&Tok::LBrace) {
            loop {
                if self.eat(&Tok::RBrace) {
                    break;
                }
                variants.push(self.variant_decl()?);
                if !self.eat(&Tok::Comma) {
                    self.expect(Tok::RBrace, "`,` or `}`")?;
                    break;
                }
            }
        } else if self.eat(&Tok::Indent) {
            loop {
                variants.push(self.variant_decl()?);
                if self.eat(&Tok::Dedent) {
                    break;
                }
                self.expect(Tok::Newline, "a new variant or the end of the enum")?;
                if self.eat(&Tok::Dedent) {
                    break;
                }
            }
        } else {
            return self.err("expected the enum's variants: an indented block or `{ A, B }`");
        }
        Ok(EnumDecl { name, variants })
    }

    fn variant_decl(&mut self) -> R<(Sym, Vec<Sym>, bool)> {
        let name = match self.advance().tok {
            Tok::Upper(n) => intern(&n),
            _ => return self.err("expected a variant name starting with a capital letter"),
        };
        let mut fields = Vec::new();
        if self.eat(&Tok::LBrace) {
            loop {
                if self.eat(&Tok::RBrace) {
                    break;
                }
                match self.advance().tok {
                    Tok::Ident(f) => fields.push(intern(&f)),
                    _ => return self.err("expected a field name"),
                }
                if !self.eat(&Tok::Comma) {
                    self.expect(Tok::RBrace, "`,` or `}`")?;
                    break;
                }
            }
            return Ok((name, fields, true));
        }
        while let Tok::Ident(f) | Tok::Upper(f) = self.peek() {
            fields.push(intern(f));
            self.advance();
        }
        Ok((name, fields, false))
    }

    // ---------- expressions ----------

    fn binop(&self) -> Option<(Op, u8, usize)> {
        use BinOp::*;
        let (op, prec) = match self.peek() {
            Tok::Pipe => return Some((Op::Pipe, PREC_PIPE, 1)),
            Tok::Not if matches!(self.peek_at(1), Tok::In) => return Some((Op::Bin(NotIn), PREC_CMP, 2)),
            Tok::Compose => (Compose, PREC_COMPOSE),
            Tok::Or => (Or, PREC_OR),
            Tok::And => (And, PREC_AND),
            Tok::EqEq => (Eq, PREC_CMP),
            Tok::Ne => (Ne, PREC_CMP),
            Tok::Lt => (Lt, PREC_CMP),
            Tok::Le => (Le, PREC_CMP),
            Tok::Gt => (Gt, PREC_CMP),
            Tok::Ge => (Ge, PREC_CMP),
            Tok::In => (In, PREC_CMP),
            Tok::DotDot => (Range, PREC_RANGE),
            Tok::DotDotEq => (RangeIncl, PREC_RANGE),
            Tok::Plus => (Add, PREC_ADD),
            Tok::Minus => (Sub, PREC_ADD),
            Tok::PlusPlus => (Concat, PREC_ADD),
            Tok::Star => (Mul, PREC_MUL),
            Tok::Slash => (Div, PREC_MUL),
            Tok::Percent => (Mod, PREC_MUL),
            _ => return None,
        };
        Some((Op::Bin(op), prec, 1))
    }

    /// Parses an expression whose operators all bind at least as tightly as
    /// `min`. `at_start` is true where a lambda may take several parameters.
    fn expr(&mut self, min: u8, at_start: bool) -> R<Expr> {
        let lhs = self.unary(at_start)?;
        self.binary_rest(lhs, min)
    }

    fn binary_rest(&mut self, mut lhs: Expr, min: u8) -> R<Expr> {
        while let Some((op, prec, n)) = self.binop() {
            if prec < min {
                break;
            }
            let t = self.cur().clone();
            for _ in 0..n {
                self.advance();
            }
            match op {
                Op::Pipe => {
                    let fl = Flags { pipe_stage: true, in_ph_body: false, ..self.fl };
                    let rhs = self.with_flags(fl, |p| p.expr(PREC_PIPE + 1, false))?;
                    let rhs = wrap_ph(rhs);
                    lhs = mk(EK::Pipe(Box::new(lhs), Box::new(rhs)), t.line, t.col);
                }
                Op::Bin(op) => {
                    let rhs = self.expr(prec + 1, false)?;
                    lhs = mk(EK::Bin(op, Box::new(lhs), Box::new(rhs)), t.line, t.col);
                }
            }
        }
        Ok(lhs)
    }

    fn unary(&mut self, at_start: bool) -> R<Expr> {
        match self.peek() {
            Tok::Minus => {
                let t = self.advance();
                let e = self.expr(PREC_UNARY, false)?;
                Ok(mk(EK::Neg(Box::new(e)), t.line, t.col))
            }
            Tok::Not => {
                let t = self.advance();
                let e = self.expr(PREC_UNARY, false)?;
                Ok(mk(EK::Not(Box::new(e)), t.line, t.col))
            }
            _ => self.app_else(None, at_start),
        }
    }

    /// Application, then any `else` fallbacks.
    fn app_else(&mut self, head: Option<Expr>, at_start: bool) -> R<Expr> {
        let mut e = self.application(head, at_start)?;
        while matches!(self.peek(), Tok::Else) && !self.fl.no_else {
            let t = self.advance();
            let rhs = self.application(None, false)?;
            e = mk(EK::Fallback(Box::new(e), Box::new(rhs)), t.line, t.col);
        }
        Ok(e)
    }

    fn is_known_fn(&self, e: &Expr) -> bool {
        matches!(e.kind, EK::Var(s) if self.known.contains(&s))
    }

    fn starts_arg(&self) -> bool {
        match self.peek() {
            Tok::Int(_)
            | Tok::Float(_)
            | Tok::Str(_)
            | Tok::Char(_)
            | Tok::Ident(_)
            | Tok::Upper(_)
            | Tok::True
            | Tok::False
            | Tok::Question
            | Tok::Underscore
            | Tok::Caret
            | Tok::LParen
            | Tok::LBracket
            | Tok::HashBrace
            | Tok::Match => true,
            Tok::LBrace => !self.fl.no_brace,
            _ => false,
        }
    }

    /// `f a b c`, possibly ending in a lambda (`f a x -> ...`).
    fn application(&mut self, head: Option<Expr>, at_start: bool) -> R<Expr> {
        let head = match head {
            Some(h) => h,
            None => self.postfix()?,
        };
        let mut args: Vec<Expr> = Vec::new();
        loop {
            if matches!(self.peek(), Tok::Arrow) && !self.fl.no_arrow {
                self.advance();
                if args.is_empty() {
                    let body = self.lambda_body()?;
                    return lambda(vec![head], body);
                }
                if at_start && !self.is_known_fn(&head) {
                    // `acc x -> ...` at the start of an expression: every pattern is a parameter
                    let body = self.lambda_body()?;
                    let mut params = vec![head];
                    params.extend(args);
                    return lambda(params, body);
                }
                // an argument lambda takes one parameter: the last pattern
                let param = args.pop().unwrap();
                let body = self.lambda_body()?;
                args.push(lambda(vec![param], body)?);
                break;
            }
            if !self.starts_arg() {
                break;
            }
            let arg = self.postfix()?;
            if self.fl.pipe_stage && !self.fl.in_ph_body && contains_ph(&arg) {
                // `| map ? * 2`: the lambda starts at this argument and runs to the end of the stage
                let fl = Flags { in_ph_body: true, ..self.fl };
                let body = self.with_flags(fl, |p| {
                    let app = p.app_else(Some(arg), false)?;
                    p.binary_rest(app, PREC_PIPE + 1)
                })?;
                args.push(make_ph_lambda(body));
                break;
            }
            let arg = if !self.fl.in_ph_body && is_accessor_ph(&arg) { make_ph_lambda(arg) } else { arg };
            args.push(arg);
        }
        if args.is_empty() {
            return Ok(head);
        }
        let (line, col) = (head.line, head.col);
        Ok(mk(EK::App(Box::new(head), args), line, col))
    }

    fn lambda_body(&mut self) -> R<Expr> {
        if matches!(self.peek(), Tok::Indent) {
            return self.indented_block();
        }
        let min = if self.fl.pipe_stage { PREC_PIPE + 1 } else { 0 };
        self.expr(min, true)
    }

    fn postfix(&mut self) -> R<Expr> {
        let mut e = self.atom()?;
        loop {
            match self.peek() {
                Tok::Dot => {
                    let t = self.advance();
                    e = match self.advance().tok {
                        Tok::Ident(n) | Tok::Upper(n) => mk(EK::Method(Box::new(e), intern(&n)), t.line, t.col),
                        Tok::Int(i) if i >= 0 => mk(EK::TupleIndex(Box::new(e), i as usize), t.line, t.col),
                        other => {
                            return Err(Error::new(format!("expected a field or function name after `.`, found {}", other.describe()))
                                .at(t.line, t.col));
                        }
                    };
                }
                Tok::LBracket if !self.cur().space_before => {
                    let t = self.advance();
                    let is_range = |p: &Self| matches!(p.peek(), Tok::DotDot | Tok::DotDotEq);
                    e = self.nested(|p| {
                        // Either end of a slice may be left out: `[..3]`, `[2..]`.
                        let lo = if is_range(p) { None } else { Some(p.expr(PREC_RANGE + 1, true)?) };
                        if !is_range(p) {
                            let i = p.binary_rest(lo.unwrap(), 0)?;
                            p.expect(Tok::RBracket, "`]`")?;
                            return Ok(mk(EK::Index(Box::new(e), Box::new(i)), t.line, t.col));
                        }
                        let r = p.advance();
                        let incl = r.tok == Tok::DotDotEq;
                        let hi = if p.peek() == &Tok::RBracket {
                            if incl {
                                return Err(Error::new("`..=` needs an end; use `..` for the rest").at(r.line, r.col));
                            }
                            None
                        } else {
                            Some(Box::new(p.expr(PREC_RANGE + 1, false)?))
                        };
                        p.expect(Tok::RBracket, "`]`")?;
                        Ok(mk(EK::Slice(Box::new(e), lo.map(Box::new), hi, incl), t.line, t.col))
                    })?;
                }
                _ => return Ok(e),
            }
        }
    }

    fn atom(&mut self) -> R<Expr> {
        let t = self.cur().clone();
        let at = |k| mk(k, t.line, t.col);
        match t.tok {
            Tok::Int(n) => {
                self.advance();
                Ok(at(EK::Lit(Value::Int(n))))
            }
            Tok::Float(x) => {
                self.advance();
                Ok(at(EK::Lit(Value::Float(x))))
            }
            Tok::Char(c) => {
                self.advance();
                Ok(at(EK::Lit(Value::Char(c))))
            }
            Tok::True | Tok::False => {
                self.advance();
                Ok(at(EK::Lit(Value::Bool(matches!(t.tok, Tok::True)))))
            }
            Tok::Str(parts) => {
                self.advance();
                if parts.iter().all(|p| matches!(p, StrPart::Lit(_))) {
                    let s: String = parts.iter().map(|p| if let StrPart::Lit(s) = p { s.as_str() } else { "" }).collect();
                    return Ok(at(EK::Lit(Value::str(s))));
                }
                let parsed = parts
                    .iter()
                    .map(|p| match p {
                        StrPart::Lit(s) => Ok(SPart::Lit(s.clone())),
                        StrPart::Hole(raw, l, c) => self.hole_expr(raw, *l, *c).map(SPart::Expr),
                    })
                    .collect::<R<Vec<_>>>();
                Ok(at(EK::Str { raw: parts, parts: parsed }))
            }
            Tok::Ident(n) => {
                self.advance();
                Ok(at(EK::Var(intern(&n))))
            }
            Tok::Upper(n) => {
                self.advance();
                Ok(at(EK::Ctor(intern(&n))))
            }
            Tok::Question => {
                self.advance();
                Ok(at(EK::Placeholder(self.pos as u32)))
            }
            Tok::Underscore => {
                self.advance();
                Ok(at(EK::Wild))
            }
            Tok::Caret => {
                self.advance();
                match self.advance().tok {
                    Tok::Ident(n) => Ok(at(EK::Pin(intern(&n)))),
                    _ => self.err("expected a name after `^`"),
                }
            }
            Tok::LParen => self.paren(),
            Tok::LBracket => self.list(),
            Tok::LBrace => self.brace(),
            Tok::HashBrace => self.map_lit(),
            Tok::Match => self.match_expr(),
            Tok::If => self.if_expr(),
            ref other => self.err(&format!("expected an expression, found {}", other.describe())),
        }
    }

    fn hole_expr(&self, raw: &str, line: u32, col: u32) -> R<Expr> {
        let mut toks = lex_at(raw, line, col)?;
        let end = Token { tok: Tok::Eof, line, col, end_line: line, space_before: true };
        toks.push(end);
        let mut p = Parser { toks, pos: 0, fl: Flags::default(), known: self.known.clone() };
        let e = p.expr(0, true)?;
        if !matches!(p.peek(), Tok::Eof) {
            return p.err(&format!("unexpected {} in string interpolation", p.peek().describe()));
        }
        Ok(e)
    }

    fn paren(&mut self) -> R<Expr> {
        let t = self.advance();
        if self.eat(&Tok::RParen) {
            return Ok(mk(EK::Lit(Value::Unit), t.line, t.col));
        }
        // operator as a function: `(+)`, `(not in)`
        if matches!(self.peek_at(1), Tok::RParen) || matches!(self.peek_at(2), Tok::RParen) {
            if let Some((Op::Bin(op), _, n)) = self.binop() {
                if matches!(self.peek_at(n), Tok::RParen) {
                    for _ in 0..=n {
                        self.advance();
                    }
                    return Ok(mk(EK::OpFunc(op), t.line, t.col));
                }
            }
        }
        let e = self.nested(|p| {
            let first = p.expr(0, true)?;
            if p.eat(&Tok::Comma) {
                let mut items = vec![first];
                while !matches!(p.peek(), Tok::RParen) {
                    items.push(p.expr(0, true)?);
                    if !p.eat(&Tok::Comma) {
                        break;
                    }
                }
                p.expect(Tok::RParen, "`)`")?;
                Ok(mk(EK::Tuple(items), t.line, t.col))
            } else {
                p.expect(Tok::RParen, "`)`")?;
                Ok(first)
            }
        })?;
        Ok(wrap_ph(e))
    }

    fn list(&mut self) -> R<Expr> {
        let t = self.advance();
        let elems = self.nested(|p| {
            let mut elems = Vec::new();
            while !matches!(p.peek(), Tok::RBracket) {
                if p.eat(&Tok::DotDot) {
                    if matches!(p.peek(), Tok::Comma | Tok::RBracket) {
                        elems.push(Elem::Spread(None));
                    } else {
                        elems.push(Elem::Spread(Some(p.expr(0, false)?)));
                    }
                } else {
                    elems.push(Elem::Item(p.expr(0, true)?));
                }
                if !p.eat(&Tok::Comma) {
                    break;
                }
            }
            p.expect(Tok::RBracket, "`,` or `]`")?;
            Ok(elems)
        })?;
        Ok(mk(EK::List(elems), t.line, t.col))
    }

    fn brace(&mut self) -> R<Expr> {
        let is_record = match (self.peek_at(1), self.peek_at(2)) {
            (Tok::RBrace, _) | (Tok::DotDot, _) => true,
            (Tok::Ident(_), Tok::Colon | Tok::Comma | Tok::RBrace) => true,
            _ => false,
        };
        let t = self.advance();
        if !is_record {
            let e = self.nested(|p| p.block_items(|t| matches!(t, Tok::RBrace)))?;
            self.expect(Tok::RBrace, "`}`")?;
            return Ok(e);
        }
        let (fields, rest) = self.nested(|p| {
            let mut fields = Vec::new();
            let mut rest = false;
            while !matches!(p.peek(), Tok::RBrace) {
                if p.eat(&Tok::DotDot) {
                    rest = true;
                } else {
                    let ft = p.advance();
                    let Tok::Ident(name) = ft.tok else { return p.err("expected a field name") };
                    let name = intern(&name);
                    let value = if p.eat(&Tok::Colon) { p.expr(0, true)? } else { mk(EK::Var(name), ft.line, ft.col) };
                    fields.push((name, value));
                }
                if !p.eat(&Tok::Comma) {
                    break;
                }
            }
            p.expect(Tok::RBrace, "`,` or `}`")?;
            Ok((fields, rest))
        })?;
        Ok(mk(EK::Record(fields, rest), t.line, t.col))
    }

    fn map_lit(&mut self) -> R<Expr> {
        let t = self.advance();
        let kvs = self.nested(|p| {
            let mut kvs = Vec::new();
            while !matches!(p.peek(), Tok::RBrace) {
                let k = p.expr(0, true)?;
                p.expect(Tok::Colon, "`:` between a key and its value")?;
                let v = p.expr(0, true)?;
                kvs.push((k, v));
                if !p.eat(&Tok::Comma) {
                    break;
                }
            }
            p.expect(Tok::RBrace, "`,` or `}`")?;
            Ok(kvs)
        })?;
        Ok(mk(EK::MapLit(kvs), t.line, t.col))
    }

    fn match_expr(&mut self) -> R<Expr> {
        let t = self.advance();
        let subject = if matches!(self.peek(), Tok::Indent | Tok::LBrace) {
            None
        } else {
            let fl = Flags { no_brace: true, ..self.fl };
            Some(Box::new(self.with_flags(fl, |p| p.expr(0, false))?))
        };
        let arms = if self.eat(&Tok::LBrace) {
            self.nested(|p| {
                let mut arms = Vec::new();
                while !matches!(p.peek(), Tok::RBrace) {
                    arms.push(p.arm()?);
                    if !p.eat(&Tok::Comma) {
                        break;
                    }
                }
                p.expect(Tok::RBrace, "`,` or `}` after a match arm")?;
                Ok(arms)
            })?
        } else if self.eat(&Tok::Indent) {
            self.nested(|p| {
                let mut arms = Vec::new();
                loop {
                    arms.push(p.arm()?);
                    if p.eat(&Tok::Dedent) {
                        break;
                    }
                    p.expect(Tok::Newline, "a new match arm or the end of the match")?;
                    if p.eat(&Tok::Dedent) {
                        break;
                    }
                }
                Ok(arms)
            })?
        } else {
            return self.err("expected match arms: an indented block on the next lines, or `{ pattern -> value, ... }`");
        };
        Ok(mk(EK::Match(subject, Rc::new(MatchDef { arms })), t.line, t.col))
    }

    fn arm(&mut self) -> R<Arm> {
        let pat = self.pattern()?;
        let guard = if self.eat(&Tok::If) {
            let fl = Flags { no_arrow: true, ..self.fl };
            Some(self.with_flags(fl, |p| p.expr(0, false))?)
        } else {
            None
        };
        self.expect(Tok::Arrow, "`->` after the match pattern")?;
        let body = if matches!(self.peek(), Tok::Indent) { self.indented_block()? } else { wrap_ph(self.expr(0, true)?) };
        Ok(Arm { pat, guard, body })
    }

    fn if_expr(&mut self) -> R<Expr> {
        let t = self.advance();
        let cond = self.expr(0, false)?;
        self.expect(Tok::Then, "`then`")?;
        let min = if self.fl.pipe_stage { PREC_PIPE + 1 } else { 0 };
        let fl = Flags { no_else: true, ..self.fl };
        let a = self.with_flags(fl, |p| p.expr(min, true))?;
        self.expect(Tok::Else, "`else` (an `if` always needs one)")?;
        let b = self.expr(min, true)?;
        Ok(mk(EK::If(Box::new(cond), Box::new(a), Box::new(b)), t.line, t.col))
    }

    // ---------- patterns ----------

    fn pattern(&mut self) -> R<Pat> {
        let first = self.pat_as()?;
        if !matches!(self.peek(), Tok::Or) {
            return Ok(first);
        }
        let mut alts = vec![first];
        while self.eat(&Tok::Or) {
            alts.push(self.pat_as()?);
        }
        Ok(Pat::Or(alts))
    }

    fn pat_as(&mut self) -> R<Pat> {
        let mut p = self.pat_app()?;
        while self.eat(&Tok::As) {
            match self.advance().tok {
                Tok::Ident(n) => p = Pat::As(Box::new(p), intern(&n)),
                _ => return self.err("expected a name after `as`"),
            }
        }
        Ok(p)
    }

    fn starts_pat_atom(&self) -> bool {
        matches!(
            self.peek(),
            Tok::Int(_)
                | Tok::Float(_)
                | Tok::Char(_)
                | Tok::Str(_)
                | Tok::True
                | Tok::False
                | Tok::Ident(_)
                | Tok::Underscore
                | Tok::Caret
                | Tok::LParen
                | Tok::LBracket
                | Tok::LBrace
                | Tok::Upper(_)
        )
    }

    fn pat_app(&mut self) -> R<Pat> {
        if let Tok::Upper(n) = self.peek() {
            let name = intern(n);
            self.advance();
            if matches!(self.peek(), Tok::LBrace) {
                let (fs, rest) = self.record_pat_fields()?;
                return Ok(Pat::VariantRec(name, fs, rest));
            }
            let mut args = Vec::new();
            while self.starts_pat_atom() {
                args.push(self.pat_atom()?);
            }
            return Ok(Pat::Variant(name, args));
        }
        let a = self.pat_atom()?;
        if matches!(self.peek(), Tok::DotDot | Tok::DotDotEq) {
            let incl = matches!(self.advance().tok, Tok::DotDotEq);
            let b = self.pat_atom()?;
            return match (a, b) {
                (Pat::Lit(lo), Pat::Lit(hi)) => Ok(Pat::Range(lo, hi, incl)),
                _ => self.err("range patterns need literal bounds, like `0..10` or `'a'..='z'`"),
            };
        }
        Ok(a)
    }

    fn record_pat_fields(&mut self) -> R<(Vec<(Sym, Pat)>, bool)> {
        self.expect(Tok::LBrace, "`{`")?;
        self.nested(|p| {
            let mut fields = Vec::new();
            let mut rest = false;
            while !matches!(p.peek(), Tok::RBrace) {
                if p.eat(&Tok::DotDot) {
                    rest = true;
                } else {
                    let Tok::Ident(name) = p.advance().tok else { return p.err("expected a field name") };
                    let name = intern(&name);
                    let pat = if p.eat(&Tok::Colon) { p.pattern()? } else { Pat::Bind(name) };
                    fields.push((name, pat));
                }
                if !p.eat(&Tok::Comma) {
                    break;
                }
            }
            p.expect(Tok::RBrace, "`,` or `}`")?;
            Ok((fields, rest))
        })
    }

    fn pat_atom(&mut self) -> R<Pat> {
        let t = self.cur().clone();
        match t.tok {
            Tok::Int(n) => {
                self.advance();
                Ok(Pat::Lit(Value::Int(n)))
            }
            Tok::Float(x) => {
                self.advance();
                Ok(Pat::Lit(Value::Float(x)))
            }
            Tok::Char(c) => {
                self.advance();
                Ok(Pat::Lit(Value::Char(c)))
            }
            Tok::True | Tok::False => {
                self.advance();
                Ok(Pat::Lit(Value::Bool(matches!(t.tok, Tok::True))))
            }
            Tok::Str(parts) => {
                self.advance();
                template(&parts, t.line, t.col)
            }
            Tok::Ident(n) => {
                self.advance();
                Ok(Pat::Bind(intern(&n)))
            }
            Tok::Underscore => {
                self.advance();
                Ok(Pat::Wild)
            }
            Tok::Caret => {
                self.advance();
                match self.advance().tok {
                    Tok::Ident(n) => Ok(Pat::Pin(intern(&n))),
                    _ => self.err("expected a name after `^`"),
                }
            }
            Tok::Upper(n) => {
                self.advance();
                Ok(Pat::Variant(intern(&n), vec![]))
            }
            Tok::LParen => {
                self.advance();
                if self.eat(&Tok::RParen) {
                    return Ok(Pat::Lit(Value::Unit));
                }
                self.nested(|p| {
                    let first = p.pattern()?;
                    if p.eat(&Tok::Comma) {
                        let mut items = vec![first];
                        while !matches!(p.peek(), Tok::RParen) {
                            items.push(p.pattern()?);
                            if !p.eat(&Tok::Comma) {
                                break;
                            }
                        }
                        p.expect(Tok::RParen, "`)`")?;
                        Ok(Pat::Tuple(items))
                    } else {
                        p.expect(Tok::RParen, "`)`")?;
                        Ok(first)
                    }
                })
            }
            Tok::LBracket => {
                self.advance();
                self.nested(|p| {
                    let (mut before, mut after, mut rest) = (Vec::new(), Vec::new(), None);
                    while !matches!(p.peek(), Tok::RBracket) {
                        if p.eat(&Tok::DotDot) {
                            if rest.is_some() {
                                return p.err("a list pattern can only have one `..`");
                            }
                            let name = if let Tok::Ident(n) = p.peek() {
                                let s = intern(n);
                                p.advance();
                                Some(s)
                            } else {
                                p.eat(&Tok::Underscore);
                                None
                            };
                            rest = Some(name);
                        } else {
                            let pat = p.pattern()?;
                            if rest.is_some() { after.push(pat) } else { before.push(pat) }
                        }
                        if !p.eat(&Tok::Comma) {
                            break;
                        }
                    }
                    p.expect(Tok::RBracket, "`,` or `]`")?;
                    Ok(Pat::List { before, rest, after })
                })
            }
            Tok::LBrace => {
                let (fs, rest) = self.record_pat_fields()?;
                Ok(Pat::Record(fs, rest))
            }
            ref other => self.err(&format!("expected a pattern, found {}", other.describe())),
        }
    }
}
