// attach: xtask/src/scenarios/test_run.rs
//! FV-396: generated `cargo test` output. The generator knows which target is
//! writing each line, so it states the expected results without the parser.

use super::*;

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

#[test]
fn fv_xtask_results_belong_to_the_running_target() {
    let runs: u64 = if crate::fv::extended() { 20_000 } else { 2_000 };
    for seed in 1..=runs {
        let mut rng = Rng(seed.wrapping_mul(0x2545_F491_4F6C_DD1D));
        let known: Vec<(String, PathBuf)> = (0..1 + rng.below(4))
            .map(|i| {
                (
                    format!("t{i}-{:x}", rng.below(1 << 20)),
                    PathBuf::from(format!("/w/target{i}.rs")),
                )
            })
            .collect();
        let executables: HashMap<String, PathBuf> = known.iter().cloned().collect();
        // Few names, so that targets share them and results repeat.
        let names = ["a", "tests::a", "m::n::b", "c_d"];

        let mut lines: Vec<(String, Option<Option<Outcome>>)> = Vec::new();
        let mut running: Option<usize> = None;
        let mut expected: HashMap<TestKey, Outcome> = HashMap::new();
        let mut parser = OutputParser::new(&executables);
        for _ in 0..rng.below(40) {
            let line;
            // The event the progress line must get for this line.
            let event;
            match rng.below(8) {
                0 | 1 => {
                    let target = rng.below(known.len());
                    let stem = &known[target].0;
                    let (name, path) = match rng.below(3) {
                        0 => ("unittests src/lib.rs", format!("target/debug/deps/{stem}")),
                        1 => (
                            "tests\\relay.rs",
                            format!("target\\debug\\deps\\{stem}.exe"),
                        ),
                        _ => (
                            "tests/relay.rs",
                            format!("/tmp/build dir/debug/deps/{stem}"),
                        ),
                    };
                    let indent = ["     ", "", "\t"][rng.below(3)];
                    line = format!("{indent}Running {name} ({path})");
                    running = Some(target);
                    event = Event::Target(Some(name.trim_start_matches("unittests ")));
                }
                2 => {
                    // A target that was not built here; its stem may resemble a known one.
                    running = None;
                    if rng.below(4) == 0 {
                        // No executable path at all.
                        line = "     Running custom harness".to_owned();
                        event = Event::Target(None);
                    } else {
                        let stem = if rng.below(2) == 0 {
                            "unknown-9999".to_owned()
                        } else {
                            format!("{}0", known[rng.below(known.len())].0)
                        };
                        line = format!("     Running tests/other.rs (target/debug/deps/{stem})");
                        event = Event::Target(Some("tests/other.rs"));
                    }
                }
                3 => {
                    line = format!("   Doc-tests crate{}", rng.below(3));
                    running = None;
                    event = Event::Target(None);
                }
                4 => {
                    line = [
                        "",
                        "running 3 tests",
                        "test result: ok. 3 passed; 0 failed; 0 ignored",
                        "    test a ... FAILED",
                        "failures:",
                        "---- tests::a stdout ----",
                        "test a ... bench: 1 ns/iter",
                        "warning: unused variable",
                    ][rng.below(8)]
                    .to_owned();
                    event = Event::Other;
                }
                _ => {
                    let name = names[rng.below(names.len())];
                    let suffix = if rng.below(4) == 0 {
                        " - should panic"
                    } else {
                        ""
                    };
                    let (word, outcome) = [
                        ("ok", Outcome::Passed),
                        ("FAILED", Outcome::Failed),
                        ("ignored", Outcome::Ignored),
                        ("ignored, needs UltraVNC", Outcome::Ignored),
                    ][rng.below(4)];
                    // Documentation tests name their source file and line.
                    let shown = if running.is_none() && rng.below(2) == 0 {
                        "src/lib.rs - f (line 3)"
                    } else {
                        name
                    };
                    line = format!("test {shown}{suffix} ... {word}");
                    event = match running {
                        Some(target) => {
                            expected.insert((known[target].1.clone(), shown.to_owned()), outcome);
                            Event::Result(outcome)
                        }
                        None => Event::Other,
                    };
                }
            }
            let got = parser.feed(&line);
            assert_eq!(got, event, "seed {seed}: {line:?} after {lines:?}");
            lines.push((line, None));
        }
        assert_eq!(parser.outcomes, expected, "seed {seed}: {lines:?}");

        // A result counts for a source file only when its target was compiled from it.
        let file = PathBuf::from("/w/shared.rs");
        let sources: HashMap<PathBuf, HashSet<PathBuf>> = known
            .iter()
            .filter_map(|(_, src)| {
                let files = match rng.below(3) {
                    0 => return None,
                    1 => HashSet::from([src.clone()]),
                    _ => HashSet::from([src.clone(), file.clone()]),
                };
                Some((src.clone(), files))
            })
            .collect();
        let run = TestRun {
            outcomes: parser.outcomes,
            sources: sources.clone(),
            success: true,
        };
        for (_, src) in &known {
            for name in names {
                let key = (src.clone(), name.to_owned());
                let compiled = sources.get(src).is_some_and(|files| files.contains(&file));
                let want = expected.get(&key).copied().filter(|_| compiled);
                assert_eq!(run.outcome(&key, &file), want, "seed {seed}: {key:?}");
            }
        }
        crate::fv::hit("396");
    }
}
