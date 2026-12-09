# Advent of Code 2026 — in Nog

The puzzles are solved in Nog, a small language for Advent of Code. The
interpreter is written in Rust (`src/nog/`, run by `src/bin/nog/`). New to
Nog? Start with the [guide](lang/GUIDE.md); the [spec](lang/SPEC.md) has the
precise rules.

One folder per day in `src/bin/dayXX/`:

- `solution.nog` — the solution
- `input.txt` — your puzzle input
- `example.txt` — the example from the puzzle text

Both `.txt` files are git-ignored, because Advent of Code asks that puzzle
inputs not be shared.

## Daily workflow

1. Save the puzzle example to `src/bin/dayXX/example.txt` and your input to
   `src/bin/dayXX/input.txt`.
2. Write `part1` / `part2` in `src/bin/dayXX/solution.nog`. The file picks its
   input at the top; switch the comment when you're ready for the real thing:

   ```
   input = read "example.txt"
   // input = read "input.txt"
   ```

3. Run it, with F5 in VS Code (below) or from a terminal:

   ```
   cargo run --release --bin nog -- day01               # whatever the file reads
   cargo run --release --bin nog -- day01 input.txt     # override for one run
   ```

An input file named on the command line wins over the file's own `input`;
with neither, the runner uses `input.txt`.

`cargo test --test nog` checks the interpreter, including against the programs
in `lang/examples/`.

## VS Code

`tools/vscode-nog/` is a small extension: syntax highlighting, 2-space
indentation, and run commands for `.nog` files. Install it once (it links the
folder into `~/.vscode/extensions`), then reload the window:

```
powershell -ExecutionPolicy Bypass -File tools\vscode-nog\install.ps1
```

In a `.nog` file:

- **F5** or the ▶ button (top right): run on whatever the file's `input`
  reads
- **Shift+F5**: run with `example.txt` (for `lang/examples/`,
  `inputs/<name>.txt`)
- **Ctrl+F5**: run with `input.txt`
- **Nog: Run with input file...** (command palette or the run button's
  dropdown): pick a `.txt` file

Each run is a VS Code task, so parse and runtime errors show up in the Problems
panel and as squiggles.
