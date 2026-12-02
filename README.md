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
3. In `main`, pass the file to run — `"example.txt"` while working it out, then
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

### VS Code

`tools/vscode-nog/` is a small extension: syntax highlighting, 2-space
indentation, and run commands for `.nog` files. Install it once (it links the
folder into `~/.vscode/extensions`), then reload the window:

```
powershell -ExecutionPolicy Bypass -File tools\vscode-nog\install.ps1
```

In a `.nog` file:

- **F5** or the run button (top right): run with `example.txt` (for
  `lang/examples/`, `inputs/<name>.txt`)
- **Ctrl+F5**: run with `input.txt`
- **Nog: Run with input file...** (command palette or the run button's
  dropdown): pick a `.txt` file

Each run is a VS Code task, so parse and runtime errors show up in the Problems
panel and as squiggles.
