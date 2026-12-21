//! Measures generation, to choose the limits recorded in `Limits::CURRENT`.
//!
//! Run in release mode: `cargo run --release -p netwalk-core --example measure`.
//! Pass `quick` for a shorter run. Results go to standard output.

#![allow(
    missing_docs,
    clippy::print_stdout,
    clippy::cast_precision_loss,
    clippy::unwrap_used
)]

use netwalk_core::{
    AttemptError, LevelRules, Limits, ServerPlacement, builtin_levels, generate_attempt,
};
use std::time::Instant;

struct Row {
    name: String,
    rules: LevelRules,
    attempts: u32,
}

fn rows(quick: bool) -> Vec<Row> {
    let mut rows: Vec<Row> = builtin_levels()
        .iter()
        .map(|level| Row {
            name: level.id().to_string(),
            rules: *level.rules(),
            attempts: if quick { 2000 } else { 20_000 },
        })
        .collect();
    for (size, attempts) in [(16, 2000), (20, 1000), (32, 400), (48, 200), (64, 100)] {
        let rules = LevelRules::new(size, size)
            .unwrap()
            .with_wrap(true)
            .with_four_way_tiles(false)
            .with_server(ServerPlacement::Random);
        rows.push(Row {
            name: format!("wrap{size}x{size}"),
            rules,
            attempts: if quick { attempts / 10 + 3 } else { attempts },
        });
    }
    rows
}

fn main() {
    let quick = std::env::args().any(|arg| arg == "quick");
    let steps_to_try: [u64; 5] = [100_000, 1_000_000, 10_000_000, 20_000_000, 100_000_000];
    println!(
        "level, solver_steps, attempts, successes, rate, not_unique, unproven, other, ms_per_attempt, max_ms"
    );
    for row in rows(quick) {
        for &solver_steps in &steps_to_try {
            let limits = Limits {
                solver_steps,
                ..Limits::CURRENT
            };
            let (mut ok, mut multiple, mut unproven, mut other) = (0u32, 0u32, 0u32, 0u32);
            let mut total = 0.0f64;
            let mut worst = 0.0f64;
            for attempt in 0..row.attempts {
                let start = Instant::now();
                let result = generate_attempt(&row.rules, 12345, attempt, &limits);
                let ms = start.elapsed().as_secs_f64() * 1000.0;
                total += ms;
                worst = worst.max(ms);
                match result {
                    Ok(_) => ok += 1,
                    Err(AttemptError::NotUnique) => multiple += 1,
                    Err(AttemptError::UniquenessUnproven) => unproven += 1,
                    Err(_) => other += 1,
                }
            }
            println!(
                "{}, {}, {}, {}, {:.4}, {}, {}, {}, {:.3}, {:.1}",
                row.name,
                solver_steps,
                row.attempts,
                ok,
                f64::from(ok) / f64::from(row.attempts),
                multiple,
                unproven,
                other,
                total / f64::from(row.attempts),
                worst
            );
            if unproven == 0 {
                // A larger limit cannot change anything now.
                break;
            }
        }
    }
}
