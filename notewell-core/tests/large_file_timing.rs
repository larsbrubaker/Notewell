//! A wall-clock check that a large source file stays responsive in the real editor (ignored by
//! default, since it times rather than asserts): a generated 100k-line `.rs` opened through the
//! headless harness (`common/mod.rs`), timed to its first frame, per keystroke and frame at the
//! top and at the end of the file, and across the rebuild a zoom step makes. The counted
//! regression tests for the same paths live in agg-gui's `text_area` tests.
//!
//! `cargo test -p notewell-core --release --test large_file_timing -- --ignored --nocapture`
//! (`NOTEWELL_BENCH_LINES=n` changes the size).

mod common;

use std::time::Instant;

use agg_gui::{Key, Modifiers};
use common::{command, Harness, DESKTOP};
use notewell_core::samples::demo_platform;
use notewell_core::Workspace;

/// `lines` lines of Rust-like code, with a block comment now and then.
fn document(lines: usize) -> String {
    let mut s = String::with_capacity(lines * 48);
    for i in 0..lines {
        match i % 37 {
            0 => s.push_str("/* a block comment that\n"),
            1 => s.push_str("   ends on the next line */\n"),
            _ => s.push_str(&format!(
                "    let value_{i} = compute(\"text {i}\", {i}) + other_{i}; // note\n"
            )),
        }
    }
    s
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

fn key(h: &mut Harness, k: Key, mods: Modifiers) {
    h.app.on_key_down(k.clone(), mods);
    h.app.on_key_up(k, mods);
}

#[test]
#[ignore]
fn a_large_file_opens_and_types_quickly() {
    let lines: usize = std::env::var("NOTEWELL_BENCH_LINES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(100_000);
    let path = "/bench/large.rs";
    let platform = demo_platform().with_file(path, document(lines));
    let mut h = Harness::with_workspace(DESKTOP, platform, Some(Workspace::new()));

    let t = Instant::now();
    h.state.open_paths(&[path.into()]);
    h.frame();
    let open = ms(t);
    h.settle();

    let reps = 20;
    // The whole app's frame with nothing changed: the harness's paint and
    // pixel copy at 1280 × 800, the floor under every other number.
    let t = Instant::now();
    for _ in 0..reps {
        h.frame();
    }
    let idle = ms(t) / reps as f64;
    let t = Instant::now();
    for _ in 0..reps {
        key(&mut h, Key::Char('x'), Modifiers::default());
        h.frame();
    }
    let key_top = ms(t) / reps as f64;

    key(&mut h, Key::End, command(false));
    h.settle();
    let t = Instant::now();
    for _ in 0..reps {
        key(&mut h, Key::Char('x'), Modifiers::default());
        h.frame();
    }
    let key_end = ms(t) / reps as f64;

    let t = Instant::now();
    h.command_key(Key::Char('='), false);
    h.frame();
    let rebuild = ms(t);

    eprintln!(
        "{lines} lines: open + first frame {open:.0} ms, idle frame {idle:.1} ms, key + frame {key_top:.1} ms (top), \
         {key_end:.1} ms (end), zoom rebuild at the end + frame {rebuild:.1} ms"
    );
}
