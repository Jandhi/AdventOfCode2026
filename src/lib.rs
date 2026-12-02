//! Shared helpers for Advent of Code 2026.

pub mod nog;

use std::fmt::Display;
use std::path::PathBuf;
use std::time::Instant;

/// Reads `file` (e.g. `"input.txt"` or `"example.txt"`) from `src/bin/dayXX/`,
/// runs both parts, and prints answers with timings.
pub fn run<A: Display, B: Display>(
    day: u8,
    file: &str,
    part1: impl Fn(&str) -> Option<A>,
    part2: impl Fn(&str) -> Option<B>,
) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join(format!("src/bin/day{day:02}"))
        .join(file);
    let input = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("could not read {}: {e}", path.display()));
    println!("Day {day:02} ({file})");
    report(1, || part1(&input));
    report(2, || part2(&input));
}

fn report<T: Display>(part: u8, f: impl FnOnce() -> Option<T>) {
    let start = Instant::now();
    let result = f();
    let elapsed = start.elapsed();
    match result {
        Some(answer) => println!("  Part {part}: {answer}  ({elapsed:.2?})"),
        None => println!("  Part {part}: not solved yet"),
    }
}
