use std::{collections::HashMap, println};
use itertools::Itertools;


const DAY: u8 = 1;

fn part1(input: &str) -> Option<u64> {
    Some(input
        .lines()
        .map(|s| s.parse::<u64>().expect("Not an integer"))
        .counts()
        .iter()
        .sorted_by_key(|(_, count)| **count)
        .map(|(item, _)| *item)
        .rev()
        .take(3)
        .product())
}

fn part2(input: &str) -> Option<u64> {
    Some(input
        .lines()
        .map(|s| s.parse::<u64>().expect("Not an integer"))
        .counts()
        .iter()
        .sorted_by_key(|(_, count)| **count)
        .map(|(item, _)| *item)
        .take(3)
        .product())
}

fn main() {
    aoc2026::run(DAY, "input.txt", part1, part2);
    // aoc2026::run(DAY, "input.txt", part1, part2);
}
