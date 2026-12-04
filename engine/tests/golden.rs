// SPDX-License-Identifier: AGPL-3.0-or-later
mod corpus_data;

use goviet_core::Composer;

#[test]
fn golden_process_pairs() {
    // These pairs are exercised by dedicated option tests in `behavior.rs`;
    // the generated corpus records them under non-default option settings.
    const OPTION_CASES: &[(&str, &str)] = &[
        ("test", "test"),
        ("w", "w"),
        ("wa", "wa"),
        ("win", "win"),
        ("www", "www"),
        ("hóa", "hoas"),
        ("hòe", "hoef"),
        ("thủy", "thuyr"),
        ("thúy", "thuys"),
    ];
    let engine = Composer::new();
    let mut failures = Vec::new();
    let mut ran = 0usize;
    for &(expected, raw) in corpus_data::PROCESS_CASES {
        if OPTION_CASES.contains(&(expected, raw)) {
            continue;
        }
        ran += 1;
        let actual = engine.process(raw);
        if actual != expected {
            failures.push(format!("raw={raw:?} expected={expected:?} actual={actual:?}"));
        }
    }
    assert!(
        failures.is_empty(),
        "{} / {ran} golden cases failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
