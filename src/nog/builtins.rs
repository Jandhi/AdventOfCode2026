//! The standard library (SPEC §10). Every function takes its data argument
//! last, so it works with `|` and with method syntax.

use std::cmp::{Ordering, Reverse};
use std::collections::{BinaryHeap, HashMap, HashSet, VecDeque};
use std::rc::Rc;

use im::{OrdMap, OrdSet};
use itertools::Itertools;

use super::ast::BinOp;
use super::interp::{truthy, Interp};
use super::value::{BFn, Builtin, Func, Repr, Seq, Value};
use super::{Error, R};

const fn b(name: &'static str, arity: usize, f: BFn) -> Builtin {
    Builtin { name, arity, f }
}

pub static BUILTINS: &[Builtin] = &[
    // parsing and strings
    b("read", 1, read),
    b("lines", 1, lines),
    b("paragraphs", 1, paragraphs),
    b("split", 2, split),
    b("words", 1, words),
    b("chars", 1, chars),
    b("int", 1, int),
    b("float", 1, float),
    b("ints", 1, ints),
    b("digit", 1, digit),
    b("digits", 1, digits),
    b("grid", 1, grid),
    b("trim", 1, trim),
    b("pad_left", 3, pad_left),
    b("pad_right", 3, pad_right),
    b("upper", 1, upper),
    b("lower", 1, lower),
    b("starts_with", 2, starts_with),
    b("ends_with", 2, ends_with),
    b("strip_prefix", 2, strip_prefix),
    b("strip_suffix", 2, strip_suffix),
    b("replace", 3, replace),
    b("join", 2, join),
    b("str", 1, str_),
    b("ord", 1, ord),
    b("chr", 1, chr),
    // lists and sequences
    b("map", 2, map),
    b("filter", 2, filter),
    b("reject", 2, reject),
    b("filter_map", 2, filter_map),
    b("fold", 3, fold),
    b("scan", 3, scan),
    b("flat_map", 2, flat_map),
    b("flatten", 1, flatten),
    b("len", 1, len),
    b("first", 1, first),
    b("last", 1, last),
    b("take", 2, take),
    b("drop", 2, drop),
    b("take_while", 2, take_while),
    b("drop_while", 2, drop_while),
    b("reverse", 1, reverse),
    b("sort", 1, sort),
    b("sort_desc", 1, sort_desc),
    b("sort_by", 2, sort_by),
    b("sort_by_desc", 2, sort_by_desc),
    b("min", 1, min),
    b("max", 1, max),
    b("min_by", 2, min_by),
    b("max_by", 2, max_by),
    b("sum", 1, sum),
    b("product", 1, product),
    b("median", 1, median),
    b("count", 2, count),
    b("any", 2, any),
    b("all", 2, all),
    b("find", 2, find),
    b("index_of", 2, index_of),
    b("zip", 2, zip),
    b("zip_with", 3, zip_with),
    b("enumerate", 1, enumerate),
    b("windows", 2, windows),
    b("chunks", 2, chunks),
    b("pairs", 1, pairs),
    b("combinations", 2, combinations),
    b("permutations", 1, permutations),
    b("transpose", 1, transpose),
    b("unique", 1, unique),
    b("all_unique", 1, all_unique),
    b("first_dup", 1, first_dup),
    b("counts", 1, counts),
    b("group_by", 2, group_by),
    b("top", 3, top),
    b("remove_at", 2, remove_at),
    b("replicate", 2, replicate),
    b("to_list", 1, to_list),
    b("nth", 2, nth),
    b("index", 1, index),
    // maps and sets
    b("keys", 1, keys),
    b("values", 1, values),
    b("get", 2, get),
    b("has", 2, has),
    b("insert", 3, insert),
    b("remove", 2, remove),
    b("update", 3, update),
    b("map_values", 2, map_values),
    b("to_map", 1, to_map),
    b("merge_with", 3, merge_with),
    b("set", 1, set),
    b("add", 2, add),
    b("union", 2, union),
    b("intersect", 2, intersect),
    b("diff", 2, diff),
    // sequences
    b("iterate", 2, iterate),
    b("repeat", 1, repeat),
    b("cycle", 1, cycle),
    b("fixpoint", 2, fixpoint),
    // math
    b("abs", 1, abs),
    b("sign", 1, sign),
    b("pow", 2, pow),
    b("gcd", 2, gcd),
    b("lcm", 2, lcm),
    b("band", 2, band),
    b("bor", 2, bor),
    b("bxor", 2, bxor),
    b("shl", 2, shl),
    b("shr", 2, shr),
    b("manhattan", 1, manhattan),
    // grids and graphs
    b("positions", 2, positions),
    b("neighbors4", 1, neighbors4),
    b("neighbors8", 1, neighbors8),
    b("components", 2, components),
    b("bfs", 2, bfs),
    b("dijkstra", 2, dijkstra),
    // functions
    b("memo", 1, memo),
    b("id", 1, id),
    b("const", 2, const_),
    b("flip", 3, flip),
    // options
    b("unwrap", 1, unwrap),
    b("unwrap_or", 2, unwrap_or),
    // errors and debugging
    b("panic", 1, panic),
    b("assert", 2, assert),
    b("dbg", 1, dbg),
];

// ---------- argument helpers ----------

fn args<const N: usize>(a: Vec<Value>) -> [Value; N] {
    a.try_into().unwrap_or_else(|_| unreachable!("builtins are always called with their arity"))
}

fn type_err(what: &str, v: &Value) -> Error {
    Error::new(format!("expected {what}, got {}", Repr(v)))
}

fn as_str(v: &Value) -> R<Rc<str>> {
    match v {
        Value::Str(s) => Ok(s.clone()),
        Value::Char(c) => Ok(c.to_string().into()),
        _ => Err(type_err("a string", v)),
    }
}

fn as_int(v: &Value) -> R<i64> {
    match v {
        Value::Int(n) => Ok(*n),
        _ => Err(type_err("an integer", v)),
    }
}

fn as_count(v: &Value) -> R<usize> {
    let n = as_int(v)?;
    usize::try_from(n).map_err(|_| Error::new(format!("expected a count of 0 or more, got {n}")))
}

fn list(v: Vec<Value>) -> R<Value> {
    Ok(Value::list(v))
}

fn is_seq(v: &Value) -> bool {
    matches!(v, Value::Seq(_))
}

fn seq(s: Seq) -> R<Value> {
    Ok(Value::Seq(Rc::new(s)))
}

fn pair_of(v: &Value) -> R<(Value, Value)> {
    match v {
        Value::Pos(a, b) => Ok((Value::Int(*a), Value::Int(*b))),
        Value::Tuple(t) if t.len() == 2 => Ok((t[0].clone(), t[1].clone())),
        _ => Err(type_err("a pair `(a, b)`", v)),
    }
}

fn pred(it: &Interp, f: &Value, x: Value) -> R<bool> {
    truthy(&it.call1(f, x)?)
}

fn chars_to_str(v: &[Value]) -> R<Value> {
    let mut s = String::with_capacity(v.len());
    for c in v {
        match c {
            Value::Char(c) => s.push(*c),
            Value::Str(x) => s.push_str(x),
            other => return Err(type_err("a string", other)),
        }
    }
    Ok(Value::str(s))
}

// ---------- parsing and strings ----------

fn read(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [p] = args(a);
    let p = as_str(&p)?;
    let path = it.base_dir.join(&*p);
    let text = std::fs::read_to_string(&path)
        .map_err(|e| Error::new(format!("could not read {}: {e}", path.display())))?;
    it.reads.borrow_mut().push(p.to_string());
    Ok(Value::str(text.as_str()))
}

fn lines(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [s] = args(a);
    let s = as_str(&s)?;
    let mut v: Vec<Value> = s.split('\n').map(|l| Value::str(l.strip_suffix('\r').unwrap_or(l))).collect();
    if matches!(v.last(), Some(Value::Str(x)) if x.is_empty()) {
        v.pop();
    }
    list(v)
}

fn paragraphs(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [s] = args(a);
    let s = as_str(&s)?.replace("\r\n", "\n");
    let t = s.trim_matches('\n');
    if t.is_empty() {
        return list(vec![]);
    }
    list(t.split("\n\n").map(|p| p.trim_matches('\n')).filter(|p| !p.is_empty()).map(Value::str).collect())
}

fn split(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [sep, s] = args(a);
    let (sep, s) = (as_str(&sep)?, as_str(&s)?);
    if sep.is_empty() {
        return list(s.chars().map(|c| Value::str(c.to_string())).collect());
    }
    list(s.split(&*sep).map(Value::str).collect())
}

fn words(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [s] = args(a);
    list(as_str(&s)?.split_whitespace().map(Value::str).collect())
}

fn chars(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [s] = args(a);
    list(as_str(&s)?.chars().map(Value::Char).collect())
}

fn int(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [v] = args(a);
    match &v {
        Value::Int(_) => Ok(v),
        Value::Float(x) => Ok(Value::Int(*x as i64)),
        Value::Char(c) => c.to_digit(10).map(|d| Value::Int(d as i64)).ok_or_else(|| type_err("a digit", &v)),
        Value::Bool(b) => Ok(Value::Int(*b as i64)),
        Value::Str(s) => s.trim().parse().map(Value::Int).map_err(|_| Error::new(format!("{} is not an integer", Repr(&v)))),
        _ => Err(type_err("a string", &v)),
    }
}

fn float(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [v] = args(a);
    match &v {
        Value::Int(n) => Ok(Value::Float(*n as f64)),
        Value::Float(_) => Ok(v),
        Value::Char(c) => c.to_digit(10).map(|d| Value::Float(d as f64)).ok_or_else(|| type_err("a number", &v)),
        Value::Str(s) => s.trim().parse().map(Value::Float).map_err(|_| Error::new(format!("{} is not a number", Repr(&v)))),
        _ => Err(type_err("a string", &v)),
    }
}

pub fn scan_ints(s: &str) -> R<Vec<i64>> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let neg = b[i] == b'-' && b.get(i + 1).is_some_and(|c| c.is_ascii_digit());
        if b[i].is_ascii_digit() || neg {
            let start = i;
            i += 1;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            let n = s[start..i].parse().map_err(|_| Error::new(format!("`{}` is too large for a 64-bit integer", &s[start..i])))?;
            out.push(n);
        } else {
            i += 1;
        }
    }
    Ok(out)
}

fn ints(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [s] = args(a);
    list(scan_ints(&as_str(&s)?)?.into_iter().map(Value::Int).collect())
}

fn digit(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [c] = args(a);
    let ch = c.one_char().ok_or_else(|| type_err("a single digit", &c))?;
    ch.to_digit(10).map(|d| Value::Int(d as i64)).ok_or_else(|| type_err("a single digit", &c))
}

fn digits(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [s] = args(a);
    let s = match &s {
        Value::Int(n) => n.unsigned_abs().to_string().into(),
        _ => as_str(&s)?,
    };
    list(s.chars().filter_map(|c| c.to_digit(10)).map(|d| Value::Int(d as i64)).collect())
}

fn grid(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [s] = args(a);
    let s = as_str(&s)?;
    let mut m = OrdMap::new();
    for (r, line) in s.lines().enumerate() {
        for (c, ch) in line.chars().enumerate() {
            m.insert(Value::Pos(r as i64, c as i64), Value::Char(ch));
        }
    }
    Ok(Value::Map(m))
}

fn trim(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [s] = args(a);
    Ok(Value::str(as_str(&s)?.trim()))
}

/// `pad_left n c s` / `pad_right n c s`: `s` widened to `n` letters with the
/// one-letter string `c`. A string already `n` letters or longer is unchanged.
fn pad(a: Vec<Value>, left: bool) -> R<Value> {
    let [n, c, s] = args(a);
    let n = as_count(&n)?;
    let c = c.one_char().ok_or_else(|| type_err("a one-letter string to pad with", &c))?;
    let s = as_str(&s)?;
    let fill: String = std::iter::repeat_n(c, n.saturating_sub(s.chars().count())).collect();
    Ok(Value::str(if left { format!("{fill}{s}") } else { format!("{s}{fill}") }))
}

fn pad_left(_: &Interp, a: Vec<Value>) -> R<Value> {
    pad(a, true)
}

fn pad_right(_: &Interp, a: Vec<Value>) -> R<Value> {
    pad(a, false)
}

fn upper(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [s] = args(a);
    match s {
        Value::Char(c) => Ok(Value::Char(c.to_ascii_uppercase())),
        _ => Ok(Value::str(as_str(&s)?.to_uppercase())),
    }
}

fn lower(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [s] = args(a);
    match s {
        Value::Char(c) => Ok(Value::Char(c.to_ascii_lowercase())),
        _ => Ok(Value::str(as_str(&s)?.to_lowercase())),
    }
}

fn starts_with(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [p, s] = args(a);
    Ok(Value::Bool(as_str(&s)?.starts_with(&*as_str(&p)?)))
}

fn ends_with(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [p, s] = args(a);
    Ok(Value::Bool(as_str(&s)?.ends_with(&*as_str(&p)?)))
}

fn strip_prefix(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [p, s] = args(a);
    Ok(it.opt(as_str(&s)?.strip_prefix(&*as_str(&p)?).map(Value::str)))
}

fn strip_suffix(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [p, s] = args(a);
    Ok(it.opt(as_str(&s)?.strip_suffix(&*as_str(&p)?).map(Value::str)))
}

fn replace(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [from, to, s] = args(a);
    Ok(Value::str(as_str(&s)?.replace(&*as_str(&from)?, &as_str(&to)?)))
}

fn join(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [sep, xs] = args(a);
    let sep = as_str(&sep)?;
    let parts = it.iter(&xs)?.map(|x| x.map(|x| x.to_string())).collect::<R<Vec<_>>>()?;
    Ok(Value::str(parts.join(&sep)))
}

fn str_(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [v] = args(a);
    Ok(Value::str(v.to_string()))
}

fn ord(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [c] = args(a);
    match c.one_char() {
        Some(ch) => Ok(Value::Int(ch as i64)),
        None => Err(type_err("a one-letter string", &c)),
    }
}

fn chr(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [n] = args(a);
    let n = as_int(&n)?;
    u32::try_from(n).ok().and_then(char::from_u32).map(Value::Char).ok_or_else(|| Error::new(format!("{n} is not a valid char code")))
}

// ---------- lists and sequences ----------

fn map(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [f, xs] = args(a);
    if is_seq(&xs) {
        return seq(Seq::Map(f, xs));
    }
    let mut out = Vec::new();
    for x in it.iter(&xs)? {
        out.push(it.call1(&f, x?)?);
    }
    list(out)
}

fn filter_impl(it: &Interp, f: Value, xs: Value, keep: bool) -> R<Value> {
    match &xs {
        Value::Seq(_) => seq(Seq::Filter(f, xs, keep)),
        Value::Map(m) => {
            let mut out = OrdMap::new();
            for (k, v) in m.iter() {
                if pred(it, &f, Value::pair(k.clone(), v.clone()))? == keep {
                    out.insert(k.clone(), v.clone());
                }
            }
            Ok(Value::Map(out))
        }
        Value::Set(s) => {
            let mut out = OrdSet::new();
            for x in s.iter() {
                if pred(it, &f, x.clone())? == keep {
                    out.insert(x.clone());
                }
            }
            Ok(Value::Set(out))
        }
        Value::Str(_) | Value::Char(_) => {
            let mut out = String::new();
            for c in xs.text().unwrap().chars() {
                if pred(it, &f, Value::Char(c))? == keep {
                    out.push(c);
                }
            }
            Ok(Value::str(out))
        }
        _ => {
            let mut out = Vec::new();
            for x in it.iter(&xs)? {
                let x = x?;
                if pred(it, &f, x.clone())? == keep {
                    out.push(x);
                }
            }
            list(out)
        }
    }
}

fn filter(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [f, xs] = args(a);
    filter_impl(it, f, xs, true)
}

fn reject(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [f, xs] = args(a);
    filter_impl(it, f, xs, false)
}

fn filter_map(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [f, xs] = args(a);
    if is_seq(&xs) {
        return seq(Seq::FilterMap(f, xs));
    }
    let mut out = Vec::new();
    for x in it.iter(&xs)? {
        let y = it.call1(&f, x?)?;
        match it.as_option(&y) {
            Some(Some(z)) => out.push(z),
            Some(None) => {}
            None => return Err(Error::new(format!("filter_map's function must return Some or None, got {}", Repr(&y)))),
        }
    }
    list(out)
}

fn fold(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [init, f, xs] = args(a);
    let mut acc = init;
    for x in it.iter(&xs)? {
        acc = it.call2(&f, acc, x?)?;
    }
    Ok(acc)
}

fn scan(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [init, f, xs] = args(a);
    if is_seq(&xs) {
        return seq(Seq::Scan(init, f, xs));
    }
    let mut acc = init;
    let mut out = Vec::new();
    for x in it.iter(&xs)? {
        acc = it.call2(&f, acc, x?)?;
        out.push(acc.clone());
    }
    list(out)
}

fn flat_map(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [f, xs] = args(a);
    if is_seq(&xs) {
        return seq(Seq::FlatMap(f, xs));
    }
    let mut out = Vec::new();
    for x in it.iter(&xs)? {
        let ys = it.call1(&f, x?)?;
        for y in it.iter(&ys)? {
            out.push(y?);
        }
    }
    list(out)
}

fn flatten(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [xs] = args(a);
    let mut out = Vec::new();
    for x in it.iter(&xs)? {
        for y in it.iter(&x?)? {
            out.push(y?);
        }
    }
    list(out)
}

fn len(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [xs] = args(a);
    let n = match &xs {
        Value::List(l) => l.len(),
        Value::Str(s) => s.chars().count(),
        Value::Char(_) => 1,
        Value::Map(m) => m.len(),
        Value::Set(s) => s.len(),
        Value::Range(lo, hi) => (hi - lo).max(0) as usize,
        Value::Pos(..) => 2,
        Value::Tuple(t) => t.len(),
        _ => {
            let mut n = 0;
            for x in it.iter(&xs)? {
                x?;
                n += 1;
            }
            n
        }
    };
    Ok(Value::Int(n as i64))
}

fn first(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [xs] = args(a);
    it.iter(&xs)?.next().unwrap_or_else(|| Err(Error::miss("`first` of an empty collection")))
}

fn last(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [xs] = args(a);
    let empty = || Error::miss("`last` of an empty collection");
    match &xs {
        Value::List(l) => l.last().cloned().ok_or_else(empty),
        _ => {
            let mut last = None;
            for x in it.iter(&xs)? {
                last = Some(x?);
            }
            last.ok_or_else(empty)
        }
    }
}

fn take(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [n, xs] = args(a);
    let n = as_count(&n)?;
    if let Some(s) = xs.text() {
        return Ok(Value::str(s.chars().take(n).collect::<String>()));
    }
    list(it.iter(&xs)?.take(n).collect::<R<_>>()?)
}

fn drop(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [n, xs] = args(a);
    let n = as_count(&n)?;
    match &xs {
        Value::Str(_) | Value::Char(_) => Ok(Value::str(xs.text().unwrap().chars().skip(n).collect::<String>())),
        Value::Seq(_) => seq(Seq::Drop(n, xs)),
        _ => list(it.iter(&xs)?.skip(n).collect::<R<_>>()?),
    }
}

fn take_while(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [f, xs] = args(a);
    let mut out = Vec::new();
    for x in it.iter(&xs)? {
        let x = x?;
        if !pred(it, &f, x.clone())? {
            break;
        }
        out.push(x);
    }
    match xs {
        Value::Str(_) | Value::Char(_) => chars_to_str(&out),
        _ => list(out),
    }
}

fn drop_while(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [f, xs] = args(a);
    if is_seq(&xs) {
        return seq(Seq::DropWhile(f, xs));
    }
    let mut out = Vec::new();
    let mut dropping = true;
    for x in it.iter(&xs)? {
        let x = x?;
        if dropping && pred(it, &f, x.clone())? {
            continue;
        }
        dropping = false;
        out.push(x);
    }
    match xs {
        Value::Str(_) | Value::Char(_) => chars_to_str(&out),
        _ => list(out),
    }
}

fn reverse(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [xs] = args(a);
    if let Some(s) = xs.text() {
        return Ok(Value::str(s.chars().rev().collect::<String>()));
    }
    let mut v = it.collect(&xs)?;
    v.reverse();
    list(v)
}

fn sort(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [xs] = args(a);
    if let Some(s) = xs.text() {
        let mut cs: Vec<char> = s.chars().collect();
        cs.sort_unstable();
        return Ok(Value::str(cs.into_iter().collect::<String>()));
    }
    let mut v = it.collect(&xs)?;
    v.sort();
    list(v)
}

fn sort_desc(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [xs] = args(a);
    if let Some(s) = xs.text() {
        let mut cs: Vec<char> = s.chars().collect();
        cs.sort_unstable_by(|a, b| b.cmp(a));
        return Ok(Value::str(cs.into_iter().collect::<String>()));
    }
    let mut v = it.collect(&xs)?;
    v.sort_by(|a, b| b.cmp(a));
    list(v)
}

fn keyed(it: &Interp, key: &Value, xs: &Value) -> R<Vec<(Value, Value)>> {
    it.iter(xs)?
        .map(|x| {
            let x = x?;
            Ok((it.call1(key, x.clone())?, x))
        })
        .collect()
}

fn sort_by(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [key, xs] = args(a);
    let mut v = keyed(it, &key, &xs)?;
    v.sort_by(|a, b| a.0.cmp(&b.0));
    let v: Vec<Value> = v.into_iter().map(|(_, x)| x).collect();
    if xs.text().is_some() { chars_to_str(&v) } else { list(v) }
}

fn sort_by_desc(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [key, xs] = args(a);
    let mut v = keyed(it, &key, &xs)?;
    v.sort_by(|a, b| b.0.cmp(&a.0));
    let v: Vec<Value> = v.into_iter().map(|(_, x)| x).collect();
    if xs.text().is_some() { chars_to_str(&v) } else { list(v) }
}

/// Like `Ord`, but compares ints with floats by value.
fn cmp_num(a: &Value, b: &Value) -> Ordering {
    match (a, b) {
        (Value::Int(x), Value::Float(y)) => (*x as f64).total_cmp(y),
        (Value::Float(x), Value::Int(y)) => x.total_cmp(&(*y as f64)),
        _ => a.cmp(b),
    }
}

fn extreme(it: &Interp, xs: &Value, want: Ordering, name: &str) -> R<Value> {
    let mut best: Option<Value> = None;
    for x in it.iter(xs)? {
        let x = x?;
        if best.as_ref().is_none_or(|b| cmp_num(&x, b) == want) {
            best = Some(x);
        }
    }
    best.ok_or_else(|| Error::miss(format!("`{name}` of an empty collection")))
}

fn min(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [xs] = args(a);
    extreme(it, &xs, Ordering::Less, "min")
}

fn max(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [xs] = args(a);
    extreme(it, &xs, Ordering::Greater, "max")
}

fn extreme_by(it: &Interp, key: &Value, xs: &Value, want: Ordering, name: &str) -> R<Value> {
    let mut best: Option<(Value, Value)> = None;
    for (k, x) in keyed(it, key, xs)? {
        if best.as_ref().is_none_or(|(bk, _)| k.cmp(bk) == want) {
            best = Some((k, x));
        }
    }
    best.map(|(_, x)| x).ok_or_else(|| Error::miss(format!("`{name}` of an empty collection")))
}

fn min_by(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [key, xs] = args(a);
    extreme_by(it, &key, &xs, Ordering::Less, "min_by")
}

fn max_by(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [key, xs] = args(a);
    extreme_by(it, &key, &xs, Ordering::Greater, "max_by")
}

fn total(it: &Interp, xs: &Value, op: BinOp, empty: i64) -> R<Value> {
    let mut acc: Option<Value> = None;
    for x in it.iter(xs)? {
        let x = x?;
        acc = Some(match acc {
            None => x,
            Some(a) => it.binop(op, a, x)?,
        });
    }
    Ok(acc.unwrap_or(Value::Int(empty)))
}

fn sum(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [xs] = args(a);
    if let Value::Range(lo, hi) = xs {
        if hi <= lo {
            return Ok(Value::Int(0));
        }
        let n = (hi - lo) as i128;
        let s = n * (lo as i128 + hi as i128 - 1) / 2;
        return i64::try_from(s).map(Value::Int).map_err(|_| Error::new("integer overflow (Nog ints are 64-bit)"));
    }
    total(it, &xs, BinOp::Add, 0)
}

fn product(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [xs] = args(a);
    total(it, &xs, BinOp::Mul, 1)
}

fn median(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [xs] = args(a);
    let mut v = it.collect(&xs)?;
    if v.is_empty() {
        return Err(Error::miss("`median` of an empty collection"));
    }
    v.sort();
    let n = v.len();
    if n % 2 == 1 {
        return Ok(v[n / 2].clone());
    }
    let s = it.binop(BinOp::Add, v[n / 2 - 1].clone(), v[n / 2].clone())?;
    it.binop(BinOp::Div, s, Value::Int(2))
}

fn count(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [f, xs] = args(a);
    let mut n = 0;
    for x in it.iter(&xs)? {
        if pred(it, &f, x?)? {
            n += 1;
        }
    }
    Ok(Value::Int(n))
}

fn any(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [f, xs] = args(a);
    for x in it.iter(&xs)? {
        if pred(it, &f, x?)? {
            return Ok(Value::Bool(true));
        }
    }
    Ok(Value::Bool(false))
}

fn all(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [f, xs] = args(a);
    for x in it.iter(&xs)? {
        if !pred(it, &f, x?)? {
            return Ok(Value::Bool(false));
        }
    }
    Ok(Value::Bool(true))
}

fn find(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [f, xs] = args(a);
    for x in it.iter(&xs)? {
        let x = x?;
        if pred(it, &f, x.clone())? {
            return Ok(it.some(x));
        }
    }
    Ok(it.none())
}

fn index_of(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [needle, xs] = args(a);
    for (i, x) in it.iter(&xs)?.enumerate() {
        if x? == needle {
            return Ok(it.some(Value::Int(i as i64)));
        }
    }
    Ok(it.none())
}

fn zip(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [xs, ys] = args(a);
    if is_seq(&xs) && is_seq(&ys) {
        return seq(Seq::Zip(xs, ys));
    }
    let mut out = Vec::new();
    for (x, y) in it.iter(&xs)?.zip(it.iter(&ys)?) {
        out.push(Value::pair(x?, y?));
    }
    list(out)
}

fn zip_with(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [f, xs, ys] = args(a);
    let mut out = Vec::new();
    for (x, y) in it.iter(&xs)?.zip(it.iter(&ys)?) {
        out.push(it.call2(&f, x?, y?)?);
    }
    list(out)
}

fn enumerate(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [xs] = args(a);
    if is_seq(&xs) {
        return seq(Seq::Enumerate(xs));
    }
    list(it.iter(&xs)?.enumerate().map(|(i, x)| Ok(Value::pair(Value::Int(i as i64), x?))).collect::<R<_>>()?)
}

fn windows(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [n, xs] = args(a);
    let n = as_count(&n)?.max(1);
    if let Some(t) = xs.text() {
        // Pieces of a string are strings.
        let cs: Vec<char> = t.chars().collect();
        return list(cs.windows(n).map(|w| Value::str(w.iter().collect::<String>())).collect());
    }
    let v = it.collect(&xs)?;
    list(v.windows(n).map(|w| Value::list(w.to_vec())).collect())
}

fn chunks(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [n, xs] = args(a);
    let n = as_count(&n)?.max(1);
    if let Some(t) = xs.text() {
        // Pieces of a string are strings.
        let cs: Vec<char> = t.chars().collect();
        return list(cs.chunks(n).map(|w| Value::str(w.iter().collect::<String>())).collect());
    }
    let v = it.collect(&xs)?;
    list(v.chunks(n).map(|w| Value::list(w.to_vec())).collect())
}

fn pairs(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [xs] = args(a);
    let v = it.collect(&xs)?;
    let mut out = Vec::new();
    for i in 0..v.len() {
        for j in i + 1..v.len() {
            out.push(Value::pair(v[i].clone(), v[j].clone()));
        }
    }
    list(out)
}

fn combinations(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [k, xs] = args(a);
    let k = as_count(&k)?;
    let v = it.collect(&xs)?;
    list(v.into_iter().combinations(k).map(Value::list).collect())
}

fn permutations(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [xs] = args(a);
    let v = it.collect(&xs)?;
    let n = v.len();
    list(v.into_iter().permutations(n).map(Value::list).collect())
}

fn transpose(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [xss] = args(a);
    let rows = it.iter(&xss)?.map(|r| it.collect(&r?)).collect::<R<Vec<_>>>()?;
    let width = rows.iter().map(Vec::len).min().unwrap_or(0);
    list((0..width).map(|c| Value::list(rows.iter().map(|r| r[c].clone()).collect())).collect())
}

fn unique(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [xs] = args(a);
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for x in it.iter(&xs)? {
        let x = x?;
        if seen.insert(x.clone()) {
            out.push(x);
        }
    }
    list(out)
}

fn all_unique(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [xs] = args(a);
    let mut seen = HashSet::new();
    for x in it.iter(&xs)? {
        if !seen.insert(x?) {
            return Ok(Value::Bool(false));
        }
    }
    Ok(Value::Bool(true))
}

fn first_dup(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [xs] = args(a);
    let mut seen = HashSet::new();
    for x in it.iter(&xs)? {
        let x = x?;
        if !seen.insert(x.clone()) {
            return Ok(x);
        }
    }
    Err(Error::miss("`first_dup`: no value appears twice"))
}

fn counts(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [xs] = args(a);
    let mut m: HashMap<Value, i64> = HashMap::new();
    for x in it.iter(&xs)? {
        *m.entry(x?).or_insert(0) += 1;
    }
    Ok(Value::Map(m.into_iter().map(|(k, v)| (k, Value::Int(v))).collect()))
}

fn group_by(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [key, xs] = args(a);
    let mut m: HashMap<Value, Vec<Value>> = HashMap::new();
    for (k, x) in keyed(it, &key, &xs)? {
        m.entry(k).or_default().push(x);
    }
    Ok(Value::Map(m.into_iter().map(|(k, v)| (k, Value::list(v))).collect()))
}

fn top(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [k, key, xs] = args(a);
    let k = as_count(&k)?;
    let mut v = keyed(it, &key, &xs)?;
    v.sort_by(|a, b| b.0.cmp(&a.0));
    list(v.into_iter().take(k).map(|(_, x)| x).collect())
}

fn remove_at(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [i, xs] = args(a);
    let i = as_int(&i)?;
    let mut v = it.collect(&xs)?;
    let idx = usize::try_from(i).ok().filter(|&i| i < v.len()).ok_or_else(|| Error::miss(format!("index {i} is out of range")))?;
    v.remove(idx);
    match xs {
        Value::Str(_) | Value::Char(_) => chars_to_str(&v),
        _ => list(v),
    }
}

fn replicate(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [n, x] = args(a);
    list(vec![x; as_count(&n)?])
}

fn to_list(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [xs] = args(a);
    list(it.collect(&xs)?)
}

fn nth(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [n, xs] = args(a);
    let i = as_int(&n)?;
    let oob = || Error::miss(format!("`nth {i}`: there aren't that many elements"));
    let i = usize::try_from(i).map_err(|_| oob())?;
    match &xs {
        Value::List(l) => l.get(i).cloned().ok_or_else(oob),
        _ => it.iter(&xs)?.nth(i).unwrap_or_else(|| Err(oob())),
    }
}

fn index(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [v] = args(a);
    match &v {
        Value::Variant(vv) => Ok(Value::Int(vv.tag as i64)),
        _ => Err(type_err("an enum value", &v)),
    }
}

// ---------- maps and sets ----------

fn as_map(v: &Value) -> R<&OrdMap<Value, Value>> {
    match v {
        Value::Map(m) => Ok(m),
        _ => Err(type_err("a map", v)),
    }
}

fn to_set(it: &Interp, v: &Value) -> R<OrdSet<Value>> {
    match v {
        Value::Set(s) => Ok(s.clone()),
        _ => it.iter(v)?.collect(),
    }
}

fn keys(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [m] = args(a);
    match &m {
        Value::Map(m) => list(m.keys().cloned().collect()),
        _ => list(it.collect(&m)?),
    }
}

fn values(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [m] = args(a);
    list(as_map(&m)?.values().cloned().collect())
}

fn get(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [k, m] = args(a);
    match it.index(&m, &k) {
        Ok(v) => Ok(it.some(v)),
        Err(e) if e.miss => Ok(it.none()),
        Err(e) => Err(e),
    }
}

fn has(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [k, m] = args(a);
    Ok(Value::Bool(it.contains(&m, &k)?))
}

fn insert(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [k, v, m] = args(a);
    match m {
        Value::Map(mut m) => {
            m.insert(k, v);
            Ok(Value::Map(m))
        }
        _ => Err(type_err("a map", &m)),
    }
}

fn remove(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [k, m] = args(a);
    match m {
        Value::Map(mut m) => {
            m.remove(&k);
            Ok(Value::Map(m))
        }
        Value::Set(mut s) => {
            s.remove(&k);
            Ok(Value::Set(s))
        }
        _ => Err(type_err("a map or set", &m)),
    }
}

fn update(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [k, f, m] = args(a);
    let Value::Map(mut m) = m else { return Err(type_err("a map", &m)) };
    let old = m.get(&k).cloned().ok_or_else(|| Error::miss(format!("key {} is not in the map", Repr(&k))))?;
    let new = it.call1(&f, old)?;
    m.insert(k, new);
    Ok(Value::Map(m))
}

fn map_values(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [f, m] = args(a);
    let m = as_map(&m)?;
    let mut out = OrdMap::new();
    for (k, v) in m.iter() {
        out.insert(k.clone(), it.call1(&f, v.clone())?);
    }
    Ok(Value::Map(out))
}

fn to_map(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [xs] = args(a);
    let mut m = OrdMap::new();
    for x in it.iter(&xs)? {
        let (k, v) = pair_of(&x?)?;
        m.insert(k, v);
    }
    Ok(Value::Map(m))
}

fn merge_with(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [f, other, m] = args(a);
    let mut out = as_map(&m)?.clone();
    for (k, v) in as_map(&other)?.iter() {
        let nv = match out.get(k) {
            Some(old) => it.call2(&f, old.clone(), v.clone())?,
            None => v.clone(),
        };
        out.insert(k.clone(), nv);
    }
    Ok(Value::Map(out))
}

fn set(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [xs] = args(a);
    Ok(Value::Set(to_set(it, &xs)?))
}

fn add(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [x, s] = args(a);
    match s {
        Value::Set(mut s) => {
            s.insert(x);
            Ok(Value::Set(s))
        }
        _ => Err(type_err("a set", &s)),
    }
}

fn union(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [x, y] = args(a);
    if let (Value::Map(a), Value::Map(b)) = (&x, &y) {
        return Ok(Value::Map(b.clone().union(a.clone())));
    }
    Ok(Value::Set(to_set(it, &y)?.union(to_set(it, &x)?)))
}

fn intersect(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [x, y] = args(a);
    Ok(Value::Set(to_set(it, &y)?.intersection(to_set(it, &x)?)))
}

fn diff(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [other, s] = args(a);
    Ok(Value::Set(to_set(it, &s)?.relative_complement(to_set(it, &other)?)))
}

// ---------- sequences ----------

fn iterate(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [f, x] = args(a);
    seq(Seq::Iterate(f, x))
}

fn repeat(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [x] = args(a);
    seq(Seq::Repeat(x))
}

fn cycle(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [xs] = args(a);
    seq(Seq::Cycle(Rc::new(it.collect(&xs)?)))
}

fn fixpoint(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [f, x] = args(a);
    let mut cur = x;
    loop {
        let next = it.call1(&f, cur.clone())?;
        if next == cur {
            return Ok(cur);
        }
        cur = next;
    }
}

// ---------- math ----------

fn abs(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [x] = args(a);
    match x {
        Value::Int(n) => n.checked_abs().map(Value::Int).ok_or_else(|| Error::new("integer overflow")),
        Value::Float(f) => Ok(Value::Float(f.abs())),
        _ => Err(type_err("a number", &x)),
    }
}

fn sign(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [x] = args(a);
    match x {
        Value::Int(n) => Ok(Value::Int(n.signum())),
        Value::Float(f) => Ok(Value::Int(if f > 0.0 { 1 } else if f < 0.0 { -1 } else { 0 })),
        _ => Err(type_err("a number", &x)),
    }
}

fn pow(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [base, e] = args(a);
    match (&base, &e) {
        (Value::Int(b), Value::Int(e)) => {
            let e = u32::try_from(*e).map_err(|_| Error::new("`pow` needs a non-negative exponent for integers"))?;
            b.checked_pow(e).map(Value::Int).ok_or_else(|| Error::new("integer overflow (Nog ints are 64-bit)"))
        }
        (Value::Float(b), Value::Int(e)) => Ok(Value::Float(b.powi(*e as i32))),
        (Value::Float(b), Value::Float(e)) => Ok(Value::Float(b.powf(*e))),
        (Value::Int(b), Value::Float(e)) => Ok(Value::Float((*b as f64).powf(*e))),
        _ => Err(type_err("numbers", &base)),
    }
}

fn gcd_i(a: i64, b: i64) -> i64 {
    let (mut a, mut b) = (a.abs(), b.abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

fn gcd(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [x, y] = args(a);
    Ok(Value::Int(gcd_i(as_int(&x)?, as_int(&y)?)))
}

fn lcm(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [x, y] = args(a);
    let (x, y) = (as_int(&x)?, as_int(&y)?);
    if x == 0 || y == 0 {
        return Ok(Value::Int(0));
    }
    (x / gcd_i(x, y)).checked_mul(y).map(|v| Value::Int(v.abs())).ok_or_else(|| Error::new("integer overflow"))
}

fn band(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [x, y] = args(a);
    Ok(Value::Int(as_int(&x)? & as_int(&y)?))
}

fn bor(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [x, y] = args(a);
    Ok(Value::Int(as_int(&x)? | as_int(&y)?))
}

fn bxor(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [x, y] = args(a);
    Ok(Value::Int(as_int(&x)? ^ as_int(&y)?))
}

/// `x | shl n` is `x << n`.
fn shl(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [n, x] = args(a);
    let n = u32::try_from(as_int(&n)?).map_err(|_| Error::new("shift amount must be 0..63"))?;
    as_int(&x)?.checked_shl(n).map(Value::Int).ok_or_else(|| Error::new("shift amount must be 0..63"))
}

fn shr(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [n, x] = args(a);
    let n = u32::try_from(as_int(&n)?).map_err(|_| Error::new("shift amount must be 0..63"))?;
    as_int(&x)?.checked_shr(n).map(Value::Int).ok_or_else(|| Error::new("shift amount must be 0..63"))
}

fn manhattan(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [p] = args(a);
    let mut total: i64 = 0;
    for x in it.iter(&p)? {
        let n = as_int(&x?)?;
        total = total.checked_add(n.abs()).ok_or_else(|| Error::new("integer overflow"))?;
    }
    Ok(Value::Int(total))
}

// ---------- grids and graphs ----------

fn positions(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [c, g] = args(a);
    let g = as_map(&g)?;
    Ok(Value::Set(g.iter().filter(|(_, v)| **v == c).map(|(k, _)| k.clone()).collect()))
}

fn as_pos(v: &Value) -> R<(i64, i64)> {
    match v {
        Value::Pos(r, c) => Ok((*r, *c)),
        _ => Err(type_err("a position `(row, col)`", v)),
    }
}

fn neighbors4(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [p] = args(a);
    let (r, c) = as_pos(&p)?;
    list(vec![Value::Pos(r - 1, c), Value::Pos(r, c + 1), Value::Pos(r + 1, c), Value::Pos(r, c - 1)])
}

fn neighbors8(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [p] = args(a);
    let (r, c) = as_pos(&p)?;
    let mut out = Vec::with_capacity(8);
    for dr in -1..=1 {
        for dc in -1..=1 {
            if dr != 0 || dc != 0 {
                out.push(Value::Pos(r + dr, c + dc));
            }
        }
    }
    list(out)
}

fn components(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [next, nodes] = args(a);
    let order = it.collect(&nodes)?;
    let members: HashSet<Value> = order.iter().cloned().collect();
    let mut seen: HashSet<Value> = HashSet::new();
    let mut out = Vec::new();
    for start in order {
        if !seen.insert(start.clone()) {
            continue;
        }
        let mut comp = OrdSet::new();
        let mut queue = VecDeque::from([start]);
        while let Some(cur) = queue.pop_front() {
            for m in it.iter(&it.call1(&next, cur.clone())?)? {
                let m = m?;
                if members.contains(&m) && seen.insert(m.clone()) {
                    queue.push_back(m);
                }
            }
            comp.insert(cur);
        }
        out.push(Value::Set(comp));
    }
    list(out)
}

fn bfs(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [start, next] = args(a);
    let mut dist: HashMap<Value, i64> = HashMap::from([(start.clone(), 0)]);
    let mut queue = VecDeque::from([start]);
    while let Some(cur) = queue.pop_front() {
        let d = dist[&cur];
        for m in it.iter(&it.call1(&next, cur)?)? {
            let m = m?;
            if !dist.contains_key(&m) {
                dist.insert(m.clone(), d + 1);
                queue.push_back(m);
            }
        }
    }
    Ok(Value::Map(dist.into_iter().map(|(k, v)| (k, Value::Int(v))).collect()))
}

fn dijkstra(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [start, next] = args(a);
    let mut dist: HashMap<Value, i64> = HashMap::from([(start.clone(), 0)]);
    let mut heap = BinaryHeap::from([Reverse((0i64, start))]);
    while let Some(Reverse((d, cur))) = heap.pop() {
        if dist.get(&cur).is_some_and(|&best| d > best) {
            continue;
        }
        for e in it.iter(&it.call1(&next, cur)?)? {
            let (m, w) = pair_of(&e?)?;
            let w = as_int(&w)?;
            let nd = d.checked_add(w).ok_or_else(|| Error::new("integer overflow"))?;
            if dist.get(&m).is_none_or(|&old| nd < old) {
                dist.insert(m.clone(), nd);
                heap.push(Reverse((nd, m)));
            }
        }
    }
    Ok(Value::Map(dist.into_iter().map(|(k, v)| (k, Value::Int(v))).collect()))
}

// ---------- functions ----------

fn memo(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [f] = args(a);
    let Value::Func(func) = &f else { return Err(type_err("a function", &f)) };
    let arity = func.arity();
    Ok(Value::Func(Rc::new(Func::Memo { f, arity, cache: Default::default() })))
}

fn id(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [x] = args(a);
    Ok(x)
}

fn const_(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [x, _] = args(a);
    Ok(x)
}

fn flip(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [f, x, y] = args(a);
    it.call2(&f, y, x)
}

// ---------- options ----------

fn unwrap(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [o] = args(a);
    match it.as_option(&o) {
        Some(Some(x)) => Ok(x),
        Some(None) => Err(Error::miss("`unwrap` of None")),
        None => Err(type_err("Some or None", &o)),
    }
}

fn unwrap_or(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [d, o] = args(a);
    match it.as_option(&o) {
        Some(Some(x)) => Ok(x),
        Some(None) => Ok(d),
        None => Err(type_err("Some or None", &o)),
    }
}

// ---------- errors and debugging ----------

fn panic(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [msg] = args(a);
    Err(Error::new(format!("panic: {msg}")))
}

fn assert(_: &Interp, a: Vec<Value>) -> R<Value> {
    let [cond, msg] = args(a);
    if truthy(&cond)? { Ok(Value::Unit) } else { Err(Error::new(format!("assertion failed: {msg}"))) }
}

fn dbg(it: &Interp, a: Vec<Value>) -> R<Value> {
    let [x] = args(a);
    eprintln!("[line {}] {}", it.cur_line.get(), Repr(&x));
    Ok(x)
}
