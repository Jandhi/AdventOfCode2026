# Nog — Language Spec

A small, mostly functional, interpreted language for solving Advent of Code.
The interpreter is written in Rust and lives in this crate alongside the Rust
solutions. Source files use the `.nog` extension.

Design goals, in order:

1. **Short to write** — most solutions are one pipeline from `input` to a number.
2. **Parsing is built in** — string patterns, `lines`, `ints`, `grid`.
3. **Clear runtime errors** — show the value, the pattern, and the line.
4. **Simple to implement** — dynamically typed, tree-walking interpreter.

---

> Looking for a gentler introduction? See [GUIDE.md](GUIDE.md).

## 1. Program structure

A solution is a file of top-level bindings. The runner:

1. Settles the string `input` (see below).
2. Evaluates `part1` and `part2` if they are defined, printing each with its timing.

```
input = read "example.txt"

elves = input | paragraphs | map (lines >> map int >> sum)

part1 = elves | max
part2 = elves | sort_desc | take 3 | sum
```

Top-level bindings may appear in any order and may refer to each other
(including recursively). `input`, `part1`, and `part2` are the only special names.

**Choosing the input.** `read path` returns the text of a file; the path is
relative to the `.nog` file's folder. `input` is settled by the first of:

1. An input file named on the command line. It **replaces** the program's own
   `input` binding, which is then never evaluated.
2. The program's own `input` binding, usually `input = read "example.txt"`.
3. `input.txt`, if the program doesn't define `input`.

The runner prints which file it used (`Day 01 (example.txt)`). `read` is an
ordinary function and can be called anywhere, any number of times.

Running a solution (`src/bin/dayXX/solution.nog`):

```
cargo run --release --bin nog -- day01                 # the file's own input
cargo run --release --bin nog -- day01 input.txt       # override for one run
cargo run --release --bin nog -- lang/examples/01_two_columns.nog
```

The interpreter lives in `src/nog/`; its tests (`cargo test --test nog`) run
every program in [examples/](examples/) on the inputs in `examples/inputs/`
(passed in the way rule 1 describes).

---

## 2. Lexical syntax

| Item | Syntax |
|---|---|
| Comment | `// to end of line` |
| Identifier | `snake_case`, letters/digits/`_`, not starting with a digit |
| Type / variant name | `PascalCase` |
| Int | `42`, `-7`, `1_000_000` (64-bit signed; overflow is a runtime error) |
| Float | `3.14` |
| Bool | `true`, `false` |
| One-letter string | `'a'`, `'\n'`: the same value as `"a"`, `"\n"` (§6) |
| String | `"text"`, escapes `\n \t \\ \"`, interpolation `"x = {x}"`, literal braces `{{ }}` |
| Unit | `()` |

**Keywords:** `if then else match enum and or not in as true false`
(reserved for later: `var`).

**Whitespace sensitivity**

- `f [1, 2]` (space) is application to a list; `xs[1]` (no space) is indexing.
- `-1` (no space) is a negative literal; `a - 1` is subtraction.
- `p.x`, `?.0`, `design.starts_with` — `.` binds tightly with no space before it.

**Layout (indentation)**

Blocks, `match` arms, and `enum` variants are written with indentation instead
of braces.

- **Opening a block.** When a line ends with `match <expr>`, `match`,
  `enum Name`, `->`, or `=`, and the next line is indented further, that next
  line opens an indented block. Its indentation is the block's column.
- **Items.** Each line at the block's column starts a new item (an arm, a
  variant, or a binding/expression).
- **Continuation.** A line indented further than the block's column continues
  the current item.
- **Closing.** The block ends at the first line indented less than its column.
- **One-line form.** Braces with `,` or `;` separators still work anywhere,
  for short cases: `match x { 0 -> a, _ -> b }`, `enum Dir { N, E, S, W }`.
- Inside `( )` and `[ ]`, newlines are ignored (but an indented block opened
  inside them still follows the rules above).
- **Operator continuation.** A line continues the previous one if it starts
  with a continuation operator (`|`, `>>`, `++`, `and`, `or`), or if the
  previous line ends with any binary operator. This applies at **any
  indentation**, including column 0, since such a line can never start a new
  item. It continues the **innermost open item that starts at or to the left
  of it**: inside a match arm, indent the `|` lines past the arm; a `|` at
  column 0 continues the top-level binding. Blank lines and comment-only lines
  in between are skipped, so long pipelines can be broken up and annotated:

```
buildable = designs
| count (ways ? > 0)

part1 = input
  | lines
  | map int

  // keep only the big ones
  | filter (? > 100)

  | sum

part2 = input |
  lines |
  map int |
  sum
```

Tabs are an error in indentation; use spaces.

---

## 3. Bindings

```
x = 5
(a, b) = pair
[first, ..rest] = items
"{w:int}x{h:int}" = line
```

- Bindings are **immutable**. `=` always introduces a name.
- The left side is any pattern (§8). If it fails to match, it is a runtime error.
- **Shadowing** is allowed inside blocks (`line = trim line`), not at top level.
- Mutation is not in v1. If added, it uses separate syntax (`var x = 0`, `x := 1`).

### Blocks

An indented block after `=` or `->` holds bindings followed by a final
expression, which is the block's value.

```
area = s ->
  (w, h) = s
  w * h
```

One-line form: `{ (w, h) = s; w * h }`.

---

## 4. Functions

### Application

Juxtaposition, left-associative, curried: `f x y` is `(f x) y`.
Partial application falls out naturally: `map int` is a function.

### Lambdas — `->`

```
x -> x + 1                 // one argument
acc x -> acc + x           // two arguments (curried)
(v, c) -> c                // one argument, destructured as a tuple
[x, y] -> x * y            // one argument, destructured as a list
{ x, y } -> x + y          // one argument, destructured as a record
"{a:int}-{b:int}" -> a + b // one argument, destructured by a string pattern
(Some x) -> x              // one argument, a variant pattern
_ -> 0                     // ignore the argument
```

Each parameter is a pattern (§8), including string templates. A parenthesized
comma group is always a single tuple parameter, never multiple parameters.
If an argument doesn't match its parameter pattern, it is a runtime error.

### Where a lambda's parameters start

- A lambda that **starts an expression** — the right side of `=`, a block line,
  a match arm body, or directly after `(`, `[`, or `,` — takes every pattern
  before `->` as a parameter: `step = acc x -> ...`, `fold 0 (acc x -> acc + x)`.
- A lambda that is an **argument** to a function takes exactly **one**
  parameter: the single pattern immediately before `->`.
  `| map x -> x * 2` is `map (x -> x * 2)`; `memo d -> ...` is `memo (d -> ...)`.
- So patterns made of several words need parentheses as an argument lambda's
  parameter: `| map (Some x) -> x`, and multi-parameter lambdas used as
  arguments must be parenthesized.
- At the start of an expression, `f x -> ...` is a call with a lambda argument
  only when `f` is a built-in that takes a function first: `all`, `any`,
  `components`, `count`, `drop_while`, `filter`, `filter_map`, `find`,
  `fixpoint`, `flat_map`, `flip`, `group_by`, `iterate`, `map`, `map_values`,
  `max_by`, `memo`, `merge_with`, `min_by`, `reject`, `sort_by`,
  `sort_by_desc`, `take_while`, `zip_with`. So `fib = memo n -> ...` applies
  `memo`, while `g = k v m -> ...` and `h = first rest -> ...` are
  three- and two-parameter lambdas, even if `k` or `first` names something.
  To pass a lambda to your own function there, parenthesize it:
  `cached = my_memo (n -> ...)`.

### Where a lambda body ends

- A lambda that is an **unparenthesized argument in a pipe stage** ends at the
  next `|`:
  `| map x -> x * 2 | sum` is `| map (x -> x * 2) | sum`.
- **Every other lambda** runs to the end of the expression containing it: the
  closing bracket, a `,` / `;` separator, the end of its block item, or the end
  of the binding. Pipes inside are part of the body:

```
step = live -> live | flat_map neighbors8 | counts   // all one lambda
| map (line -> line | split "," | map int)           // runs to the closing )
```

### Placeholder lambdas — `?`

`?` is shorthand for a lambda argument.

1. **In a pipe stage**, a `?` not inside parentheses acts as if an anonymous
   `x ->` were inserted just before the argument containing it; like any
   argument lambda, it runs to the end of the stage.
   - `| map ? * 2` is `| map (x -> x * 2)`
   - `| filter ?.0 == 'x'` is `| filter (x -> x.0 == 'x')`
   - `| fold 0 ? + ?` is `| fold 0 (a b -> a + b)`
   - `| sort_by ?.1` is `| sort_by (x -> x.1)`
   - If `?` is the first thing in the stage, the whole stage is the lambda:
     `| sum | ? * 2` doubles the total.
2. **Elsewhere**, `?` turns the nearest enclosing parentheses into a lambda:
   `map (? * 2) xs`, `filter (g[?] == '#')`, `map (f ? + 1)` is
   `map (x -> f x + 1)`.
3. **Accessor shorthand.** A `?` followed only by `.name` accessors, used as an
   argument, is its own lambda anywhere: `sort_by ?.1 pairs`, `map ?.len words`.
4. **Multiple `?` are positional arguments**, left to right:
   `fold 0 (? + ?)` is `fold 0 (a b -> a + b)`.
   (So `? * ?` does *not* square — use `x -> x * x`.)

Things to watch for:

- Grouping parentheses capture `?`: `any (not (? in xs))` means
  `any (not (x -> x in xs))`. Use `not in`: `any (? not in xs)`.
- In a pipe stage, the lambda starts at the first *argument* containing `?`:
  `| count ways ? > 0` is `count ways (x -> x > 0)`. Write
  `| count (ways ? > 0)`.
- An argument after the `?` lambda is swallowed by it:
  `| zip_with ? * ? bs` puts `bs` inside. Write `| zip_with (? * ?) bs`.

### Operators as functions

Wrapping an operator in parentheses gives the function: `fold 0 (+)`,
`zip_with (*) as bs`. (There are no operator sections — use `?`.)

### Pipe and compose

- `x | f` is `f x`. Lowest precedence; left-associative.
- `f >> g` is `x -> g (f x)`.

```
input | lines | map (split "," >> map int) | sum
```

### Method syntax — `.`

`x.f a b` is `f a b x`: the value before the dot becomes the **last**
argument, exactly as with `x | f a b`. The difference is precedence: `.` binds
tighter than application, `|` binds loosest.

```
design.starts_with towel     // starts_with towel design
seen.has pos                 // has pos seen
s.split ","                  // split "," s
xs.len                       // len xs (called at once: no other arguments)
```

- **Fields win.** If `x` has a field named `f` (record field, tuple index,
  enum named field), `x.f` reads the field. Otherwise it calls the function `f`.
- **`?.f` follows the same rule:** `?.len`, `?.0`, `filter (design.starts_with ?)`.
- `x.f` with arguments still missing is a partial application, so as an
  argument it needs parentheses: `g (design.starts_with towel)`.
- **Style:** use `|` for chains of transformations, `.` for properties and
  "X verb Y" relations. A one-line chain of dots with arguments
  (`input.lines.map int.sum`) does not work: `int.sum` binds first.

### Recursion

Top-level functions may call themselves and each other. Self tail calls are
guaranteed not to grow the stack.

---

## 5. Operators and precedence

Highest to lowest:

| Level | Operators | Assoc |
|---|---|---|
| 1 | `.field`, `.method`, `.0`, `[index]` (postfix, no space) | left |
| 2 | function application | left |
| 3 | `else` (fallback) | left |
| 4 | unary `-`, `not` | prefix |
| 5 | `*`, `/`, `%` | left |
| 6 | `+`, `-`, `++` | left |
| 7 | `..`, `..=` | none |
| 8 | `==`, `!=`, `<`, `<=`, `>`, `>=`, `in`, `not in` | none |
| 9 | `and` | left |
| 10 | `or` | left |
| 11 | `>>` | left |
| 12 | `->` (lambda) | right |
| 13 | `\|` | left |

Notes:

- `/` on two ints is floor division; `%` is **Euclidean** — the result is never
  negative for a positive divisor (`-1 % 4 == 3`), which makes wrap-around easy.
- `++` concatenates lists and strings.
- `==` and `<` are structural on all values except functions. Tuples, lists,
  and records compare lexicographically; enum variants compare by declaration order.
- Bitwise operations are named functions: `band`, `bor`, `bxor`, `shl`, `shr`.

### Membership — `in`, `not in`

`x in c` tests membership: an element of a list, set, or range; a key of a
map; a substring of a string (a single letter included). `x not in c` is its negation.

```
filter (? in g)          // positions that are on the grid
any (? not in drift)     // some neighbor is outside the drift
id in a..=b
```

### Tuple arithmetic

`+` and `-` on two tuples of the same length work element by element, and
`*` between a tuple and an int scales it. This makes grid movement direct:

```
(2, 3) + (0, 1)       // (2, 4)
pos + delta d * n     // move n steps in direction d
```

### Conditionals

`if cond then a else b` is an expression; `else` is required.

### Indexing and slicing

`xs[i]` indexes a list, string, or tuple from 0, and `m[k]` looks up a map key.
A negative index counts from the back of a list or string: `xs[-1]` is the
last item. Map keys are never counted from the back: `m[-1]` is the key `-1`.

`xs[a..b]` is a slice of a list or string: the items from `a` up to, not
including, `b`. `xs[a..=b]` includes `b`. Either end may be left out:
`s[2..]`, `s[..3]`, `s[..]`. The ends follow the same rules as Python:

- A negative end counts from the back: `s[-2..]` is the last two items,
  `s[..-1]` all but the last.
- Ends past either side are clamped, and a slice whose start is after its end
  is empty. A slice never misses.
- A slice of a string is a string; a slice of a list is a list.
- The ends are ints; a range value works too: `r = 1..3` then `s[r]`.
- A pipe inside an end needs parentheses: `s[(xs | len)..]`.

```
"abcdef"[1..3]     // "bc"
"abcdef"[1..=3]    // "bcd"
"abcdef"[-2..]     // "ef"
[1, 2, 3, 4][..2]  // [1, 2]
```

### Fallback — `else`

`a else b` gives `b` when `a` is a lookup that misses (a missing map key, or a
list/string index out of range) or is `None`. Any other error still fails.

```
freq[x] else 0
g[p] else '.'           // stepping off the grid gives '.'
get k m else default    // same as get k m | unwrap_or default
```

- `else` binds tighter than every operator except application and postfix
  access, so `x * freq[x] else 0` is `x * (freq[x] else 0)` and
  `g[p] else '.' == '.'` is `(g[p] else '.') == '.'`.
- Inside the `then` branch of an `if`, a bare `else` always belongs to the
  `if`. Use parentheses for a fallback there: `if c then (m[k] else 0) else 1`.
- `get` + `unwrap_or` remains the pipe-friendly form of the same thing.

---

## 6. Values and types

Dynamically typed. All values except functions can be compared, hashed, and
used as map keys or set members.

| Type | Literal / construction |
|---|---|
| Int, Float, Bool, String, Unit | see §2 |
| List | `[1, 2, 3]`, `[]`, spread `[x, ..rest]` — persistent vector, eager |
| Tuple | `(1, "a")`; fields `.0`, `.1`, ... |
| Record | `{ x: 1, y: 2 }`, shorthand `{ x, y }`; fields `.x` |
| Map | `#{ "a": 1, (0, 0): '#' }`, `#{}` |
| Set | `set [1, 2, 3]` |
| Range | `0..10` (excludes 10), `1..=10` (includes 10) |
| Seq | lazy sequences from ranges, `iterate`, `repeat`, `cycle` |
| Enum value | `N`, `Rect 3 4`, `Move { dx: 1, dy: 0 }` |
| Function | lambdas, built-ins, partial applications |

- **List spread:** `..xs` inside a list literal inserts every element of `xs`:
  `[closer[c], ..stack]`, `[..a, 0, ..b]`.
- **There is no separate char type.** A character is a one-letter string:
  `'r' == "r"`, they hash and sort the same, and either works anywhere the
  other does. `'r'` is another way to write `"r"`; single quotes must hold
  exactly one character. Strings iterate and index to one-letter strings
  (`s[0]`, `chars s`, `grid`).
- Character operations take one-letter strings: `'a' + 1` is `"b"`,
  `'c' - 'a'` is `2`, `'a'..='c'` is `["a", "b", "c"]`, as do `ord`, `digit`,
  and range patterns like `'a'..='z'` (which match only one-letter strings).
- Functions that rearrange a string's letters (`sort`, `sort_by`, `reverse`,
  `filter`, `take`, ...) return a string, and `chunks` / `windows` return a
  list of strings.
- **Maps in collection functions** behave as lists of `(key, value)` pairs:
  `map`, `count`, `any`, `sort_by`, etc. all see pairs. `filter` and `reject`
  on a map return a map; `map` returns a list (use `map_values` to keep a map).
- Ranges and other Seqs are lazy; all list functions accept them.
  `to_list` forces one.
- **Block vs record:** `{` followed by `ident :`, `ident ,`, or `ident }` is a
  record; anything else is a block.
- **Positions** in grid helpers are `(row, col)` tuples.

---

## 7. Enums

```
enum Dir { N, E, S, W }

enum Shape
  Circle r
  Rect w h
  Empty

enum Instr
  Move { dx, dy }
  Turn Dir
  Halt
```

- Variants go one per line in an indented block, or comma-separated in braces.
- Positional fields are curried constructors: `Rect 3 4`, `radii | map Circle`.
- Named fields: `Move { dx: 1, dy: 0 }`, accessed as `m.dx`.
- **Fieldless enums are ordered:** `Dir.all == [N, E, S, W]`, `d.index`,
  and values compare by declaration order.
- For rotations and other mappings between variants, prefer an explicit
  `match` over index arithmetic. It doesn't depend on declaration order:

```
right = match { N -> E, E -> S, S -> W, W -> N }
left  = match { N -> W, W -> S, S -> E, E -> N }
```

---

## 8. Pattern matching

### `match`

```
match value
  pattern -> expr
  pattern if guard -> expr
```

Arms go one per line in an indented block (or comma-separated in braces) and
are tried top to bottom. If no arm matches, it is a runtime error showing the
value. An arm body can be an indented block of its own:

```
match cmd
  "cd {dir}" ->
    path = path ++ [dir]
    walk path rest
  _ -> walk path rest
```

**`match` without a subject is a function**, which is how multi-arm lambdas
are written:

```
len = match
  [] -> 0
  [_, ..rest] -> 1 + len rest

instrs | map (match { Turn d -> d, _ -> N })
```

### Patterns

| Pattern | Examples |
|---|---|
| Literal | `0`, `-1`, `'#'`, `"abc"`, `true`, `()` |
| Bind | `x` |
| Wildcard | `_` |
| Tuple | `(a, b)`, `(_, 0)` |
| List | `[]`, `[x]`, `[x, ..rest]`, `[..init, last]`, `[first, .., last]`, `[a, b, ..]` |
| Variant | `N`, `Rect w h`, `Turn N`, `Move { dx, dy: 0 }` |
| Record | `{ x, y }`, `{ x: 0, .. }` |
| Range | `0..10`, `'a'..='z'` |
| Or | `N or S -> ...` |
| As | `[x, ..] as row` — bind the whole value too |
| Pin | `^target` — compare to an existing variable instead of binding |
| Guard | `pat if cond -> ...` (arms only) |
| String | `"move {n:int} from {a:int} to {b:int}"` — see below |

A list pattern may contain at most one `..` (optionally named: `..rest`), at
any position.

Patterns nest freely: `Move { dx: 0, dy } as m if dy > 0 -> ...`.

Patterns are used in `match` arms, lambda parameters, and bindings.

### String patterns

A string literal containing `{...}` holes is a template pattern.

```
parse = match
  "turn on {x1:int},{y1:int} through {x2:int},{y2:int}" -> On x1 y1 x2 y2
  "toggle {x1:int},{y1:int} through {x2:int},{y2:int}"  -> Toggle x1 y1 x2 y2
  "{name} -> {rest}" -> Wire name rest
```

- `{name}` captures text. A capture matches as **little** as possible such that
  the rest of the template still matches; the last capture takes the remainder.
- `{name:type}` captures and converts; if conversion fails, the arm fails.
  Types: `int`, `float`, `char` (exactly one letter), `ints` (all integers in the capture, as a list).
- `{_}` matches text without binding it.
- Holes may not be adjacent (`{a}{b}` is an error) — there must be literal text
  between them.

### Exhaustiveness

Matches are checked at runtime. Additionally, when every arm of a `match` is a
variant of one declared enum (plus optional guards), the interpreter warns
before running if a variant is missing.

---

## 9. Errors and debugging

- Runtime errors report file, line, column, and the offending value(s). Failed
  pattern matches show the pattern and the value.
- `panic "msg {x}"` — abort with a message.
- `assert cond "msg"` — abort if `cond` is false.
- `dbg` — prints its argument (with source line) and returns it unchanged, so
  it drops into pipelines: `input | lines | dbg | map int | sum`.

---

## 10. Standard library (v1)

All functions are curried, with the data argument **last** so they pipe (and
work with method syntax: `xs.take 3`).

**Parsing and strings**

| Function | Description |
|---|---|
| `read path` | a file's text; `path` is relative to the `.nog` file (§1) |
| `lines s` | split on `\n`; drops a trailing empty line; trims `\r` |
| `paragraphs s` | split on blank lines |
| `split sep s` | split on a separator string |
| `words s` | split on whitespace |
| `chars s` | list of one-letter strings |
| `int s` | parse an integer (error if invalid) |
| `ints s` | every integer in `s`, including negatives: `ints "x=-3, y=4"` is `[-3, 4]` |
| `digit c` | a one-digit string as an int: `digit '7'` is `7` |
| `digits s` | each digit as an int |
| `grid s` | `Map (row, col) String` over all cells, one letter each |
| `trim`, `upper`, `lower` | string cleanup |
| `pad_left n c s`, `pad_right n c s` | widen `s` to `n` letters with the one-letter string `c`: `pad_left 3 '0' "7"` is `"007"`; longer strings are unchanged |
| `starts_with p s`, `ends_with p s` | prefix / suffix test |
| `strip_prefix p s`, `strip_suffix p s` | `Some rest` if `s` has that prefix / suffix, else `None` |
| `replace from to s` | replace every occurrence |
| `join sep xs` | join into a string |
| `str x` | convert any value to a string |

**Lists and sequences**

`map`, `filter`, `reject`, `filter_map f` (keeps `x` for each `Some x`),
`fold init f`, `scan init f` (one result per element, not including `init`),
`flat_map`, `flatten`, `len`, `first`, `last`, `take n`, `drop n`,
`take_while`, `drop_while`, `reverse`, `sort`, `sort_desc`, `sort_by key`,
`sort_by_desc key`, `min`, `max`, `min_by key`, `max_by key`, `sum`,
`product`, `median`, `count pred`, `any pred`, `all pred`,
`find pred` (`Some x` / `None`), `index_of x`, `zip`, `zip_with f`,
`enumerate` (gives `(i, x)`), `windows n`, `chunks n` (on a string, both give
strings: `chunks 2 "asdf"` is `["as", "df"]`; the last chunk may be shorter),
`pairs` (all unordered
pairs), `combinations k`, `permutations`, `transpose`, `unique`,
`all_unique`, `first_dup` (first value seen twice), `counts`
(Map value → count), `group_by key` (Map key → list), `top k key`,
`remove_at i`, `replicate n x`.

- `min` and `max` take a list. For two values, write `max [a, b]`.
- `transpose` swaps rows and columns, stopping at the shortest row;
  `transpose [a, b]` is `zip a b`.

**Maps and sets**

| Function | Result |
|---|---|
| `m[k]` | the value; a miss (so `m[k] else d` gives `d`) if `k` is not a key |
| `get k m` | `Some v`, or `None` if `k` is not a key; `get k m \| unwrap_or d` is `m[k] else d` |
| `has k m`, `k in m` | whether `k` is a key |
| `insert k v m` | a new map with `k` set to `v`, added or replaced |
| `remove k m` | a new map without `k`; unchanged if `k` is missing |
| `update k f m` | a new map with `m[k]` replaced by `f m[k]`; a miss if `k` is missing |

Also `keys`, `values`, `map_values f`, `to_map` (from pairs; the last value
for a key wins), `merge_with f`, `set`, `add x`, `union`, `intersect`,
`diff`.

**Sequences**

`iterate f x` (infinite: `x, f x, f (f x), ...`), `repeat x`, `cycle xs`,
`fixpoint f x` (apply `f` until the value stops changing),
`nth n` (n-th element of any list or seq).

**Math**

`abs`, `sign`, `pow b e`, `gcd`, `lcm`, `band`, `bor`, `bxor`, `shl`, `shr`,
`manhattan p` (sum of absolute values of a tuple; distance from the origin).

**Grids and graphs**

| Function | Description |
|---|---|
| `positions c grid` | set of positions holding `c`: `grid input \| positions '#'` |
| `neighbors4 (r, c)` | the 4 orthogonal neighbors (may be off the grid) |
| `neighbors8 (r, c)` | all 8 neighbors (may be off the grid) |
| `components next nodes` | split a set into connected groups (list of sets), following `next` and staying inside `nodes` |
| `bfs start next` | `next : node -> list of nodes`; returns `Map node → distance` |
| `dijkstra start next` | `next : node -> list of (node, cost)`; returns `Map node → distance` |

Graph built-ins run in Rust with mutable internals; only their results are
immutable Nog values.

**Functions**

`memo f` — caches results by argument. A multi-parameter function caches on
all its arguments together. Works with recursion through a top-level name:

```
ways = memo n -> if n <= 1 then 1 else ways (n - 1) + ways (n - 2)
```

Each `memo` call creates its own cache, which lives as long as the function
value.

`id`, `const x`, `flip f`.

**Option**

Built-in enum `Option { Some x, None }` returned by `find`, `get`,
`strip_prefix`, etc. `unwrap`, `unwrap_or default`.

---

## 11. Example

```
enum Op { Add n, Mul n, Sq }

parse = match
  "old * old"     -> Sq
  "old + {n:int}" -> Add n
  "old * {n:int}" -> Mul n

apply = x -> match
  Add n -> x + n
  Mul n -> x * n
  Sq    -> x * x

ops = input | lines | map parse

part1 = ops | fold 1 apply
part2 = input
| lines
| map int
| counts
| sort_by ?.1
| map ?.0
| reverse
| take 3
| product
```

More in [examples/](examples/).

---

## 12. Open questions

- **Big integers** — 64-bit with overflow errors for v1; switch to arbitrary
  precision if a puzzle needs it?
- **Map literal syntax** — `#{ k: v }` is provisional.
- **Mutation** — whether to add `var` / `:=` for hot simulation loops.
- **Record update** — `{ ..p, x: 1 }` to copy a record with a field changed.
- **Pins in string patterns** — `"{^name}: {v:int}"`.
- **Positional enum field names** — whether `instr.src` should work on
  `Cpy src dst`.
