# Advent of Code 2026 — Rust

One folder per day in `src/bin/dayXX/`:

- `main.rs` — the solution
- `input.txt` — your puzzle input
- `example.txt` — the example from the puzzle text

Both `.txt` files are git-ignored. Shared helpers are in `src/lib.rs`.

## Daily workflow

1. Save the puzzle example to `src/bin/dayXX/example.txt` and your input to
   `src/bin/dayXX/input.txt`.
2. Implement `part1` / `part2` in `main.rs` (return `Some(answer)`; `None`
   means unsolved).
3. In `main`, pass the file to run � `"example.txt"` while working it out, then
   `"input.txt"`:

```rust
aoc2026::run(DAY, "example.txt", part1, part2);
```

```
cargo run --bin day01
cargo run --release --bin day01
```

The answer type is `u64` by default — change it to `i64`, `usize`, `String`,
etc. as the puzzle needs.

## Nog

Each day can also be solved in Nog, the small language in [lang/](lang/SPEC.md).
Write `part1` / `part2` in `src/bin/dayXX/solution.nog`, then:

```
cargo run --release --bin nog -- day01 example.txt
cargo run --release --bin nog -- day01            # input.txt
```

`cargo test --test nog` checks the interpreter against the programs in
`lang/examples/`.
