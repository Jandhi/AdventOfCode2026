//! Runs a Nog solution.
//!
//!     cargo run --release --bin nog -- day01 example.txt
//!     cargo run --release --bin nog -- path/to/file.nog input.txt
//!
//! A day name (`day01`, `01`, or `1`) runs `src/bin/dayXX/solution.nog`.
//!
//! Which input it runs on, first match wins:
//! 1. the input file named on the command line;
//! 2. the program's own `input` binding (`input = read "example.txt"`);
//! 3. `input.txt`.
//!
//! Input paths are relative to the `.nog` file's folder.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use aoc2026::nog;

fn usage() -> ExitCode {
    eprintln!("usage: nog <day | file.nog> [input file]   (e.g. `nog day01 example.txt`)");
    ExitCode::from(2)
}

fn resolve(arg: &str) -> Option<(PathBuf, String)> {
    if arg.ends_with(".nog") {
        return Some((PathBuf::from(arg), arg.to_string()));
    }
    let digits = arg.strip_prefix("day").unwrap_or(arg);
    let day: u8 = digits.parse().ok()?;
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("src/bin/day{day:02}/solution.nog"));
    Some((path, format!("Day {day:02}")))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(first) = args.first() else { return usage() };
    let Some((nog_path, label)) = resolve(first) else { return usage() };
    let file = args.get(1).cloned();

    // Deep recursion is normal in Nog programs, so give the interpreter a big stack.
    let worker = std::thread::Builder::new()
        .stack_size(1 << 30)
        .spawn(move || run(&nog_path, &label, file.as_deref()))
        .expect("failed to start interpreter thread");
    worker.join().unwrap_or(ExitCode::FAILURE)
}

fn run(nog_path: &Path, label: &str, file: Option<&str>) -> ExitCode {
    let src = match std::fs::read_to_string(nog_path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("could not read {}: {e}", nog_path.display());
            return ExitCode::FAILURE;
        }
    };
    let dir = nog_path.parent().unwrap_or(Path::new(".")).to_path_buf();
    let fail = |e: nog::Error| {
        eprintln!("{}:{e}", nog_path.display());
        ExitCode::FAILURE
    };
    let interp = match nog::load_in(&src, dir.clone()) {
        Ok(i) => i,
        Err(e) => return fail(e),
    };

    let shown = match file {
        Some(f) => f.to_string(),
        None if interp.defines("input") => {
            if let Some(Err(e)) = interp.part("input") {
                return fail(e);
            }
            let reads = interp.reads.borrow();
            if reads.is_empty() { "input".to_string() } else { reads.join(", ") }
        }
        None => "input.txt".to_string(),
    };
    if !interp.defines("input") || file.is_some() {
        let path = dir.join(&shown);
        match std::fs::read_to_string(&path) {
            Ok(text) => interp.set_input(&text),
            Err(e) => {
                eprintln!("could not read {}: {e}", path.display());
                return ExitCode::FAILURE;
            }
        }
    }
    println!("{label} ({shown})");

    let mut ok = true;
    for (n, name) in [(1, "part1"), (2, "part2")] {
        let start = Instant::now();
        match interp.part(name) {
            None => println!("  Part {n}: not solved yet"),
            Some(Ok(v)) => println!("  Part {n}: {v}  ({:.2?})", start.elapsed()),
            Some(Err(e)) => {
                println!("  Part {n}: error");
                eprintln!("{}:{e}", nog_path.display());
                ok = false;
            }
        }
    }
    if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
