# Nog examples

Sample problems in the style of Advent of Code, written to try out the spec in
[../SPEC.md](../SPEC.md). Each file starts with a comment describing the problem.

| File | Shows |
|---|---|
| [01_two_columns.nog](01_two_columns.nog) | `transpose`, destructuring bindings, `get` + `unwrap_or` |
| [02_steady_reports.nog](02_steady_reports.nog) | `windows`, `in` with ranges, method syntax (`steps.all`) |
| [03_snowdrifts.nog](03_snowdrifts.nog) | `grid`, `positions`, `not in`, `components` |
| [04_register_machine.nog](04_register_machine.nog) | enums, string patterns, guards, `else` fallback |
| [05_towel_designs.nog](05_towel_designs.nog) | `memo`, `strip_prefix`, `filter_map`, column-0 pipes |
| [06_game_of_life.nog](06_game_of_life.nog) | `counts`, filtering a map, `iterate` |
| [07_cheapest_path.nog](07_cheapest_path.nog) | `map_values`, `dijkstra` |
| [08_fresh_ranges.nog](08_fresh_ranges.nog) | string patterns as lambda parameters, `[..init, last]` |
| [09_bracket_checker.nog](09_bracket_checker.nog) | list spread, pins, nested `match`, `median` |
| [10_passphrases.nog](10_passphrases.nog) | composition with `>>` |
| [11_taxicab_walk.nog](11_taxicab_walk.nog) | enum rotation with `match`, `scan`, tuple arithmetic |

Sample inputs are in [inputs/](inputs/); `cargo test --test nog` runs every
example on them and checks the answers.
