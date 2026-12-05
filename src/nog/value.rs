//! Runtime values.

use std::borrow::Cow;
use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use im::{OrdMap, OrdSet};

use super::ast::{BinOp, Lambda, MatchDef};
use super::interp::Interp;
use super::{sym_name, Sym, R};

/// A chain of local scopes. `None` is the top level (globals).
pub type Env = Option<Rc<Frame>>;

pub struct Frame {
    /// `None` marks a name that is being defined (so recursion can see it
    /// later, while the right-hand side still sees any outer binding).
    pub vars: RefCell<Vec<(Sym, Option<Value>)>>,
    pub parent: Env,
}

impl Frame {
    pub fn new(binds: Vec<(Sym, Value)>, parent: &Env) -> Env {
        let vars = binds.into_iter().map(|(s, v)| (s, Some(v))).collect();
        Some(Rc::new(Frame { vars: RefCell::new(vars), parent: parent.clone() }))
    }
}

#[derive(Clone)]
pub enum Value {
    Unit,
    Bool(bool),
    Int(i64),
    Float(f64),
    Char(char),
    Str(Rc<str>),
    /// A tuple of two ints, stored without allocating (grid positions).
    /// Every 2-int tuple uses this form; [`Value::tuple`] guarantees it.
    Pos(i64, i64),
    Tuple(Rc<[Value]>),
    List(Rc<Vec<Value>>),
    /// Fields sorted by name.
    Record(Rc<[(Sym, Value)]>),
    Map(OrdMap<Value, Value>),
    Set(OrdSet<Value>),
    /// `lo..hi`, end excluded.
    Range(i64, i64),
    Variant(Rc<VariantVal>),
    Func(Rc<Func>),
    /// An enum's name used as a value (`Dir.all`).
    Type(Rc<EnumDef>),
    /// A lazy, possibly infinite sequence.
    Seq(Rc<Seq>),
}

pub struct EnumDef {
    pub id: usize,
    pub name: Sym,
    pub variants: Vec<VariantDef>,
    /// Shared values for the variants without fields.
    pub units: RefCell<Vec<Option<Value>>>,
}

pub struct VariantDef {
    pub name: Sym,
    pub fields: Vec<Sym>,
    pub named: bool,
}

pub struct VariantVal {
    pub def: Rc<EnumDef>,
    pub tag: usize,
    pub fields: Vec<Value>,
}

pub type BFn = fn(&Interp, Vec<Value>) -> R<Value>;

pub struct Builtin {
    pub name: &'static str,
    pub arity: usize,
    pub f: BFn,
}

pub enum Func {
    Closure(Rc<Lambda>, Env),
    /// `match` without a subject.
    MatchFn(Rc<MatchDef>, Env),
    Builtin(&'static Builtin),
    /// Arguments supplied so far; `recv` (from `x.f`) goes last.
    Partial { f: Rc<Func>, pre: Vec<Value>, recv: Option<Value> },
    /// `f >> g`
    Compose(Value, Value),
    Memo { f: Value, arity: usize, cache: RefCell<HashMap<Vec<Value>, Value>> },
    Ctor(Rc<EnumDef>, usize),
    Op(BinOp),
}

impl Func {
    pub fn arity(&self) -> usize {
        match self {
            Func::Closure(l, _) => l.params.len(),
            Func::MatchFn(..) | Func::Compose(..) => 1,
            Func::Builtin(b) => b.arity,
            Func::Partial { f, pre, recv } => f.arity() - pre.len() - recv.is_some() as usize,
            Func::Memo { arity, .. } => *arity,
            Func::Ctor(def, tag) => {
                let v = &def.variants[*tag];
                if v.named { 1 } else { v.fields.len() }
            }
            Func::Op(_) => 2,
        }
    }

    fn name(&self) -> Option<String> {
        match self {
            Func::Builtin(b) => Some(b.name.to_string()),
            Func::Ctor(def, tag) => Some(sym_name(def.variants[*tag].name).to_string()),
            Func::Op(op) => Some(format!("({})", op.sym())),
            Func::Partial { f, .. } | Func::Memo { f: Value::Func(f), .. } => f.name(),
            _ => None,
        }
    }
}

pub enum Seq {
    Iterate(Value, Value),
    Repeat(Value),
    Cycle(Rc<Vec<Value>>),
    Map(Value, Value),
    /// keep when the predicate gives this bool
    Filter(Value, Value, bool),
    FilterMap(Value, Value),
    FlatMap(Value, Value),
    Scan(Value, Value, Value),
    Enumerate(Value),
    Zip(Value, Value),
    Drop(usize, Value),
    DropWhile(Value, Value),
}

impl Value {
    pub fn str(s: impl Into<Rc<str>>) -> Value {
        Value::Str(s.into())
    }

    pub fn tuple(v: Vec<Value>) -> Value {
        if let [Value::Int(a), Value::Int(b)] = v.as_slice() {
            return Value::Pos(*a, *b);
        }
        Value::Tuple(v.into())
    }

    pub fn pair(a: Value, b: Value) -> Value {
        match (&a, &b) {
            (Value::Int(x), Value::Int(y)) => Value::Pos(*x, *y),
            _ => Value::Tuple(Rc::from(vec![a, b])),
        }
    }

    pub fn list(v: Vec<Value>) -> Value {
        Value::List(Rc::new(v))
    }

    pub fn record(mut fields: Vec<(Sym, Value)>) -> Value {
        fields.sort_by(|a, b| sym_name(a.0).cmp(&sym_name(b.0)));
        fields.dedup_by(|a, b| a.0 == b.0);
        Value::Record(fields.into())
    }

    /// The elements of a tuple (including the compact `Pos` form).
    pub fn tuple_elems(&self) -> Option<Vec<Value>> {
        match self {
            Value::Pos(a, b) => Some(vec![Value::Int(*a), Value::Int(*b)]),
            Value::Tuple(t) => Some(t.to_vec()),
            _ => None,
        }
    }

    /// The text of a string. A char is a one-letter string, so it counts too.
    pub fn text(&self) -> Option<Cow<'_, str>> {
        match self {
            Value::Str(s) => Some(Cow::Borrowed(&**s)),
            Value::Char(c) => Some(Cow::Owned(c.to_string())),
            _ => None,
        }
    }

    /// The character of a one-letter string (or a char).
    pub fn one_char(&self) -> Option<char> {
        match self {
            Value::Char(c) => Some(*c),
            Value::Str(s) => {
                let mut cs = s.chars();
                let c = cs.next()?;
                cs.next().is_none().then_some(c)
            }
            _ => None,
        }
    }

    /// A one-letter string in its char form; anything else unchanged. For
    /// code that does char arithmetic or char ranges.
    pub fn char_form(&self) -> Cow<'_, Value> {
        match self {
            Value::Str(_) => match self.one_char() {
                Some(c) => Cow::Owned(Value::Char(c)),
                None => Cow::Borrowed(self),
            },
            _ => Cow::Borrowed(self),
        }
    }

    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Unit => "Unit",
            Value::Bool(_) => "Bool",
            Value::Int(_) => "Int",
            Value::Float(_) => "Float",
            Value::Char(_) => "String",
            Value::Str(_) => "String",
            Value::Pos(..) | Value::Tuple(_) => "Tuple",
            Value::List(_) => "List",
            Value::Record(_) => "Record",
            Value::Map(_) => "Map",
            Value::Set(_) => "Set",
            Value::Range(..) => "Range",
            Value::Variant(_) => "enum value",
            Value::Func(_) => "Function",
            Value::Type(_) => "enum type",
            Value::Seq(_) => "Seq",
        }
    }

    fn rank(&self) -> u8 {
        match self {
            Value::Unit => 0,
            Value::Bool(_) => 1,
            Value::Int(_) => 2,
            Value::Float(_) => 3,
            // A char is a one-letter string, so it sorts with strings.
            Value::Char(_) => 5,
            Value::Str(_) => 5,
            Value::Pos(..) | Value::Tuple(_) => 6,
            Value::List(_) => 7,
            Value::Record(_) => 8,
            Value::Map(_) => 9,
            Value::Set(_) => 10,
            Value::Range(..) => 11,
            Value::Variant(_) => 12,
            Value::Func(_) => 13,
            Value::Type(_) => 14,
            Value::Seq(_) => 15,
        }
    }
}

impl Ord for Value {
    fn cmp(&self, o: &Self) -> Ordering {
        use Value::*;
        match (self, o) {
            (Unit, Unit) => Ordering::Equal,
            (Bool(a), Bool(b)) => a.cmp(b),
            (Int(a), Int(b)) => a.cmp(b),
            (Float(a), Float(b)) => a.total_cmp(b),
            (Char(a), Char(b)) => a.cmp(b),
            (Str(a), Str(b)) => a.cmp(b),
            (Char(a), Str(b)) => (*a.encode_utf8(&mut [0; 4])).cmp(&**b),
            (Str(a), Char(b)) => (**a).cmp(&*b.encode_utf8(&mut [0; 4])),
            (Pos(a, b), Pos(c, d)) => (a, b).cmp(&(c, d)),
            (Tuple(a), Tuple(b)) => a.iter().cmp(b.iter()),
            (Pos(..) | Tuple(_), Pos(..) | Tuple(_)) => self.tuple_elems().cmp(&o.tuple_elems()),
            (List(a), List(b)) => a.iter().cmp(b.iter()),
            (Record(a), Record(b)) => {
                a.iter().map(|(k, v)| (sym_name(*k), v)).cmp(b.iter().map(|(k, v)| (sym_name(*k), v)))
            }
            (Map(a), Map(b)) => a.iter().cmp(b.iter()),
            (Set(a), Set(b)) => a.iter().cmp(b.iter()),
            (Range(a, b), Range(c, d)) => (a, b).cmp(&(c, d)),
            (Variant(a), Variant(b)) => {
                (a.def.id, a.tag).cmp(&(b.def.id, b.tag)).then_with(|| a.fields.cmp(&b.fields))
            }
            (Func(a), Func(b)) => (Rc::as_ptr(a) as usize).cmp(&(Rc::as_ptr(b) as usize)),
            (Type(a), Type(b)) => a.id.cmp(&b.id),
            (Seq(a), Seq(b)) => (Rc::as_ptr(a) as usize).cmp(&(Rc::as_ptr(b) as usize)),
            _ => self.rank().cmp(&o.rank()),
        }
    }
}

impl PartialOrd for Value {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

impl PartialEq for Value {
    fn eq(&self, o: &Self) -> bool {
        use Value::*;
        match (self, o) {
            (Int(a), Int(b)) => a == b,
            (Pos(a, b), Pos(c, d)) => a == c && b == d,
            (Char(a), Char(b)) => a == b,
            (Str(a), Str(b)) => a == b,
            (Char(a), Str(b)) | (Str(b), Char(a)) => *a.encode_utf8(&mut [0; 4]) == **b,
            _ => self.cmp(o) == Ordering::Equal,
        }
    }
}

impl Eq for Value {}

impl Hash for Value {
    fn hash<H: Hasher>(&self, h: &mut H) {
        self.rank().hash(h);
        match self {
            Value::Unit => {}
            Value::Bool(b) => b.hash(h),
            Value::Int(i) => i.hash(h),
            Value::Float(x) => x.to_bits().hash(h),
            // Hashed exactly like the one-letter string it equals.
            Value::Char(c) => (*c.encode_utf8(&mut [0; 4])).hash(h),
            Value::Str(s) => s.hash(h),
            Value::Pos(a, b) => {
                a.hash(h);
                b.hash(h);
            }
            Value::Tuple(t) => t.iter().for_each(|x| x.hash(h)),
            Value::List(l) => {
                l.len().hash(h);
                l.iter().for_each(|x| x.hash(h));
            }
            Value::Record(r) => r.iter().for_each(|(k, v)| {
                k.hash(h);
                v.hash(h);
            }),
            Value::Map(m) => {
                m.len().hash(h);
                for (k, v) in m.iter() {
                    k.hash(h);
                    v.hash(h);
                }
            }
            Value::Set(s) => {
                s.len().hash(h);
                s.iter().for_each(|x| x.hash(h));
            }
            Value::Range(a, b) => {
                a.hash(h);
                b.hash(h);
            }
            Value::Variant(v) => {
                v.def.id.hash(h);
                v.tag.hash(h);
                v.fields.iter().for_each(|x| x.hash(h));
            }
            Value::Func(f) => (Rc::as_ptr(f) as usize).hash(h),
            Value::Type(t) => t.id.hash(h),
            Value::Seq(s) => (Rc::as_ptr(s) as usize).hash(h),
        }
    }
}

/// Displays strings and chars as their raw text; everything else as [`Repr`].
impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Value::Str(s) => write!(f, "{s}"),
            Value::Char(c) => write!(f, "{c}"),
            _ => write!(f, "{}", Repr(self)),
        }
    }
}

/// Source-like form: strings quoted, as inside lists or in `dbg`.
pub struct Repr<'a>(pub &'a Value);

fn sep<T>(f: &mut fmt::Formatter, items: impl Iterator<Item = T>, mut each: impl FnMut(&mut fmt::Formatter, T) -> fmt::Result) -> fmt::Result {
    for (i, x) in items.enumerate() {
        if i > 0 {
            write!(f, ", ")?;
        }
        each(f, x)?;
    }
    Ok(())
}

impl fmt::Display for Repr<'_> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self.0 {
            Value::Unit => write!(f, "()"),
            Value::Bool(b) => write!(f, "{b}"),
            Value::Int(i) => write!(f, "{i}"),
            Value::Float(x) => write!(f, "{x:?}"),
            Value::Char(c) => write!(f, "{:?}", &*c.encode_utf8(&mut [0; 4])),
            Value::Str(s) => write!(f, "{:?}", &**s),
            Value::Pos(a, b) => write!(f, "({a}, {b})"),
            Value::Tuple(t) => {
                write!(f, "(")?;
                sep(f, t.iter(), |f, x| write!(f, "{}", Repr(x)))?;
                write!(f, ")")
            }
            Value::List(l) => {
                write!(f, "[")?;
                sep(f, l.iter(), |f, x| write!(f, "{}", Repr(x)))?;
                write!(f, "]")
            }
            Value::Record(r) => {
                write!(f, "{{ ")?;
                sep(f, r.iter(), |f, (k, v)| write!(f, "{}: {}", sym_name(*k), Repr(v)))?;
                write!(f, " }}")
            }
            Value::Map(m) => {
                write!(f, "#{{")?;
                sep(f, m.iter(), |f, (k, v)| write!(f, "{}: {}", Repr(k), Repr(v)))?;
                write!(f, "}}")
            }
            Value::Set(s) => {
                write!(f, "set [")?;
                sep(f, s.iter(), |f, x| write!(f, "{}", Repr(x)))?;
                write!(f, "]")
            }
            Value::Range(a, b) => write!(f, "{a}..{b}"),
            Value::Variant(v) => {
                let vd = &v.def.variants[v.tag];
                write!(f, "{}", sym_name(vd.name))?;
                if vd.named {
                    write!(f, " {{ ")?;
                    sep(f, vd.fields.iter().zip(&v.fields), |f, (k, x)| write!(f, "{}: {}", sym_name(*k), Repr(x)))?;
                    write!(f, " }}")
                } else {
                    for x in &v.fields {
                        let wrap = matches!(x, Value::Variant(inner) if !inner.fields.is_empty())
                            || matches!(x, Value::Int(n) if *n < 0);
                        if wrap {
                            write!(f, " ({})", Repr(x))?;
                        } else {
                            write!(f, " {}", Repr(x))?;
                        }
                    }
                    Ok(())
                }
            }
            Value::Func(func) => match func.name() {
                Some(n) => write!(f, "<function {n}>"),
                None => write!(f, "<function>"),
            },
            Value::Type(t) => write!(f, "<enum {}>", sym_name(t.name)),
            Value::Seq(_) => write!(f, "<lazy sequence>"),
        }
    }
}
