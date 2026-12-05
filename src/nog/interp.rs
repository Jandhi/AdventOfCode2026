//! Tree-walking evaluator: environments, function application (with tail
//! calls), pattern matching, operators, and lazy sequence iteration.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;

use im::OrdMap;

use super::ast::*;
use super::builtins::BUILTINS;
use super::parser::{Item, Program};
use super::value::*;
use super::{intern, sym_name, Error, Sym, R};

pub type VIter<'a> = Box<dyn Iterator<Item = R<Value>> + 'a>;

#[derive(Clone)]
enum Global {
    None,
    Val(Value),
    Thunk(usize),
}

enum TState {
    Todo,
    Running,
    Done,
}

struct Thunk {
    stmt: Stmt,
    state: RefCell<TState>,
}

/// Result of evaluating an expression in tail position: either a value, or
/// a call still to be made (so self-recursion can loop instead of nesting).
enum Tail {
    Val(Value),
    Call(Value, Vec<Value>, u32, u32),
}

pub struct Interp {
    globals: RefCell<Vec<Global>>,
    thunks: Vec<Thunk>,
    ctors: HashMap<Sym, (Rc<EnumDef>, usize)>,
    user_defined: HashSet<Sym>,
    pub option: Rc<EnumDef>,
    /// Line of the call being made (for `dbg`).
    pub cur_line: Cell<u32>,
    /// Folder that `read` paths are relative to (the `.nog` file's folder).
    pub base_dir: PathBuf,
    /// Paths given to `read`, in order (shown by the runner).
    pub reads: RefCell<Vec<String>>,
}

fn make_enum(id: usize, name: Sym, variants: Vec<(Sym, Vec<Sym>, bool)>) -> Rc<EnumDef> {
    let def = Rc::new(EnumDef {
        id,
        name,
        variants: variants.into_iter().map(|(name, fields, named)| VariantDef { name, fields, named }).collect(),
        units: RefCell::new(Vec::new()),
    });
    let units = def
        .variants
        .iter()
        .enumerate()
        .map(|(tag, v)| {
            (v.fields.is_empty() && !v.named)
                .then(|| Value::Variant(Rc::new(VariantVal { def: def.clone(), tag, fields: vec![] })))
        })
        .collect();
    *def.units.borrow_mut() = units;
    def
}

fn bad_op(op: BinOp, a: &Value, b: &Value) -> Error {
    Error::new(format!("can't use `{}` on {} and {}", op.sym(), Repr(a), Repr(b)))
}

fn overflow() -> Error {
    Error::new("integer overflow (Nog ints are 64-bit)")
}

pub fn truthy(v: &Value) -> R<bool> {
    match v {
        Value::Bool(b) => Ok(*b),
        _ => Err(Error::new(format!("expected true or false, got {}", Repr(v)))),
    }
}

impl Interp {
    /// Prepares `program` to run. `input` is not bound here: the program may
    /// define it (`input = read "example.txt"`), and the runner can bind or
    /// override it with [`Interp::set_input`].
    pub fn new(program: Program, base_dir: PathBuf) -> R<Interp> {
        let option = make_enum(0, intern("Option"), vec![(intern("Some"), vec![intern("x")], false), (intern("None"), vec![], false)]);
        let mut it = Interp {
            globals: RefCell::new(Vec::new()),
            thunks: Vec::new(),
            ctors: HashMap::new(),
            user_defined: HashSet::new(),
            option: option.clone(),
            cur_line: Cell::new(0),
            base_dir,
            reads: RefCell::new(Vec::new()),
        };
        for b in BUILTINS {
            it.set_global(intern(b.name), Global::Val(Value::Func(Rc::new(Func::Builtin(b)))));
        }
        it.register_enum(&option);

        let mut enum_id = 1;
        for item in program.items {
            match item {
                Item::Enum(d) => {
                    let def = make_enum(enum_id, d.name, d.variants);
                    enum_id += 1;
                    it.define(d.name)?;
                    it.set_global(d.name, Global::Val(Value::Type(def.clone())));
                    for v in &def.variants {
                        it.define(v.name)?;
                    }
                    it.register_enum(&def);
                }
                Item::Bind(stmt) => {
                    let idx = it.thunks.len();
                    let mut names = Vec::new();
                    stmt.pat.binds(&mut names);
                    for n in names {
                        it.define(n).map_err(|e| e.at(stmt.line, stmt.col))?;
                        it.set_global(n, Global::Thunk(idx));
                    }
                    it.thunks.push(Thunk { stmt, state: RefCell::new(TState::Todo) });
                }
            }
        }
        Ok(it)
    }

    fn define(&mut self, s: Sym) -> R<()> {
        if !self.user_defined.insert(s) {
            return Err(Error::new(format!(
                "`{}` is defined twice at the top level (shadowing is only allowed inside blocks)",
                sym_name(s)
            )));
        }
        Ok(())
    }

    fn register_enum(&mut self, def: &Rc<EnumDef>) {
        for (tag, v) in def.variants.iter().enumerate() {
            self.ctors.insert(v.name, (def.clone(), tag));
            let value = match &def.units.borrow()[tag] {
                Some(unit) => unit.clone(),
                None => Value::Func(Rc::new(Func::Ctor(def.clone(), tag))),
            };
            self.set_global(v.name, Global::Val(value));
        }
    }

    fn set_global(&self, s: Sym, g: Global) {
        let mut gs = self.globals.borrow_mut();
        let i = s as usize;
        if gs.len() <= i {
            gs.resize(i + 1, Global::None);
        }
        gs[i] = g;
    }

    /// Whether the program itself defines the top-level name `name`.
    pub fn defines(&self, name: &str) -> bool {
        self.user_defined.contains(&intern(name))
    }

    /// Binds `input` to `text`, replacing the program's own `input` if it has one.
    pub fn set_input(&self, text: &str) {
        self.set_global(intern("input"), Global::Val(Value::str(text)));
    }

    /// Evaluates a top-level name defined by the program (`part1`, `part2`).
    /// `None` if the program doesn't define it.
    pub fn part(&self, name: &str) -> Option<R<Value>> {
        let s = intern(name);
        self.user_defined.contains(&s).then(|| self.global(s))
    }

    // ---------- names ----------

    pub fn lookup(&self, s: Sym, env: &Env) -> R<Value> {
        let mut cur = env.as_ref();
        while let Some(fr) = cur {
            for (n, v) in fr.vars.borrow().iter().rev() {
                if *n == s {
                    if let Some(v) = v {
                        return Ok(v.clone());
                    }
                }
            }
            cur = fr.parent.as_ref();
        }
        self.global(s)
    }

    fn global(&self, s: Sym) -> R<Value> {
        let g = self.globals.borrow().get(s as usize).cloned().unwrap_or(Global::None);
        match g {
            Global::Val(v) => Ok(v),
            Global::Thunk(i) => {
                self.force(i)?;
                self.global(s)
            }
            Global::None => Err(Error::new(format!("unknown name `{}`", sym_name(s)))),
        }
    }

    fn force(&self, i: usize) -> R<()> {
        let th = &self.thunks[i];
        match *th.state.borrow() {
            TState::Done => return Ok(()),
            TState::Running => {
                let mut names = Vec::new();
                th.stmt.pat.binds(&mut names);
                let names: Vec<String> = names.iter().map(|s| format!("`{}`", sym_name(*s))).collect();
                return Err(Error::new(format!(
                    "{} needs its own value to compute itself (a definition that isn't a function can't refer to itself)",
                    names.join(", ")
                ))
                .at(th.stmt.line, th.stmt.col));
            }
            TState::Todo => {}
        }
        *th.state.borrow_mut() = TState::Running;
        let result = self.eval(&th.stmt.expr, &None).and_then(|v| {
            let mut binds = Vec::new();
            if self.match_pat(&th.stmt.pat, &v, &None, &mut binds)? {
                Ok(binds)
            } else {
                Err(Error::new(format!("the value {} doesn't match the pattern on the left of `=`", Repr(&v)))
                    .at(th.stmt.line, th.stmt.col))
            }
        });
        match result {
            Ok(binds) => {
                for (s, v) in binds {
                    self.set_global(s, Global::Val(v));
                }
                *th.state.borrow_mut() = TState::Done;
                Ok(())
            }
            Err(e) => {
                *th.state.borrow_mut() = TState::Todo;
                Err(e)
            }
        }
    }

    // ---------- evaluation ----------

    pub fn eval(&self, e: &Expr, env: &Env) -> R<Value> {
        let at = |er: Error| er.at(e.line, e.col);
        match &e.kind {
            EK::Lit(v) => Ok(v.clone()),
            EK::Var(s) | EK::Ctor(s) => self.lookup(*s, env).map_err(at),
            EK::Str { parts, .. } => {
                let parts = parts.as_ref().map_err(|er| er.clone())?;
                let mut s = String::new();
                for p in parts {
                    match p {
                        SPart::Lit(l) => s.push_str(l),
                        SPart::Expr(x) => s.push_str(&self.eval(x, env)?.to_string()),
                    }
                }
                Ok(Value::str(s))
            }
            EK::Placeholder(_) => Err(at(Error::new("`?` can't be used here"))),
            EK::Wild => Err(at(Error::new("`_` can only be used in patterns"))),
            EK::Pin(_) => Err(at(Error::new("`^name` can only be used in patterns"))),
            EK::Tuple(xs) => Ok(Value::tuple(xs.iter().map(|x| self.eval(x, env)).collect::<R<_>>()?)),
            EK::List(elems) => {
                let mut out = Vec::with_capacity(elems.len());
                for el in elems {
                    match el {
                        Elem::Item(x) => out.push(self.eval(x, env)?),
                        Elem::Spread(Some(x)) => {
                            let v = self.eval(x, env)?;
                            match &v {
                                Value::List(l) => out.extend(l.iter().cloned()),
                                _ => {
                                    for y in self.iter(&v).map_err(at)? {
                                        out.push(y?);
                                    }
                                }
                            }
                        }
                        Elem::Spread(None) => return Err(at(Error::new("a bare `..` can only be used in a pattern"))),
                    }
                }
                Ok(Value::list(out))
            }
            EK::Record(fs, rest) => {
                if *rest {
                    return Err(at(Error::new("`..` in a record can only be used in a pattern")));
                }
                let fields = fs.iter().map(|(k, x)| Ok((*k, self.eval(x, env)?))).collect::<R<_>>()?;
                Ok(Value::record(fields))
            }
            EK::MapLit(kvs) => {
                let mut m = OrdMap::new();
                for (k, v) in kvs {
                    m.insert(self.eval(k, env)?, self.eval(v, env)?);
                }
                Ok(Value::Map(m))
            }
            EK::Lambda(l) => Ok(Value::Func(Rc::new(Func::Closure(l.clone(), env.clone())))),
            EK::App(..) | EK::Pipe(..) | EK::If(..) | EK::Match(..) | EK::Block(..) => {
                let t = self.eval_tail(e, env)?;
                self.finish(t)
            }
            EK::Method(recv, name) => {
                let r = self.eval(recv, env)?;
                if let Some(v) = self.field(&r, *name) {
                    return Ok(v);
                }
                let f = self.lookup(*name, env).map_err(|_| {
                    at(Error::new(format!(
                        "{} has no field `{n}`, and there is no function `{n}`",
                        Repr(&r),
                        n = sym_name(*name)
                    )))
                })?;
                self.bind_method(f, r).map_err(at)
            }
            EK::TupleIndex(recv, i) => {
                let r = self.eval(recv, env)?;
                self.tuple_index(&r, *i).map_err(at)
            }
            EK::Index(coll, idx) => {
                let c = self.eval(coll, env)?;
                let i = self.eval(idx, env)?;
                self.index(&c, &i).map_err(at)
            }
            EK::Slice(coll, lo, hi, incl) => {
                let c = self.eval(coll, env)?;
                let end = |e: &Option<Box<Expr>>| -> R<Option<i64>> {
                    let Some(e) = e else { return Ok(None) };
                    match self.eval(e, env)? {
                        Value::Int(n) => Ok(Some(n)),
                        v => Err(Error::new(format!("a slice needs int bounds, got {}", Repr(&v))).at(e.line, e.col)),
                    }
                };
                let (lo, hi) = (end(lo)?, end(hi)?);
                self.slice(&c, lo, hi, *incl).map_err(at)
            }
            EK::Bin(BinOp::And, a, b) => {
                if truthy(&self.eval(a, env)?).map_err(at)? {
                    Ok(Value::Bool(truthy(&self.eval(b, env)?).map_err(at)?))
                } else {
                    Ok(Value::Bool(false))
                }
            }
            EK::Bin(BinOp::Or, a, b) => {
                if truthy(&self.eval(a, env)?).map_err(at)? {
                    Ok(Value::Bool(true))
                } else {
                    Ok(Value::Bool(truthy(&self.eval(b, env)?).map_err(at)?))
                }
            }
            EK::Bin(op, a, b) => {
                let a = self.eval(a, env)?;
                let b = self.eval(b, env)?;
                self.binop(*op, a, b).map_err(at)
            }
            EK::Neg(x) => {
                let v = self.eval(x, env)?;
                self.negate(&v).map_err(at)
            }
            EK::Not(x) => Ok(Value::Bool(!truthy(&self.eval(x, env)?).map_err(at)?)),
            EK::Fallback(a, b) => match self.eval(a, env) {
                Ok(v) => match self.as_option(&v) {
                    Some(Some(x)) => Ok(x),
                    Some(None) => self.eval(b, env),
                    None => Ok(v),
                },
                Err(er) if er.miss => self.eval(b, env),
                Err(er) => Err(er),
            },
            EK::OpFunc(op) => Ok(Value::Func(Rc::new(Func::Op(*op)))),
        }
    }

    fn eval_tail(&self, e: &Expr, env: &Env) -> R<Tail> {
        match &e.kind {
            EK::App(f, args) => {
                let fv = self.eval(f, env)?;
                let mut av = Vec::with_capacity(args.len());
                for a in args {
                    av.push(self.eval(a, env)?);
                }
                Ok(Tail::Call(fv, av, e.line, e.col))
            }
            EK::Pipe(x, f) => {
                let xv = self.eval(x, env)?;
                let fv = self.eval(f, env)?;
                Ok(Tail::Call(fv, vec![xv], f.line, f.col))
            }
            EK::If(c, a, b) => {
                if truthy(&self.eval(c, env)?).map_err(|er| er.at(c.line, c.col))? {
                    self.eval_tail(a, env)
                } else {
                    self.eval_tail(b, env)
                }
            }
            EK::Match(Some(subject), def) => {
                let v = self.eval(subject, env)?;
                self.match_arms(&def.arms, v, env).map_err(|er| er.at(e.line, e.col))
            }
            EK::Match(None, def) => Ok(Tail::Val(Value::Func(Rc::new(Func::MatchFn(def.clone(), env.clone()))))),
            EK::Block(stmts, last) => {
                let env = self.exec_stmts(stmts, env)?;
                self.eval_tail(last, &env)
            }
            _ => Ok(Tail::Val(self.eval(e, env)?)),
        }
    }

    fn finish(&self, t: Tail) -> R<Value> {
        match t {
            Tail::Val(v) => Ok(v),
            Tail::Call(f, args, line, col) => {
                self.cur_line.set(line);
                self.apply(f, args).map_err(|er| er.at(line, col))
            }
        }
    }

    fn exec_stmts(&self, stmts: &[Stmt], env: &Env) -> R<Env> {
        let mut env = env.clone();
        for s in stmts {
            let mut names = Vec::new();
            s.pat.binds(&mut names);
            let frame = Rc::new(Frame { vars: RefCell::new(names.iter().map(|n| (*n, None)).collect()), parent: env });
            let new_env = Some(frame.clone());
            let v = self.eval(&s.expr, &new_env)?;
            let mut binds = Vec::new();
            if !self.match_pat(&s.pat, &v, &new_env, &mut binds)? {
                return Err(Error::new(format!("the value {} doesn't match the pattern on the left of `=`", Repr(&v)))
                    .at(s.line, s.col));
            }
            *frame.vars.borrow_mut() = binds.into_iter().map(|(n, v)| (n, Some(v))).collect();
            env = new_env;
        }
        Ok(env)
    }

    fn match_arms(&self, arms: &[Arm], v: Value, env: &Env) -> R<Tail> {
        for arm in arms {
            let mut binds = Vec::new();
            if self.match_pat(&arm.pat, &v, env, &mut binds)? {
                let env2 = if binds.is_empty() { env.clone() } else { Frame::new(binds, env) };
                if let Some(g) = &arm.guard {
                    if !truthy(&self.eval(g, &env2)?).map_err(|er| er.at(g.line, g.col))? {
                        continue;
                    }
                }
                return self.eval_tail(&arm.body, &env2);
            }
        }
        Err(Error::new(format!("no match arm matches {}", Repr(&v))))
    }

    // ---------- application ----------

    pub fn apply(&self, f: Value, mut args: Vec<Value>) -> R<Value> {
        let Value::Func(func) = f else {
            return Err(Error::new(format!(
                "{} is not a function, but it was given {} argument{}",
                Repr(&f),
                args.len(),
                if args.len() == 1 { "" } else { "s" }
            )));
        };
        let arity = func.arity();
        if args.len() < arity {
            return Ok(Value::Func(Rc::new(Func::Partial { f: func, pre: args, recv: None })));
        }
        if args.len() == arity {
            return self.call_exact(&func, args);
        }
        let rest = args.split_off(arity);
        let r = self.call_exact(&func, args)?;
        self.apply(r, rest)
    }

    pub fn call1(&self, f: &Value, x: Value) -> R<Value> {
        self.apply(f.clone(), vec![x])
    }

    pub fn call2(&self, f: &Value, x: Value, y: Value) -> R<Value> {
        self.apply(f.clone(), vec![x, y])
    }

    fn call_exact(&self, func: &Rc<Func>, args: Vec<Value>) -> R<Value> {
        match &**func {
            Func::Closure(lam, env) => self.call_closure(lam.clone(), env.clone(), args),
            Func::MatchFn(def, env) => {
                let v = args.into_iter().next().unwrap();
                let t = self.match_arms(&def.arms, v, env)?;
                self.finish(t)
            }
            Func::Builtin(b) => (b.f)(self, args),
            Func::Partial { f, pre, recv } => {
                let mut all = Vec::with_capacity(pre.len() + args.len() + 1);
                all.extend(pre.iter().cloned());
                all.extend(args);
                if let Some(r) = recv {
                    all.push(r.clone());
                }
                self.call_exact(f, all)
            }
            Func::Compose(f, g) => {
                let x = self.apply(f.clone(), args)?;
                self.apply(g.clone(), vec![x])
            }
            Func::Memo { f, cache, .. } => {
                if let Some(v) = cache.borrow().get(&args) {
                    return Ok(v.clone());
                }
                let v = self.apply(f.clone(), args.clone())?;
                cache.borrow_mut().insert(args, v.clone());
                Ok(v)
            }
            Func::Ctor(def, tag) => {
                let vd = &def.variants[*tag];
                let fields = if vd.named {
                    let Some(Value::Record(r)) = args.first() else {
                        return Err(Error::new(format!(
                            "`{}` takes named fields: {} {{ {} }}",
                            sym_name(vd.name),
                            sym_name(vd.name),
                            vd.fields.iter().map(|f| sym_name(*f).to_string()).collect::<Vec<_>>().join(", ")
                        )));
                    };
                    let mut out = Vec::with_capacity(vd.fields.len());
                    for fname in &vd.fields {
                        match r.iter().find(|(k, _)| k == fname) {
                            Some((_, v)) => out.push(v.clone()),
                            None => {
                                return Err(Error::new(format!(
                                    "`{}` is missing the field `{}`",
                                    sym_name(vd.name),
                                    sym_name(*fname)
                                )));
                            }
                        }
                    }
                    out
                } else {
                    args
                };
                Ok(Value::Variant(Rc::new(VariantVal { def: def.clone(), tag: *tag, fields })))
            }
            Func::Op(op) => {
                let mut it = args.into_iter();
                let (a, b) = (it.next().unwrap(), it.next().unwrap());
                match op {
                    BinOp::And => Ok(Value::Bool(truthy(&a)? && truthy(&b)?)),
                    BinOp::Or => Ok(Value::Bool(truthy(&a)? || truthy(&b)?)),
                    _ => self.binop(*op, a, b),
                }
            }
        }
    }

    fn call_closure(&self, mut lam: Rc<Lambda>, mut cenv: Env, mut args: Vec<Value>) -> R<Value> {
        loop {
            let mut binds = Vec::with_capacity(args.len());
            for (p, a) in lam.params.iter().zip(&args) {
                if !self.match_pat(p, a, &cenv, &mut binds)? {
                    return Err(Error::new(format!("argument {} doesn't match the function's parameter pattern", Repr(a)))
                        .at(lam.body.line, lam.body.col));
                }
            }
            let env = Frame::new(binds, &cenv);
            match self.eval_tail(&lam.body, &env)? {
                Tail::Val(v) => return Ok(v),
                Tail::Call(f, a, line, col) => {
                    // a tail call to a closure that gets all its arguments: loop instead of recursing
                    if let Value::Func(rf) = &f {
                        if let Func::Closure(l2, e2) = &**rf {
                            if l2.params.len() == a.len() {
                                lam = l2.clone();
                                cenv = e2.clone();
                                args = a;
                                continue;
                            }
                        }
                    }
                    self.cur_line.set(line);
                    return self.apply(f, a).map_err(|er| er.at(line, col));
                }
            }
        }
    }

    /// `x.name` where `x` has no such field: `name` applied with `x` as its last argument.
    fn bind_method(&self, f: Value, recv: Value) -> R<Value> {
        let Value::Func(func) = &f else {
            return Err(Error::new(format!("{} has no such field, and {} is not a function", Repr(&recv), Repr(&f))));
        };
        if func.arity() <= 1 {
            self.apply(f, vec![recv])
        } else {
            Ok(Value::Func(Rc::new(Func::Partial { f: func.clone(), pre: vec![], recv: Some(recv) })))
        }
    }

    // ---------- fields and indexing ----------

    fn field(&self, v: &Value, name: Sym) -> Option<Value> {
        match v {
            Value::Record(r) => r.iter().find(|(k, _)| *k == name).map(|(_, v)| v.clone()),
            Value::Variant(vv) => {
                let vd = &vv.def.variants[vv.tag];
                if !vd.named {
                    return None;
                }
                vd.fields.iter().position(|f| *f == name).map(|i| vv.fields[i].clone())
            }
            Value::Type(def) if &*sym_name(name) == "all" => {
                let units = def.units.borrow();
                Some(Value::list(units.iter().flatten().cloned().collect()))
            }
            _ => None,
        }
    }

    fn tuple_index(&self, v: &Value, i: usize) -> R<Value> {
        let r = match v {
            Value::Pos(a, b) => [*a, *b].get(i).map(|x| Value::Int(*x)),
            Value::Tuple(t) => t.get(i).cloned(),
            Value::List(l) => l.get(i).cloned(),
            Value::Variant(vv) => vv.fields.get(i).cloned(),
            _ => return Err(Error::new(format!("`.{i}` needs a tuple, got {}", Repr(v)))),
        };
        r.ok_or_else(|| Error::new(format!("{} has no element `.{i}`", Repr(v))))
    }

    /// `xs[lo..hi]`: the items from `lo` up to `hi`. Negative ends count
    /// from the back; ends past either side are clamped, as in Python.
    pub fn slice(&self, c: &Value, lo: Option<i64>, hi: Option<i64>, incl: bool) -> R<Value> {
        let len = match c {
            Value::List(l) => l.len(),
            Value::Str(s) => s.chars().count(),
            Value::Char(_) => 1,
            _ => return Err(Error::new(format!("can't slice {}; slicing works on lists and strings", Repr(c)))),
        } as i64;
        let from_back = |n: i64| if n < 0 { n + len } else { n };
        let a = lo.map_or(0, from_back).clamp(0, len) as usize;
        let b = hi.map_or(len, |h| from_back(h) + incl as i64).clamp(0, len) as usize;
        let b = b.max(a);
        Ok(match c {
            Value::List(l) => Value::list(l[a..b].to_vec()),
            _ => Value::str(c.text().unwrap().chars().skip(a).take(b - a).collect::<String>()),
        })
    }

    pub fn index(&self, c: &Value, i: &Value) -> R<Value> {
        let oob = || Error::miss(format!("index {} is out of range for {}", Repr(i), Repr(c)));
        // A negative index counts from the back: `xs[-1]` is the last item.
        let from_back = |n: i64, len: usize| if n < 0 { n + len as i64 } else { n };
        match (c, i) {
            (Value::Map(m), _) => m.get(i).cloned().ok_or_else(|| Error::miss(format!("key {} is not in the map", Repr(i)))),
            (Value::List(l), Value::Int(n)) => {
                usize::try_from(from_back(*n, l.len())).ok().and_then(|n| l.get(n)).cloned().ok_or_else(oob)
            }
            (Value::List(_) | Value::Str(_) | Value::Char(_), Value::Range(lo, hi)) => self.slice(c, Some(*lo), Some(*hi), false),
            (Value::Str(s), Value::Int(n)) => {
                let n = if *n < 0 { from_back(*n, s.chars().count()) } else { *n };
                let n = usize::try_from(n).map_err(|_| oob())?;
                let c = if s.is_ascii() { s.as_bytes().get(n).map(|b| *b as char) } else { s.chars().nth(n) };
                c.map(Value::Char).ok_or_else(oob)
            }
            (Value::Char(ch), Value::Int(0 | -1)) => Ok(Value::Char(*ch)),
            (Value::Char(_), Value::Int(_)) => Err(oob()),
            (Value::Pos(..) | Value::Tuple(_), Value::Int(n)) => {
                let n = usize::try_from(*n).map_err(|_| oob())?;
                self.tuple_index(c, n).map_err(|_| oob())
            }
            (Value::Range(lo, hi), Value::Int(n)) => {
                let x = lo.checked_add(*n).filter(|x| *n >= 0 && x < hi);
                x.map(Value::Int).ok_or_else(oob)
            }
            _ => Err(Error::new(format!("can't index {} with {}", Repr(c), Repr(i)))),
        }
    }

    // ---------- options ----------

    pub fn some(&self, v: Value) -> Value {
        Value::Variant(Rc::new(VariantVal { def: self.option.clone(), tag: 0, fields: vec![v] }))
    }

    pub fn none(&self) -> Value {
        self.option.units.borrow()[1].clone().unwrap()
    }

    pub fn opt(&self, v: Option<Value>) -> Value {
        match v {
            Some(v) => self.some(v),
            None => self.none(),
        }
    }

    /// `Some(Some(x))` for `Some x`, `Some(None)` for `None`, `None` for other values.
    pub fn as_option(&self, v: &Value) -> Option<Option<Value>> {
        match v {
            Value::Variant(vv) if Rc::ptr_eq(&vv.def, &self.option) => Some(vv.fields.first().cloned()),
            _ => None,
        }
    }

    // ---------- operators ----------

    fn negate(&self, v: &Value) -> R<Value> {
        match v {
            Value::Int(n) => n.checked_neg().map(Value::Int).ok_or_else(overflow),
            Value::Float(x) => Ok(Value::Float(-x)),
            Value::Pos(a, b) => Ok(Value::Pos(a.checked_neg().ok_or_else(overflow)?, b.checked_neg().ok_or_else(overflow)?)),
            Value::Tuple(t) => Ok(Value::tuple(t.iter().map(|x| self.negate(x)).collect::<R<_>>()?)),
            _ => Err(Error::new(format!("can't negate {}", Repr(v)))),
        }
    }

    fn elementwise(&self, op: BinOp, a: &Value, b: &Value) -> R<Value> {
        let (Some(xs), Some(ys)) = (a.tuple_elems(), b.tuple_elems()) else { return Err(bad_op(op, a, b)) };
        if xs.len() != ys.len() {
            return Err(Error::new(format!("can't use `{}` on tuples of different lengths: {} and {}", op.sym(), Repr(a), Repr(b))));
        }
        Ok(Value::tuple(xs.into_iter().zip(ys).map(|(x, y)| self.binop(op, x, y)).collect::<R<_>>()?))
    }

    fn scale(&self, t: &Value, k: i64) -> R<Value> {
        match t {
            Value::Pos(a, b) => Ok(Value::Pos(a.checked_mul(k).ok_or_else(overflow)?, b.checked_mul(k).ok_or_else(overflow)?)),
            _ => {
                let xs = t.tuple_elems().unwrap();
                Ok(Value::tuple(xs.into_iter().map(|x| self.binop(BinOp::Mul, x, Value::Int(k))).collect::<R<_>>()?))
            }
        }
    }

    pub fn binop(&self, op: BinOp, a: Value, b: Value) -> R<Value> {
        use Value::*;
        let float = |v: &Value| match v {
            Int(n) => Some(*n as f64),
            Float(x) => Some(*x),
            _ => None,
        };
        let floats = |a: &Value, b: &Value| match (a, b) {
            (Float(_), _) | (_, Float(_)) => float(a).zip(float(b)),
            _ => None,
        };
        let (a, b) = if matches!(op, BinOp::Add | BinOp::Sub | BinOp::Range | BinOp::RangeIncl) {
            (a.char_form().into_owned(), b.char_form().into_owned())
        } else {
            (a, b)
        };
        match op {
            BinOp::Add => match (&a, &b) {
                (Int(x), Int(y)) => x.checked_add(*y).map(Int).ok_or_else(overflow),
                (Pos(a1, a2), Pos(b1, b2)) => {
                    Ok(Pos(a1.checked_add(*b1).ok_or_else(overflow)?, a2.checked_add(*b2).ok_or_else(overflow)?))
                }
                (Char(c), Int(n)) => u32::try_from(*c as i64 + n)
                    .ok()
                    .and_then(char::from_u32)
                    .map(Char)
                    .ok_or_else(|| bad_op(op, &a, &b)),
                (Pos(..) | Tuple(_), Pos(..) | Tuple(_)) => self.elementwise(op, &a, &b),
                _ => floats(&a, &b).map(|(x, y)| Float(x + y)).ok_or_else(|| bad_op(op, &a, &b)),
            },
            BinOp::Sub => match (&a, &b) {
                (Int(x), Int(y)) => x.checked_sub(*y).map(Int).ok_or_else(overflow),
                (Pos(a1, a2), Pos(b1, b2)) => {
                    Ok(Pos(a1.checked_sub(*b1).ok_or_else(overflow)?, a2.checked_sub(*b2).ok_or_else(overflow)?))
                }
                (Char(x), Char(y)) => Ok(Int(*x as i64 - *y as i64)),
                (Char(c), Int(n)) => u32::try_from(*c as i64 - n)
                    .ok()
                    .and_then(char::from_u32)
                    .map(Char)
                    .ok_or_else(|| bad_op(op, &a, &b)),
                (Pos(..) | Tuple(_), Pos(..) | Tuple(_)) => self.elementwise(op, &a, &b),
                _ => floats(&a, &b).map(|(x, y)| Float(x - y)).ok_or_else(|| bad_op(op, &a, &b)),
            },
            BinOp::Mul => match (&a, &b) {
                (Int(x), Int(y)) => x.checked_mul(*y).map(Int).ok_or_else(overflow),
                (Pos(..) | Tuple(_), Int(k)) => self.scale(&a, *k),
                (Int(k), Pos(..) | Tuple(_)) => self.scale(&b, *k),
                _ => floats(&a, &b).map(|(x, y)| Float(x * y)).ok_or_else(|| bad_op(op, &a, &b)),
            },
            BinOp::Div => match (&a, &b) {
                (Int(_), Int(0)) => Err(Error::new("division by zero")),
                (Int(x), Int(y)) => {
                    let q = x.checked_div(*y).ok_or_else(overflow)?;
                    Ok(Int(if x % y != 0 && ((*x < 0) != (*y < 0)) { q - 1 } else { q }))
                }
                _ => floats(&a, &b).map(|(x, y)| Float(x / y)).ok_or_else(|| bad_op(op, &a, &b)),
            },
            BinOp::Mod => match (&a, &b) {
                (Int(_), Int(0)) => Err(Error::new("`%` by zero")),
                (Int(x), Int(y)) => x.checked_rem_euclid(*y).map(Int).ok_or_else(overflow),
                _ => floats(&a, &b).map(|(x, y)| Float(x.rem_euclid(y))).ok_or_else(|| bad_op(op, &a, &b)),
            },
            BinOp::Concat => match (&a, &b) {
                (Str(_) | Char(_), Str(_) | Char(_)) => Ok(Value::str(format!("{}{}", a.text().unwrap(), b.text().unwrap()))),
                (List(x), List(y)) => {
                    let mut v = Vec::with_capacity(x.len() + y.len());
                    v.extend(x.iter().cloned());
                    v.extend(y.iter().cloned());
                    Ok(Value::list(v))
                }
                _ => Err(bad_op(op, &a, &b)),
            },
            BinOp::Range | BinOp::RangeIncl => {
                let incl = op == BinOp::RangeIncl;
                match (&a, &b) {
                    (Int(x), Int(y)) => Ok(Range(*x, if incl { y.checked_add(1).ok_or_else(overflow)? } else { *y })),
                    (Char(x), Char(y)) => {
                        let v: Vec<Value> = if incl { (*x..=*y).map(Char).collect() } else { (*x..*y).map(Char).collect() };
                        Ok(Value::list(v))
                    }
                    _ => Err(bad_op(op, &a, &b)),
                }
            }
            BinOp::Eq => Ok(Bool(a == b)),
            BinOp::Ne => Ok(Bool(a != b)),
            BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                let ord = match floats(&a, &b) {
                    Some((x, y)) => x.total_cmp(&y),
                    None => a.cmp(&b),
                };
                Ok(Bool(match op {
                    BinOp::Lt => ord.is_lt(),
                    BinOp::Le => ord.is_le(),
                    BinOp::Gt => ord.is_gt(),
                    _ => ord.is_ge(),
                }))
            }
            BinOp::In => Ok(Bool(self.contains(&b, &a)?)),
            BinOp::NotIn => Ok(Bool(!self.contains(&b, &a)?)),
            BinOp::And | BinOp::Or => unreachable!("handled with short-circuiting"),
            BinOp::Compose => Ok(Func(Rc::new(super::value::Func::Compose(a, b)))),
        }
    }

    /// `x in c`
    pub fn contains(&self, c: &Value, x: &Value) -> R<bool> {
        Ok(match (c, x) {
            (Value::List(l), _) => l.contains(x),
            (Value::Set(s), _) => s.contains(x),
            (Value::Map(m), _) => m.contains_key(x),
            (Value::Range(lo, hi), Value::Int(n)) => lo <= n && n < hi,
            (Value::Range(..), _) => false,
            (Value::Str(_) | Value::Char(_), Value::Str(_) | Value::Char(_)) => {
                c.text().unwrap().contains(&*x.text().unwrap())
            }
            (Value::Pos(..) | Value::Tuple(_), _) => c.tuple_elems().unwrap().contains(x),
            _ => {
                for y in self.iter(c)? {
                    if y? == *x {
                        return Ok(true);
                    }
                }
                false
            }
        })
    }

    // ---------- pattern matching ----------

    pub fn match_pat(&self, p: &Pat, v: &Value, env: &Env, out: &mut Vec<(Sym, Value)>) -> R<bool> {
        match p {
            Pat::Wild => Ok(true),
            Pat::Bind(s) => {
                out.push((*s, v.clone()));
                Ok(true)
            }
            Pat::Lit(l) => Ok(l == v),
            Pat::Tuple(ps) => {
                match v {
                    Value::Pos(a, b) if ps.len() == 2 => {
                        Ok(self.match_pat(&ps[0], &Value::Int(*a), env, out)? && self.match_pat(&ps[1], &Value::Int(*b), env, out)?)
                    }
                    Value::Tuple(t) if t.len() == ps.len() => {
                        for (p, x) in ps.iter().zip(t.iter()) {
                            if !self.match_pat(p, x, env, out)? {
                                return Ok(false);
                            }
                        }
                        Ok(true)
                    }
                    _ => Ok(false),
                }
            }
            Pat::List { before, rest, after } => {
                let items: Cow<[Value]> = match v {
                    Value::List(l) => Cow::Borrowed(l.as_slice()),
                    Value::Str(_) | Value::Char(_) => Cow::Owned(v.text().unwrap().chars().map(Value::Char).collect()),
                    _ => return Ok(false),
                };
                let n = items.len();
                let fixed = before.len() + after.len();
                if (rest.is_none() && n != fixed) || n < fixed {
                    return Ok(false);
                }
                for (p, x) in before.iter().zip(items.iter()) {
                    if !self.match_pat(p, x, env, out)? {
                        return Ok(false);
                    }
                }
                for (p, x) in after.iter().zip(items[n - after.len()..].iter()) {
                    if !self.match_pat(p, x, env, out)? {
                        return Ok(false);
                    }
                }
                if let Some(Some(name)) = rest {
                    let mid = &items[before.len()..n - after.len()];
                    let rest_val = match v {
                        Value::Str(_) | Value::Char(_) => Value::str(mid.iter().map(|c| if let Value::Char(c) = c { *c } else { '?' }).collect::<String>()),
                        _ => Value::list(mid.to_vec()),
                    };
                    out.push((*name, rest_val));
                }
                Ok(true)
            }
            Pat::Variant(name, args) => {
                let (def, tag) = self.ctor(*name)?;
                match v {
                    Value::Variant(vv) if Rc::ptr_eq(&vv.def, def) && vv.tag == *tag => {
                        if vv.def.variants[*tag].named {
                            return if args.is_empty() {
                                Ok(true)
                            } else {
                                Err(Error::new(format!("`{}` has named fields: match it with `{} {{ ... }}`", sym_name(*name), sym_name(*name))))
                            };
                        }
                        if args.len() != vv.fields.len() {
                            return Err(Error::new(format!(
                                "the pattern `{}` has {} field(s) but the variant has {}",
                                sym_name(*name),
                                args.len(),
                                vv.fields.len()
                            )));
                        }
                        for (p, x) in args.iter().zip(&vv.fields) {
                            if !self.match_pat(p, x, env, out)? {
                                return Ok(false);
                            }
                        }
                        Ok(true)
                    }
                    _ => Ok(false),
                }
            }
            Pat::VariantRec(name, fields, _rest) => {
                let (def, tag) = self.ctor(*name)?;
                match v {
                    Value::Variant(vv) if Rc::ptr_eq(&vv.def, def) && vv.tag == *tag => {
                        let vd = &def.variants[*tag];
                        for (fname, p) in fields {
                            let Some(i) = vd.fields.iter().position(|f| f == fname) else {
                                return Err(Error::new(format!("`{}` has no field `{}`", sym_name(*name), sym_name(*fname))));
                            };
                            if !self.match_pat(p, &vv.fields[i], env, out)? {
                                return Ok(false);
                            }
                        }
                        Ok(true)
                    }
                    _ => Ok(false),
                }
            }
            Pat::Record(fields, rest) => {
                let Value::Record(r) = v else { return Ok(false) };
                if !rest && r.len() != fields.len() {
                    return Ok(false);
                }
                for (fname, p) in fields {
                    match r.iter().find(|(k, _)| k == fname) {
                        Some((_, x)) => {
                            if !self.match_pat(p, x, env, out)? {
                                return Ok(false);
                            }
                        }
                        None => return Ok(false),
                    }
                }
                Ok(true)
            }
            Pat::Range(lo, hi, incl) => {
                let v = &*v.char_form();
                if std::mem::discriminant(lo) != std::mem::discriminant(v) {
                    return Ok(false);
                }
                Ok(lo <= v && if *incl { v <= hi } else { v < hi })
            }
            Pat::Or(alts) => {
                for alt in alts {
                    let mark = out.len();
                    if self.match_pat(alt, v, env, out)? {
                        return Ok(true);
                    }
                    out.truncate(mark);
                }
                Ok(false)
            }
            Pat::As(p, name) => {
                if self.match_pat(p, v, env, out)? {
                    out.push((*name, v.clone()));
                    Ok(true)
                } else {
                    Ok(false)
                }
            }
            Pat::Pin(name) => Ok(self.lookup(*name, env)? == *v),
            Pat::Template(parts) => {
                let Some(s) = v.text() else { return Ok(false) };
                Ok(template_match(parts, &s, 0, out))
            }
        }
    }

    fn ctor(&self, name: Sym) -> R<&(Rc<EnumDef>, usize)> {
        self.ctors.get(&name).ok_or_else(|| Error::new(format!("unknown variant `{}`", sym_name(name))))
    }

    // ---------- iteration ----------

    /// Iterates any collection: lists, strings (chars), ranges, maps
    /// (`(key, value)` pairs), sets, tuples, and lazy sequences.
    pub fn iter<'a>(&'a self, v: &Value) -> R<VIter<'a>> {
        Ok(match v {
            Value::List(l) => {
                let l = l.clone();
                Box::new((0..l.len()).map(move |i| Ok(l[i].clone())))
            }
            Value::Str(s) => Box::new(s.chars().map(Value::Char).collect::<Vec<_>>().into_iter().map(Ok)),
            Value::Char(c) => Box::new(std::iter::once(Ok(Value::Char(*c)))),
            Value::Range(a, b) => Box::new((*a..*b).map(|i| Ok(Value::Int(i)))),
            Value::Map(m) => {
                Box::new(m.iter().map(|(k, v)| Value::pair(k.clone(), v.clone())).collect::<Vec<_>>().into_iter().map(Ok))
            }
            Value::Set(s) => Box::new(s.iter().cloned().collect::<Vec<_>>().into_iter().map(Ok)),
            Value::Pos(..) | Value::Tuple(_) => Box::new(v.tuple_elems().unwrap().into_iter().map(Ok)),
            Value::Seq(s) => self.seq_iter(s)?,
            _ => return Err(Error::new(format!("expected a collection, got {}", Repr(v)))),
        })
    }

    pub fn collect(&self, v: &Value) -> R<Vec<Value>> {
        match v {
            Value::List(l) => Ok(l.to_vec()),
            _ => self.iter(v)?.collect(),
        }
    }

    fn seq_iter<'a>(&'a self, s: &Rc<Seq>) -> R<VIter<'a>> {
        Ok(match &**s {
            Seq::Iterate(f, x) => {
                let f = f.clone();
                let mut cur = x.clone();
                let (mut started, mut failed) = (false, false);
                // each element is computed only when asked for
                Box::new(std::iter::from_fn(move || {
                    if failed {
                        return None;
                    }
                    if !started {
                        started = true;
                        return Some(Ok(cur.clone()));
                    }
                    match self.call1(&f, cur.clone()) {
                        Ok(n) => {
                            cur = n.clone();
                            Some(Ok(n))
                        }
                        Err(e) => {
                            failed = true;
                            Some(Err(e))
                        }
                    }
                }))
            }
            Seq::Repeat(x) => {
                let x = x.clone();
                Box::new(std::iter::repeat_with(move || Ok(x.clone())))
            }
            Seq::Cycle(l) => {
                let l = l.clone();
                if l.is_empty() {
                    Box::new(std::iter::empty())
                } else {
                    Box::new((0..).map(move |i| Ok(l[i % l.len()].clone())))
                }
            }
            Seq::Map(f, src) => {
                let f = f.clone();
                Box::new(self.iter(src)?.map(move |r| r.and_then(|x| self.call1(&f, x))))
            }
            Seq::Filter(f, src, keep) => {
                let (f, keep) = (f.clone(), *keep);
                Box::new(self.iter(src)?.filter_map(move |r| match r {
                    Ok(x) => match self.call1(&f, x.clone()).and_then(|b| truthy(&b)) {
                        Ok(b) if b == keep => Some(Ok(x)),
                        Ok(_) => None,
                        Err(e) => Some(Err(e)),
                    },
                    Err(e) => Some(Err(e)),
                }))
            }
            Seq::FilterMap(f, src) => {
                let f = f.clone();
                Box::new(self.iter(src)?.filter_map(move |r| match r.and_then(|x| self.call1(&f, x)) {
                    Ok(y) => match self.as_option(&y) {
                        Some(Some(z)) => Some(Ok(z)),
                        Some(None) => None,
                        None => Some(Err(Error::new(format!("filter_map's function must return Some or None, got {}", Repr(&y))))),
                    },
                    Err(e) => Some(Err(e)),
                }))
            }
            Seq::FlatMap(f, src) => {
                let f = f.clone();
                Box::new(self.iter(src)?.flat_map(move |r| -> VIter<'a> {
                    match r.and_then(|x| self.call1(&f, x)).and_then(|y| self.iter(&y)) {
                        Ok(it) => it,
                        Err(e) => Box::new(std::iter::once(Err(e))),
                    }
                }))
            }
            Seq::Scan(init, f, src) => {
                let f = f.clone();
                let mut acc = init.clone();
                Box::new(self.iter(src)?.map(move |r| {
                    let x = r?;
                    acc = self.call2(&f, acc.clone(), x)?;
                    Ok(acc.clone())
                }))
            }
            Seq::Enumerate(src) => {
                Box::new(self.iter(src)?.enumerate().map(|(i, r)| r.map(|x| Value::pair(Value::Int(i as i64), x))))
            }
            Seq::Zip(a, b) => Box::new(self.iter(a)?.zip(self.iter(b)?).map(|(x, y)| Ok(Value::pair(x?, y?)))),
            Seq::Drop(n, src) => Box::new(self.iter(src)?.skip(*n)),
            Seq::DropWhile(f, src) => {
                let f = f.clone();
                let mut dropping = true;
                Box::new(self.iter(src)?.filter_map(move |r| {
                    let x = match r {
                        Ok(x) => x,
                        Err(e) => return Some(Err(e)),
                    };
                    if dropping {
                        match self.call1(&f, x.clone()).and_then(|b| truthy(&b)) {
                            Ok(true) => return None,
                            Ok(false) => dropping = false,
                            Err(e) => return Some(Err(e)),
                        }
                    }
                    Some(Ok(x))
                }))
            }
        })
    }
}

/// Matches a string template, with lazy captures and backtracking.
fn template_match(parts: &[TPart], s: &str, pos: usize, out: &mut Vec<(Sym, Value)>) -> bool {
    let Some(first) = parts.first() else { return pos == s.len() };
    let rest = &parts[1..];
    match first {
        TPart::Lit(l) => s[pos..].starts_with(l.as_str()) && template_match(rest, s, pos + l.len(), out),
        TPart::Hole(name, ty) => {
            let candidates: Vec<usize> = if *ty == HoleTy::Char {
                s[pos..].chars().next().map(|c| pos + c.len_utf8()).into_iter().collect()
            } else if rest.is_empty() {
                vec![s.len()]
            } else if let TPart::Lit(l) = &rest[0] {
                s[pos..].match_indices(l.as_str()).map(|(i, _)| pos + i).collect()
            } else {
                s[pos..].char_indices().map(|(i, _)| pos + i).chain(std::iter::once(s.len())).collect()
            };
            for end in candidates {
                let Some(v) = convert_capture(&s[pos..end], *ty) else { continue };
                let mark = out.len();
                if let Some(n) = name {
                    out.push((*n, v));
                }
                if template_match(rest, s, end, out) {
                    return true;
                }
                out.truncate(mark);
            }
            false
        }
    }
}

fn convert_capture(cap: &str, ty: HoleTy) -> Option<Value> {
    match ty {
        HoleTy::Str => Some(Value::str(cap)),
        HoleTy::Int => cap.trim().parse::<i64>().ok().map(Value::Int),
        HoleTy::Float => cap.trim().parse::<f64>().ok().map(Value::Float),
        HoleTy::Char => {
            let mut cs = cap.chars();
            let c = cs.next()?;
            cs.next().is_none().then_some(Value::Char(c))
        }
        HoleTy::Ints => super::builtins::scan_ints(cap).ok().map(|v| Value::list(v.into_iter().map(Value::Int).collect())),
    }
}
