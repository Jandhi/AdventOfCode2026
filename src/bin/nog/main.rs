//! Runs a Nog solution.
//!
//!     cargo run --release --bin nog -- day01 example.txt
//!     cargo run --release --bin nog -- path/to/file.nog input.txt
//!
//! A day name (`day01`, `01`, or `1`) runs `src/bin/dayXX/solution.nog`. The
//! input file is looked up next to the `.nog` file and defaults to
//! `input.txt`.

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
    let file = args.get(1).cloned().unwrap_or_else(|| "input.txt".to_string());
    let input_path = nog_path.parent().unwrap_or(Path::new(".")).join(&file);

    // Deep recursion is normal in Nog programs, so give the interpreter a big stack.
    let worker = std::thread::Builder::new()
        .stack_size(1 << 30)
        .spawn(move || run(&nog_path, &input_path, &label, &file))
        .expect("failed to start interpreter thread");
    worker.join().unwrap_or(ExitCode::FAILURE)
}

fn run(nog_path: &Path, input_path: &Path, label: &str, file: &str) -> ExitCode {
    let src = match std::fs::read_to_string(nog_path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("could not read {}: {e}", nog_path.display());
            return ExitCode::FAILURE;
        }
    };
    let input = match std::fs::read_to_string(input_path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("could not read {}: {e}", input_path.display());
            return ExitCode::FAILURE;
        }
    };
    println!("{label} ({file})");
    let interp = match nog::load(&src, &input) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("{}:{e}", nog_path.display());
            return ExitCode::FAILURE;
        }
    };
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
