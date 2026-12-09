//! Tests for the Nog interpreter: the example programs in `lang/examples/`
//! on small inputs, plus short snippets for individual language rules.

use std::path::Path;

use aoc2026::nog;

/// Runs `src` with `input`; returns part1 and part2 as displayed, or the error.
fn run(src: &str, input: &str) -> (String, String) {
    let (src, input) = (src.to_string(), input.to_string());
    std::thread::Builder::new()
        .stack_size(1 << 30)
        .spawn(move || {
            let it = match nog::load(&src, &input) {
                Ok(it) => it,
                Err(e) => return (format!("error: {e}"), String::new()),
            };
            let show = |name| match it.part(name) {
                None => "-".to_string(),
                Some(Ok(v)) => v.to_string(),
                Some(Err(e)) => format!("error: {e}"),
            };
            (show("part1"), show("part2"))
        })
        .unwrap()
        .join()
        .unwrap()
}

/// Evaluates a single expression as `part1`.
fn eval(expr: &str) -> String {
    run(&format!("part1 = {expr}"), "").0
}

fn example(name: &str, part1: &str, part2: &str) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("lang/examples");
    let src = std::fs::read_to_string(dir.join(format!("{name}.nog"))).unwrap();
    let input = std::fs::read_to_string(dir.join(format!("inputs/{name}.txt"))).unwrap();
    assert_eq!(run(&src, &input), (part1.to_string(), part2.to_string()), "example {name}");
}

#[test]
fn examples() {
    example("01_two_columns", "11", "31");
    example("02_steady_reports", "2", "4");
    example("03_snowdrifts", "16", "8");
    example("04_register_machine", "107", "7");
    example("05_towel_designs", "6", "16");
    example("06_game_of_life", "121", "-");
    example("07_cheapest_path", "40", "-");
    example("08_fresh_ranges", "3", "14");
    example("09_bracket_checker", "26397", "288957");
    example("10_passphrases", "5", "3");
    example("11_taxicab_walk", "8", "4");
}

#[test]
fn spec_example() {
    let src = r#"
enum Op { Add n, Mul n, Sq }

parse = match
  "old * old"     -> Sq
  "old + {n:int}" -> Add n
  "old * {n:int}" -> Mul n

apply = x -> match
  Add n -> x + n
  Mul n -> x * n
  Sq    -> x * x

ops = input | lines | take 3 | map parse

part1 = ops | fold 1 apply
part2 = input
| lines
| drop 3
| map int
| counts
| sort_by ?.1
| map ?.0
| reverse
| take 3
| product
"#;
    // ((1 + 2) * 3)^2 = 81; counts: 5 x3, 7 x2, 2 x1 -> 5 * 7 * 2
    let input = "old + 2\nold * 3\nold * old\n5\n7\n5\n2\n7\n5\n";
    assert_eq!(run(src, input), ("81".into(), "70".into()));
}

#[test]
fn placeholders() {
    assert_eq!(eval("[1, 2, 3] | map ? * 2"), "[2, 4, 6]");
    assert_eq!(eval("[1, 2, 3] | map ? * 2 | sum"), "12");
    assert_eq!(eval("[1, 2, 3] | fold 0 ? + ?"), "6");
    assert_eq!(eval("[1, 2, 3] | sum | ? * 2"), "12");
    assert_eq!(eval("[(1, 'b'), (2, 'a')] | sort_by ?.1"), "[(2, \"a\"), (1, \"b\")]");
    assert_eq!(eval("[(1, 'x'), (2, 'y')] | filter ?.1 == 'x'"), "[(1, \"x\")]");
    assert_eq!(eval("map (? * 2) [1, 2]"), "[2, 4]");
    assert_eq!(eval("sort_by ?.1 [(1, 3), (2, 1)]"), "[(2, 1), (1, 3)]");
    assert_eq!(eval("fold 0 (? + ?) [1, 2, 3]"), "6");
    assert_eq!(eval("[\"ab\", \"c\"] | map ?.len"), "[2, 1]");
    assert_eq!(eval("[5, 1] | count (? > 2)"), "1");
    assert_eq!(eval("[1, 2] | zip_with (? * ?) [3, 4]"), "[3, 8]");
}

#[test]
fn lambdas() {
    assert_eq!(eval("[1, 2] | map x -> x + 1 | sum"), "5");
    assert_eq!(eval("[(1, 2), (3, 4)] | map (a, b) -> a * b"), "[2, 12]");
    assert_eq!(eval("fold 0 (acc x -> acc + x) [1, 2, 3]"), "6");
    assert_eq!(eval("[\"1-2\", \"3-4\"] | map \"{a:int}-{b:int}\" -> a + b"), "[3, 7]");
    assert_eq!(eval("[Some 1, Some 3] | map (Some x) -> x * 10"), "[10, 30]");
    assert!(eval("[None] | map (Some x) -> x").contains("doesn't match"));
    let src = "
add = a b -> a + b
inc = add 1
twice = f -> f >> f
part1 = twice inc 5
part2 = [1, 2, 3] | map (x -> x * x | ? + 1)
";
    assert_eq!(run(src, ""), ("7".into(), "[2, 5, 10]".into()));
    // A first parameter may share a name with a top-level binding or a
    // built-in; only function-first built-ins like `memo` take a lambda.
    let src = "
k = 100
g = k v m -> k + v + m
h = first rest -> [first] ++ rest
fib = memo n -> if n < 2 then n else fib (n - 1) + fib (n - 2)
part1 = (g 1 2 3, h 0 [1])
part2 = fib 30
";
    assert_eq!(run(src, ""), ("(6, [0, 1])".into(), "832040".into()));
}

#[test]
fn layout() {
    let src = "
area = s ->
  (w, h) = s
  w * h

total = input
  | lines

  // comments and blank lines between stages are fine
  | map ints
  | map (\\[w, h] -> 0)
part1 = [(2, 3), (4, 5)] | map area | sum
part2 = input |
  lines |
  len
";
    // `\\[` above is not Nog; replace it to make sure parse errors are reported
    let (p1, _) = run(src, "1 2\n3 4\n");
    assert!(p1.starts_with("error"), "{p1}");

    let src = "
area = s ->
  (w, h) = s
  w * h

part1 = [(2, 3), (4, 5)]
  | map area

  // comment
  | sum
part2 = input |
  lines |
  len
";
    assert_eq!(run(src, "a\nb\nc\n"), ("26".into(), "3".into()));

    let src = "
classify = n -> match n
  0 -> \"zero\"
  x if x < 0 ->
    label = \"neg\"
    label ++ \"ative\"
  _ -> \"positive\"
part1 = [0, -5, 3]
| map classify
| join \",\"
part2 = { x = 2; y = 3; x * y }
";
    assert_eq!(run(src, ""), ("zero,negative,positive".into(), "6".into()));
}

#[test]
fn fallback_and_options() {
    assert_eq!(eval("#{1: 2}[5] else 0"), "0");
    assert_eq!(eval("#{1: 2}[1] else 0"), "2");
    assert_eq!(eval("[1, 2][7] else -1"), "-1");
    assert_eq!(eval("3 * #{}[1] else 4"), "12");
    assert_eq!(eval("get 1 #{1: 'a'} else 'z'"), "a");
    assert_eq!(eval("#{1: 'a'} | get 2 | unwrap_or 'z'"), "z");
    assert_eq!(eval("if true then (#{}[1] else 5) else 6"), "5");
    assert!(eval("#{}[1]").starts_with("error"));
    assert_eq!(eval("\"abc\".strip_prefix \"a\""), "Some \"bc\"");
}

#[test]
fn enums_and_patterns() {
    let src = "
enum Dir { N, E, S, W }
enum Shape
  Circle r
  Rect w h
  Moved { dx, dy }

area = match
  Circle r -> 3 * r * r
  Rect w h -> w * h
  Moved { dx: 0, dy } -> dy
  Moved { dx, .. } -> dx

part1 = [Circle 1, Rect 2 3, Moved { dx: 0, dy: 7 }, Moved { dx: 4, dy: 1 }] | map area
part2 = (Dir.all, E.index, N < W, (Moved { dx: 1, dy: 2 }).dy, [2, 5] | map Circle)
";
    assert_eq!(
        run(src, ""),
        ("[3, 6, 7, 4]".into(), "([N, E, S, W], 1, true, 2, [Circle 2, Circle 5])".into())
    );

    let src = "
f = match
  [] -> \"empty\"
  [x] -> \"one\"
  [first, .., last] if first == last -> \"same ends\"
  [_, ..rest] as all -> \"{len all} items, rest {rest}\"
g = match
  0..10 -> \"small\"
  'a'..='z' -> \"letter\"
  1 or 2 -> \"never\"
  { x, .. } -> \"x is {x}\"
  _ -> \"other\"
part1 = [[], [1], [3, 4, 3], [1, 2, 3]] | map f
part2 = [5, 'q', { x: 1, y: 2 }, 99] | map g
";
    assert_eq!(
        run(src, ""),
        (
            r#"["empty", "one", "same ends", "3 items, rest [2, 3]"]"#.into(),
            r#"["small", "letter", "x is 1", "other"]"#.into()
        )
    );

    let src = r#"
part1 = ["move 3 from 1 to 2", "x=10, y=-4", "R12"] | map match
  "move {n:int} from {a:int} to {b:int}" -> n + a + b
  "x={_}, y={y:int}" -> y
  "{d:char}{n:int}" -> n
part2 = "a,b,c" | match { "{x},{rest}" -> (x, rest) }
"#;
    assert_eq!(run(src, ""), ("[6, -4, 12]".into(), r#"("a", "b,c")"#.into()));
}

#[test]
fn operators() {
    assert_eq!(eval("-7 % 3"), "2");
    assert_eq!(eval("-7 / 2"), "-4");
    assert_eq!(eval("(1, 2) + (3, 4) * 2"), "(7, 10)");
    assert_eq!(eval("2 in [1, 2] and 5 not in 1..5"), "true");
    assert_eq!(eval("\"ell\" in \"hello\""), "true");
    assert_eq!(eval("[1] ++ [2] ++ [3]"), "[1, 2, 3]");
    assert_eq!(eval("fold 0 (+) [1, 2, 3]"), "6");
    assert_eq!(eval("(lines >> map int >> sum) \"1\\n2\""), "3");
    assert_eq!(eval("\"x = {1 + 2}, {{braces}}\""), "x = 3, {braces}");
    assert!(eval("9223372036854775807 + 1").contains("overflow"));
    assert_eq!(eval("[3, 1, 2].sort.reverse"), "[3, 2, 1]");
    assert_eq!(eval("\"design\".starts_with \"de\""), "true");
}

#[test]
fn library() {
    assert_eq!(eval("ints \"x=-3, y=4\""), "[-3, 4]");
    assert_eq!(eval("\"a\\n\\nb\\nc\\n\" | paragraphs | map lines"), r#"[["a"], ["b", "c"]]"#);
    assert_eq!(eval("[[1, 2, 3], [4, 5, 6]] | transpose"), "[[1, 4], [2, 5], [3, 6]]");
    assert_eq!(eval("[1, 2, 3, 4] | windows 2 | len"), "3");
    assert_eq!(eval("\"abca\" | counts"), "#{\"a\": 2, \"b\": 1, \"c\": 1}");
    assert_eq!(eval("[1, 2, 3, 4] | group_by (? % 2)"), "#{0: [2, 4], 1: [1, 3]}");
    assert_eq!(eval("[5, 1, 4] | top 2 id"), "[5, 4]");
    assert_eq!(eval("iterate (? * 2) 1 | take 5"), "[1, 2, 4, 8, 16]");
    assert_eq!(eval("iterate (? + 1) 0 | map x -> x * x | filter (? > 10) | first"), "16");
    assert_eq!(eval("cycle [1, 2, 3] | scan 0 (+) | find (? > 10)"), "Some 12");
    assert_eq!(eval("iterate (x -> (x * 3) % 7) 1 | first_dup"), "1");
    assert_eq!(eval("fixpoint (x -> x / 2) 100"), "0");
    assert_eq!(eval("[1, 2, 3] | combinations 2 | len"), "3");
    assert_eq!(eval("[1, 2, 3] | permutations | len"), "6");
    assert_eq!(eval("set [3, 1, 3] | union (set [2]) | to_list"), "[1, 2, 3]");
    assert_eq!(eval("set [1, 2, 3] | diff (set [2])"), "set [1, 3]");
    assert_eq!(eval("#{1: 1} | update 1 (? + 5) | insert 2 0"), "#{1: 6, 2: 0}");
    assert_eq!(eval("bfs 0 (n -> if n < 3 then [n + 1] else [])"), "#{0: 0, 1: 1, 2: 2, 3: 3}");
    assert_eq!(eval("[10, 20, 30] | enumerate | map (i, x) -> i * x | sum"), "80");
    assert_eq!(eval("lcm 4 6 + gcd 12 18 + pow 2 10"), "1042");
    assert_eq!(eval("grid \"ab\\ncd\" | get (1, 0)"), "Some \"c\"");
}

#[test]
fn recursion_and_memo() {
    let src = "
count_down = n acc -> if n == 0 then acc else count_down (n - 1) (acc + 1)
fib = memo n -> if n < 2 then n else fib (n - 1) + fib (n - 2)
part1 = count_down 1000000 0
part2 = fib 90
";
    assert_eq!(run(src, ""), ("1000000".into(), "2880067194370816120".into()));

    let src = "
part1 =
  go = n -> if n == 0 then 0 else 1 + go (n - 1)
  go 10000
part2 = x
x = 5
";
    assert_eq!(run(src, ""), ("10000".into(), "5".into()));
}

#[test]
fn errors_have_positions() {
    let (p1, _) = run("part1 = [1, 2] | map (x -> x + \"a\")", "");
    assert!(p1.starts_with("error: 1:"), "{p1}");
    let (p1, _) = run("part1 = match 5 { 1 -> 2 }", "");
    assert!(p1.contains("no match arm matches 5"), "{p1}");
    let (p1, _) = run("x = 1\nx = 2\npart1 = x", "");
    assert!(p1.contains("defined twice"), "{p1}");
    let (p1, _) = run("part1 = foo", "");
    assert!(p1.contains("unknown name `foo`"), "{p1}");
    let (p1, _) = run("part1 = part1 + 1", "");
    assert!(p1.contains("needs its own value"), "{p1}");
}

/// `read` is relative to the program's folder, a program may define `input`
/// itself, and `set_input` (the runner's command-line file) replaces it.
#[test]
fn read_and_input() {
    std::thread::Builder::new()
        .stack_size(1 << 30)
        .spawn(|| {
            let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("lang/examples");
            let src = "input = read \"inputs/10_passphrases.txt\"\npart1 = input | lines | len";
            let want = std::fs::read_to_string(dir.join("inputs/10_passphrases.txt")).unwrap().lines().count();

            let it = nog::load_in(src, dir.clone()).unwrap();
            assert!(it.defines("input"));
            assert_eq!(it.part("part1").unwrap().unwrap().to_string(), want.to_string());
            assert_eq!(*it.reads.borrow(), ["inputs/10_passphrases.txt"]);

            let it = nog::load_in(src, dir.clone()).unwrap();
            it.set_input("a\nb\n");
            assert_eq!(it.part("part1").unwrap().unwrap().to_string(), "2");
            assert!(it.reads.borrow().is_empty());

            let it = nog::load_in("part1 = read \"no_such_file.txt\"", dir).unwrap();
            let err = match it.part("part1").unwrap() { Err(e) => e.to_string(), Ok(v) => panic!("expected an error, got {v}") };
            assert!(err.contains("could not read"), "{err}");
        })
        .unwrap()
        .join()
        .unwrap();
}

/// Chars are one-letter strings: `'r'` and `"r"` are the same value.
#[test]
fn chars_are_strings() {
    let checks = [
        ("'r' == \"r\"", "true"),
        ("\"roygbv\"[0] == \"r\"", "true"),
        ("chars \"ro\"", "[\"r\", \"o\"]"),
        ("(\"rg\" | split \"\") == chars \"rg\"", "true"),
        ("set ['a', \"a\"] | len", "1"),
        ("#{ 'a': 1 }[\"a\"]", "1"),
        ("[\"b\", 'a', \"ab\"] | sort", "[\"a\", \"ab\", \"b\"]"),
        ("'a' ++ \"bc\" ++ 'd'", "abcd"),
        ("\"r\" in \"roygbv\" and 'r' in \"roygbv\" and \"oy\" in \"roygbv\"", "true"),
        ("\"roygbv\".index_of \"g\"", "Some 3"),
        ("match \"q\" { 'a'..='z' -> 1, _ -> 2 }", "1"),
        ("match \"qq\" { 'a'..='z' -> 1, _ -> 2 }", "2"),
        ("match \"r\" { 'r' -> 1, _ -> 2 }", "1"),
        ("match 'r' { \"{c:char}\" -> c }", "r"),
        ("match \"x\" { [c] -> c, _ -> \"?\" }", "x"),
        ("\"a\" + 1", "b"),
        ("\"c\" - 'a'", "2"),
        ("ord \"a\"", "97"),
        ("digit \"7\" + digit '3'", "10"),
        ("len 'x'", "1"),
        ("\"x\"[0]", "x"),
        ("'x' | map upper", "[\"X\"]"),
        ("\"cab\" | sort_by id", "abc"),
        ("\"a\"..=\"c\"", "[\"a\", \"b\", \"c\"]"),
        ("str ['a']", "[\"a\"]"),
        ("chunks 2 \"asdf\"", "[\"as\", \"df\"]"),
        ("chunks 3 \"asdf\"", "[\"asd\", \"f\"]"),
        ("windows 2 \"asd\"", "[\"as\", \"sd\"]"),
        ("windows 2 \"asd\" | map ([a, b] -> b)", "[\"s\", \"d\"]"),
        ("chunks 2 [1, 2, 3]", "[[1, 2], [3]]"),
        ("pad_right 6 \".\" \"asdf\"", "asdf.."),
        ("pad_left 6 '0' \"42\"", "000042"),
        ("pad_left 2 \".\" \"asdf\"", "asdf"),
        ("\"7\".pad_left 3 \" \"", "  7"),
        ("pad_left 3 \"ab\" \"x\"", "error: 1:9: expected a one-letter string to pad with, got \"ab\""),
    ];
    for (expr, want) in checks {
        assert_eq!(eval(expr), want, "{expr}");
    }
}

#[test]
fn slicing() {
    let checks = [
        (r#""abcdef"[1..3]"#, "bc"),
        (r#""abcdef"[1..=3]"#, "bcd"),
        (r#""abcdef"[2..]"#, "cdef"),
        (r#""abcdef"[..2]"#, "ab"),
        (r#""abcdef"[..]"#, "abcdef"),
        (r#""abcdef"[-2..]"#, "ef"),
        (r#""abcdef"[..-1]"#, "abcde"),
        (r#""abcdef"[..=-1]"#, "abcdef"),
        (r#""abcdef"[0..100]"#, "abcdef"),
        (r#""abcdef"[4..2]"#, ""),
        (r#""abcdef"[-1]"#, "f"),
        (r#""abcdef"[-7] else "?""#, "?"),
        (r#""abcdef"[1 + 1..2 * 2]"#, "cd"),
        (r#""abcdef"[(1..3)]"#, "bc"),
        (r#""é😀x"[-2..]"#, "😀x"),
        ("[1, 2, 3, 4, 5][1..3]", "[2, 3]"),
        ("[1, 2, 3, 4, 5][-1]", "5"),
        ("[1, 2, 3][3] else 0", "0"),
        ("#{ -1: 7 }[-1]", "7"),
        (r#""ab"[1..=]"#, "error: 1:15: `..=` needs an end; use `..` for the rest"),
        (r#""ab"["a"..]"#, "error: 1:14: a slice needs int bounds, got \"a\""),
        ("5[1..]", "error: 1:10: can't slice 5; slicing works on lists and strings"),
    ];
    for (expr, want) in checks {
        assert_eq!(eval(expr), want, "{expr}");
    }
}
