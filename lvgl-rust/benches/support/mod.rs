//! What the overhead benchmarks share: the access token, the timing of a
//! safe path against its raw equivalent (median and minimum of `SAMPLES`
//! samples, the two paths alternating) and the cells of the Markdown
//! tables. `overhead.rs` and `overhead_adapter.rs` each use a part of it.

#![allow(dead_code)]

use lvgl_rust::{Lvgl, LvglAccess, Session};
use std::time::Instant;

pub const SAMPLES: usize = 21;

/// The access token. `main` makes the only value, and the benchmark is
/// single-threaded.
pub struct Token;
// SAFETY: one value, on one thread, borrowed for each session in turn.
unsafe impl LvglAccess for Token {}

#[derive(Clone, Copy)]
pub struct Stats {
    pub median: f64,
    pub min: f64,
}

/// The mean time per iteration of `batch(token, iterations)`.
pub fn sample(token: &mut Token, iterations: u32, batch: &mut impl FnMut(&mut Token, u32)) -> f64 {
    let start = Instant::now();
    batch(token, iterations);
    start.elapsed().as_nanos() as f64 / f64::from(iterations)
}

pub fn stats(mut samples: [f64; SAMPLES]) -> Stats {
    samples.sort_by(f64::total_cmp);
    Stats {
        median: samples[SAMPLES / 2],
        min: samples[0],
    }
}

/// Times the safe path alone (its raw equivalent does nothing): a
/// warm-up batch, then `SAMPLES`.
pub fn alone(
    token: &mut Token,
    iterations: u32,
    mut safe: impl FnMut(&mut Token, u32),
) -> (Stats, Option<Stats>) {
    safe(token, iterations);
    let samples = core::array::from_fn(|_| sample(token, iterations, &mut safe));
    (stats(samples), None)
}

/// Times the safe path and its raw equivalent, alternating samples so
/// that both see the same machine load.
pub fn pair(
    token: &mut Token,
    iterations: u32,
    mut safe: impl FnMut(&mut Token, u32),
    mut raw: impl FnMut(&mut Token, u32),
) -> (Stats, Option<Stats>) {
    safe(token, iterations);
    raw(token, iterations);
    let mut safe_samples = [0f64; SAMPLES];
    let mut raw_samples = [0f64; SAMPLES];
    for (s, r) in safe_samples.iter_mut().zip(&mut raw_samples) {
        *s = sample(token, iterations, &mut safe);
        *r = sample(token, iterations, &mut raw);
    }
    (stats(safe_samples), Some(stats(raw_samples)))
}

pub fn enter(token: &mut Token) -> Session<'_> {
    Lvgl::enter(token).expect("enter")
}

pub fn cell(stats: Option<Stats>) -> String {
    match stats {
        Some(s) => format!("{:.1} (min {:.1})", s.median, s.min),
        None => "0".into(),
    }
}

/// Table cells: closures' bars would end the cell.
pub fn escape(text: &str) -> String {
    text.replace('|', "\\|")
}
