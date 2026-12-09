# A Guide to Nog

Nog is a small language for Advent of Code puzzles. A solution is a few lines
that turn `input` into an answer, mostly by piping data through built-in
functions.

This guide is the friendly tour. For the exact rules (precedence, where a
lambda ends, layout corner cases) see [SPEC.md](SPEC.md).

In the examples, `// 42` after an expression shows what it evaluates to.

---

## 1. Running a solution

Write your solution in `src/bin/dayXX/solution.nog`:

```
input = read "example.txt"
// input = read "input.txt"

part1 = input | lines | map int | sum
```

Then run it, and you'll see something like this:

```
cargo run --release --bin nog -- day01
```

```
Day 01 (example.txt)
  Part 1: 24000  (120.30µs)
  Part 2: not solved yet
```

- `input` is the text your solution works on. `read "example.txt"` reads a
  file from the same folder as the `.nog` file. When the example works, swap
  the comment to the `input.txt` line.
- `part1` and `part2` are printed if they exist. Leave one out and the runner
  says "not solved yet".
- Everything else is yours to name. Top-level definitions can come in any
  order and can use each other.

### Which input runs

1. A file named on the command line, for a one-off run:
   `cargo run --release --bin nog -- day01 input.txt`. This replaces the
   file's own `input`.
2. Otherwise, whatever the file's `input = read "..."` says.
3. If the file doesn't define `input` at all, `input.txt`.

The first line of output always says which file was used.

In VS Code (with the extension from `tools/vscode-nog/`):

- **F5** runs the open file, using its own `input`
- **Shift+F5** runs it on `example.txt`
- **Ctrl+F5** runs it on `input.txt`

`read` is an ordinary function, so a puzzle with more than one file can read
them all: `rules = read "rules.txt"`.

---

## 2. A first solution

> The input is groups of numbers separated by blank lines. Part 1: the largest
> group total. Part 2: the sum of the three largest totals.

```
1000
2000

4000

5000
6000
```

```
totals = input | paragraphs | map (lines >> map int >> sum)

part1 = totals | max
part2 = totals | sort_desc | take 3 | sum
```

Reading it left to right:

1. `input | paragraphs` splits the text at blank lines: three strings.
2. `map (...)` does something to each paragraph:
   `lines >> map int >> sum` means "split into lines, then turn each into an
   int, then add them up". `>>` glues functions together.
3. `totals` is now `[3000, 4000, 11000]`.
4. `max` picks the largest; `sort_desc | take 3 | sum` adds the top three.

That is most of Nog: **split the input, transform each piece, combine.**

---

## 3. Pipes

`x | f` means `f x`. You read a pipeline top to bottom like a recipe:

```
part1 = input
  | lines
  | map int
  | filter (? > 100)   // keep the big ones
  | sum
```

A line that starts with `|` continues the line above, so long pipelines can be
split up and commented. Blank lines and comments in between are fine.

Every built-in takes its "data" argument **last**, which is what makes this
work: `take 3` is a function waiting for a list.

### Method syntax

`x.f a` is the same as `x | f a`, but binds tightly, so it reads well inside
expressions:

```
"a,b,c".split ","          // ["a", "b", "c"]
[3, 1, 2].len              // 3
"x=-3, y=4".ints           // [-3, 4]
```

Rule of thumb: `|` for a chain of steps, `.` for "X does Y" or "X's Y"
(`design.starts_with towel`, `seen.has pos`, `xs.len`).

---

## 4. Parsing input

Most puzzles start by turning text into numbers. The usual moves:

| The input looks like | Write |
|---|---|
| one number per line | `input \| lines \| map int` |
| numbers anywhere in a line | `input \| lines \| map ints` |
| `1,2,3` on one line | `input \| trim \| split "," \| map int` |
| a block of digits (`12345`) | `input \| lines \| map digits` |
| groups separated by blank lines | `input \| paragraphs` |
| a 2D picture of `#` and `.` | `grid input` |
| words separated by spaces | `input \| lines \| map words` |

`ints` is the workhorse: it finds every integer in a string, minus signs
included, and ignores everything else.

```
ints "Sensor at x=2, y=-18"     // [2, -18]
```

For lines with a fixed shape, use a **string pattern** (section 7):

```
parse = "{a:int}-{b:int}" -> (a, b)
parse "3-7"                     // (3, 7)
```

Two-part inputs split nicely with a destructuring binding:

```
[rules, updates] = input | paragraphs
```

---

## 5. Values

| Kind | Looks like | Notes |
|---|---|---|
| Int | `42`, `-7`, `1_000_000` | 64-bit; overflow is an error |
| Float | `3.14` | |
| Bool | `true`, `false` | |
| Letter | `'a'`, `'#'`, `'\n'` | just a one-letter string: `'a' == "a"` |
| String | `"hello"`, `"x = {x}"` | `{x}` drops a value in |
| List | `[1, 2, 3]` | `xs[0]` is the first element |
| Tuple | `(2, 3)` | `p.0`, `p.1`; great for grid positions |
| Record | `{ x: 1, y: 2 }` | `r.x` |
| Map | `#{ "a": 1, "b": 2 }` | `m["a"]` |
| Set | `set [1, 2, 3]` | |
| Range | `0..5`, `1..=5` | `0..5` stops before 5; `1..=5` includes 5 |

Everything is immutable. "Changing" a map gives you a new map:

```
m = #{ "a": 1 }
m2 = m.insert "b" 2         // #{"a": 1, "b": 2}; m is unchanged
```

Some handy behaviour:

- There's no separate char type. `'r'` and `"r"` are the same value, so use
  whichever quotes you like. Splitting, indexing (`s[0]`), `chars`, and `grid`
  all give one-letter strings.
- Slicing works like Python, on strings and lists: `s[1..3]`, `s[2..]`,
  `s[..-1]`, `s[1..=3]`. Negative indices count from the back: `s[-1]` is the
  last letter. Slicing a string gives a string.
- `++` joins lists or strings: `[1, 2] ++ [3]`, `"ab" ++ "c"`.
- `[x, ..rest]` builds a list with `x` in front of `rest`.
- `x in xs` checks membership in a list, set, range, map (keys), or string.
  `x not in xs` is the opposite.
- Tuples add up element by element: `(2, 3) + (0, 1)` is `(2, 4)`, and
  `(0, 1) * 3` is `(0, 3)`. Perfect for moving around a grid.
- `%` never goes negative: `-1 % 4` is `3`. Good for wrapping around.
- `/` on ints rounds down.
- Anything except a function can be compared with `==` and `<`, sorted, or
  used as a map key, including tuples and lists.

---

## 6. Functions

### Defining and calling

Functions are values made with `->`. You call them by putting arguments after
them with spaces, no parentheses or commas:

```
double = x -> x * 2
add = a b -> a + b

double 5            // 10
add 2 3             // 5
add 2 (double 3)    // 8   (parentheses group, they don't call)
```

Giving a function only some of its arguments makes a new function:

```
add10 = add 10
add10 5             // 15
[1, 2, 3] | map (add 10)   // [11, 12, 13]
```

A longer function body goes on indented lines. The last line is the result:

```
area = box ->
  (w, h) = box
  w * h
```

Parameters can be patterns, which unpacks arguments for you:

```
dist = (x, y) -> abs x + abs y
dist (3, -4)        // 7
```

### `?`, the quick lambda

For tiny functions, `?` stands for "the argument":

```
[1, 2, 3] | map ? * 2            // [2, 4, 6]
[5, 50, 500] | filter ? > 10     // [50, 500]
["ab", "c"] | sort_by ?.len      // ["c", "ab"]
```

In a pipe, the `?` function runs until the next `|`. Elsewhere, it takes over
the nearest parentheses: `map (? * 2) xs`.

Two `?`s mean **two arguments**, not the same one twice:

```
[1, 2, 3] | fold 0 ? + ?         // 6, same as fold 0 (a b -> a + b)
```

So `? * ?` multiplies two different values. To square, write `x -> x * x`.

When `?` misbehaves, the fix is nearly always to add parentheses or to switch
to a named `x -> ...`. See [Gotchas](#13-gotchas).

### Operators as functions

Wrap an operator in parentheses to use it as a function:

```
[1, 2, 3] | fold 1 (*)           // 6
zip_with (+) [1, 2] [10, 20]     // [11, 22]
```

### Composing

`f >> g` makes a function that does `f`, then `g`:

```
words >> len                     // counts the words in a string
```

---

## 7. `match` and patterns

`match` picks the first arm whose pattern fits:

```
describe = n -> match n
  0 -> "zero"
  1 -> "one"
  n if n < 0 -> "negative"
  _ -> "many"
```

`_` matches anything. `if` after a pattern adds an extra condition.

`match` with nothing after it is a function that matches its argument, which
is the neat way to write a function with several cases:

```
len2 = match
  [] -> 0
  [_, ..rest] -> 1 + len2 rest
```

Short matches fit on one line with braces:

```
sign2 = match { 0 -> "zero", _ -> "nonzero" }
```

### What patterns can do

```
(a, b)              // a tuple
[first, ..rest]     // a list with at least one element
[..init, last]      // the last element
[a, b]              // exactly two elements
{ x, y }            // a record's fields
Some x              // an enum variant
1..=9               // a number in a range
'a'..='z'           // a lowercase letter
N or S              // either one
[x, ..] as row      // match, and keep the whole thing as row
^target             // equal to the existing variable target
```

Patterns also work on the left of `=` and in function parameters:

```
(x, y) = (3, 4)
[head, ..tail] = [1, 2, 3]
```

### String patterns

This is Nog's best trick for parsing. A string with `{holes}` matches text and
pulls out the pieces:

```
parse = match
  "move {n:int} from {a:int} to {b:int}" -> (n, a, b)
  "{name} -> {target}" -> (name, target)
```

- `{name}` captures text (as little as it can while the rest still matches).
- `{name:int}` captures and converts to an int. Also `:float`, `:char` (exactly one letter), and
  `:ints` (every integer inside, as a list).
- `{_}` matches text without keeping it.
- If a conversion fails, that arm doesn't match and the next is tried.
- Two holes can't touch: `{a}{b}` is an error. Put some text between them.

String patterns work anywhere patterns do:

```
"{w:int}x{h:int}" = "3x4"           // binds w = 3, h = 4
input | lines | map "{a}: {b}" -> (a, b)
```

---

## 8. Enums

An enum is a type with a fixed list of shapes:

```
enum Instr
  Cpy src dst
  Inc reg n
  Jnz src off

enum Dir { N, E, S, W }
```

Make one by calling the variant like a function (`Inc "a" 5`), take it apart
with `match`:

```
parse = match
  "cpy {s} {d}"     -> Cpy s d
  "inc {r} {n:int}" -> Inc r n
  "jnz {s} {o:int}" -> Jnz s o

exec = regs -> match
  Inc r n -> regs.insert r (regs[r] else 0 + n)
  _ -> regs
```

Nog warns you before running if a `match` over an enum forgets a variant.

Turning is easiest written out by hand:

```
right = match { N -> E, E -> S, S -> W, W -> N }
```

`Option` is built in: `Some x` or `None`. It comes back from functions that
might not find anything, like `find`, `get`, and `strip_prefix`.

---

## 9. When something might be missing: `else`

`a else b` gives `b` if `a` is a lookup that missed or is `None`:

```
counts = #{ 'a': 2 }
counts['a'] else 0       // 2
counts['z'] else 0       // 0
g[(-1, 0)] else '.'      // stepping off a grid gives '.'
[1, 2, 3].find (? > 5) else 0   // 0
```

Other errors (like dividing by zero) still fail as normal.

`else` grabs only the thing right before it: `x * m[k] else 0` is
`x * (m[k] else 0)`.

In a pipeline, `unwrap_or` does the same job: `xs | find (? > 5) | unwrap_or 0`.

### Looking up a map key

There are four ways to look up a key. Pick by what should happen when the key
is missing:

| Write | Key there | Key missing | Use it when |
|---|---|---|---|
| `m[k]` | the value | error (fails the part) | the key must be there |
| `m[k] else d` | the value | `d` | a default makes sense, like `0` |
| `m.get k` | `Some v` | `None` | you'll `match` on whether it was found |
| `k in m`, `m.has k` | `true` | `false` | you only need to know if it's there |

```
m = #{ "a": 1 }
m["a"]                   // 1
m["b"] else 0            // 0
m.get "b"                // None
m.get "b" | unwrap_or 0  // 0, the same as m["b"] else 0
"b" in m                 // false
```

`m[k] else d` is the usual choice. Reach for `get` when a missing key needs its
own branch:

```
match m.get k
  Some v -> v * 2
  None -> 0
```

Inside `map`, `?` works with either: `keys | map (m[?] else 0)`.

**Changing a value that might not be there.** Maps never change in place:
`insert` gives back a new map. `update k f` only works when `k` is there, so
for a counter or a running total, use `insert` with a default:

```
m.insert k ((m[k] else 0) + 1)     // add one, starting from 0
m.insert k ((m[k] else []) ++ [x]) // add x to a list, starting from []
```

To get a value or add it if missing, return the value and the new map
together:

```
get_or_insert = key value m -> if key in m then (m[key], m) else (value, m.insert key value)
get_or_insert "b" 5 #{ "a": 1 }    // (5, #{"a": 1, "b": 5})
```

If you're doing this to cache a function's results, use `memo` instead
([§11](#memo-for-counting-ways)).

---

## 10. Grids

`grid input` turns a picture into a map from `(row, col)` to the letter there:

```
#.
.#
```

```
g = grid input           // #{(0, 0): '#', (0, 1): '.', (1, 0): '.', (1, 1): '#'}
walls = g | positions '#'   // set [(0, 0), (1, 1)]
g[(0, 1)]                // '.'
```

Positions are `(row, col)`: row 0 is the top line, going down.

Moving around:

```
up = (-1, 0)
p + up                   // one step up
p + up * 3               // three steps up
neighbors4 p             // the 4 cells next to p (may be off the grid)
neighbors8 p             // including diagonals
```

Keep only neighbours that are on the grid with `filter (? in g)`.

To read a cell that might be off the edge: `g[p] else '.'`.

---

## 11. Repeating things

There are no loops. Instead, pick the shape of repetition you need:

| You want to... | Use |
|---|---|
| combine a list into one value | `fold start f` |
| keep every intermediate value | `scan start f` |
| apply a step `n` times | `iterate step x \| nth n` |
| step until nothing changes | `fixpoint step x` |
| step until a condition | `iterate step x \| find done` |
| something irregular | a recursive function |

```
[1, 2, 3, 4] | fold 0 (acc x -> acc + x)    // 10
[1, 2, 3, 4] | scan 0 (acc x -> acc + x)    // [1, 3, 6, 10]
iterate (? * 2) 1 | nth 10                  // 1024
iterate (? * 2) 1 | find (? > 1000)         // Some 1024
```

### Recursion

Top-level functions can call themselves. A function whose last step is calling
itself (a *tail call*) runs in constant stack, so it is fine for long loops:

```
collatz = n steps -> match n
  1 -> steps
  n if n % 2 == 0 -> collatz (n / 2) (steps + 1)
  n -> collatz (3 * n + 1) (steps + 1)

collatz 27 0         // 111
```

### `memo` for counting ways

Wrap a function in `memo` and it remembers every answer it has worked out.
This turns slow "count the ways" recursions into fast ones:

```
fib = memo n -> if n < 2 then n else fib (n - 1) + fib (n - 2)
fib 90               // 2880067194370816120
```

### Graph search

`bfs` and `dijkstra` find shortest distances from a start node. You describe
the graph with a function that lists a node's neighbours:

```
// bfs: neighbours are a list of nodes; every step costs 1.
dist = bfs start (p -> neighbors4 p | filter (q -> g[q] else '#' != '#'))
dist[goal]

// dijkstra: neighbours come with a cost.
dist = dijkstra start (p -> neighbors4 p | filter (? in g) | map (q -> (q, g[q])))
```

Both give back a map from each reachable node to its distance.

`components next nodes` splits a set of nodes into connected groups, such as
the separate regions of a map.

---

## 12. Debugging

### Printing with `dbg`

`dbg` is Nog's print. It prints a value with its line number and then returns
the value unchanged, so you can drop it in anywhere without changing the
program's result:

```
part1 = input
  | lines
  | dbg                 // see the lines
  | map int
  | sum
```

On an input of four numbers, that prints:

```
[line 3] ["1000", "2000", "4000", "5000"]
```

Some places it is handy:

```
| map dbg               // print every element, one per line
| map (x -> dbg (x, score x))   // print each element next to something about it
p = dbg (p + delta d)   // see a value in the middle of a function
total.dbg               // method form works too
```

To label a print, wrap the value in a tuple or string:
`dbg ("after step", n, pos)` or `dbg "pos = {pos}"`.

`dbg` writes to stderr, so it shows up in the terminal next to the answers.
Remove it when you're done: it can slow a hot loop down a lot.

### Stopping on purpose

- `assert cond "message"` stops with the message if `cond` is false:
  `assert (len row == width) "ragged row {row}"`.
- `panic "bad input: {line}"` stops with a message. Handy as the last arm of a
  `match` you think can't happen: `_ -> panic "unexpected {x}"`.

### Errors

Errors show the file, line, and column, and the value that caused trouble.
Failed matches show both the pattern and the value. In VS Code they appear in
the Problems panel.

---

## 13. Gotchas

**Spaces matter in a few places.**

- `f [1, 2]` calls `f` with a list; `xs[1]` (no space) indexes.
- `a - 1` subtracts; `a -1` passes `-1` as an argument to `a`.
- `p.x` (no space) is a field.

**Negative indices wrap around.** `row[x - 1] else '.'` at `x = 0` gives the
*last* item of `row`, not `'.'`. For grids, use `grid`: it gives a map keyed by
`(row, col)`, where `g[(0, -1)] else '.'` really is `'.'`.

**`?` grabs more than you meant.**

- `| count ways ? > 0` is read as `count ways (x -> x > 0)`.
  Write `| count (ways ? > 0)`.
- `any (not (? in xs))` makes `? in xs` the function. Write `any (? not in xs)`.
- `| zip_with ? * ? bs` swallows `bs`. Write `| zip_with (? * ?) bs`.

**Lambdas as arguments take one parameter.** `| map x -> x * 2` is fine, but a
two-parameter lambda as an argument needs parentheses:
`fold 0 (acc x -> acc + x)`. So do multi-word patterns: `| map (Some x) -> x`.

**`memo n -> ...` calls `memo`; `first rest -> ...` doesn't call `first`.** At
the start of a definition, `name x -> ...` passes a lambda to `name` only when
`name` is a built-in that takes a function first, like `memo`, `map`, `filter`,
or `count`. Any other name, including your own functions, is just the first
parameter. To pass a lambda to your own function, use parentheses:
`cached = my_memo (n -> ...)`.

**`min` and `max` take a list.** For two values write `max [a, b]`.

**A chain of dots with arguments doesn't work.** `input.lines.map int.sum`
reads `int.sum` first. Use pipes for chains.

**Indent with spaces.** Tabs in indentation are an error.

**`if` needs an `else`.** Every `if ... then ...` must have one.

---

## 14. Built-ins by task

All built-ins take their data last, so `xs | take 3` and `xs.take 3` both work.

**Reading text**
`read path` (a file's text, relative to the `.nog` file), `lines`, `paragraphs`, `split sep`, `words`, `chars`, `trim`, `int`, `ints`,
`digit`, `digits`, `grid`, `upper`, `lower`, `replace from to`, `join sep`,
`str` (anything to a string), `pad_left n c` / `pad_right n c` (widen to `n`
letters with `c`: `pad_left 3 '0' "7"` is `"007"`), `starts_with p`, `ends_with p`,
`strip_prefix p` / `strip_suffix p` (give `Some rest` or `None`).

**Transforming lists**
`map f`, `filter f`, `reject f` (opposite of filter), `filter_map f` (keep the
`x` from each `Some x`), `flat_map f`, `flatten`, `enumerate` (gives
`(index, x)`), `zip`, `zip_with f`, `reverse`, `take n`, `drop n`,
`take_while f`, `drop_while f`, `windows n` (overlapping slices),
`chunks n` (non-overlapping slices; the last may be shorter; on a string
both give strings: `chunks 2 "asdf"` is `["as", "df"]`), `transpose`, `unique`, `remove_at i`,
`replicate n x`.

**Sorting**
`sort`, `sort_desc`, `sort_by key`, `sort_by_desc key`, `top k key`.

**Summing up**
`sum`, `product`, `len`, `min`, `max`, `min_by key`, `max_by key`, `median`,
`count f`, `any f`, `all f`, `first`, `last`, `nth n`.

**Finding**
`find f` (`Some x` / `None`), `index_of x`, `first_dup` (first value seen
twice), `all_unique`.

**Grouping and counting**
`counts` (map of value → how many), `group_by key` (map of key → list).

**Combinatorics**
`pairs` (every unordered pair), `combinations k`, `permutations`.

**Maps**
`m[k]` (error if missing), `m[k] else d`, `get k` (gives `Some`/`None`),
`has k`, `insert k v`, `remove k`, `update k f` (error if `k` is missing),
`keys`, `values`, `map_values f`, `to_map` (from a list of
pairs), `merge_with f`. Most list functions treat a map as a list of
`(key, value)` pairs; `filter` and `reject` on a map give back a map.

**Sets**
`set xs`, `add x`, `union`, `intersect`, `diff`, `x in s`.

**Repeating**
`fold`, `scan`, `iterate f x`, `fixpoint f x`, `repeat x`, `cycle xs`.

**Math**
`abs`, `sign`, `pow b e`, `gcd`, `lcm`, `manhattan`, and bitwise `band`,
`bor`, `bxor`, `shl`, `shr`.

**Grids and graphs**
`positions c`, `neighbors4`, `neighbors8`, `bfs start next`,
`dijkstra start next`, `components next nodes`.

**Functions**
`memo f`, `id`, `const x`, `flip f`.

**Option**
`unwrap`, `unwrap_or default`.

**Debugging**
`dbg`, `assert cond msg`, `panic msg`.

---

## 15. Where next

- [examples/](examples/) has eleven complete puzzle solutions; the table in
  its README says what each one shows off.
- [SPEC.md](SPEC.md) has the precise rules when something surprises you.
