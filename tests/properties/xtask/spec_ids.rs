// attach: xtask/src/scenarios/spec.rs
//! FV-398: generated Markdown built from blocks whose meaning is known when they
//! are written: headings, table rows, indented code, and fenced code.

use super::*;

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }
}

#[derive(Default)]
struct Doc {
    lines: Vec<String>,
    accepting: bool,
    found: bool,
    ids: Vec<String>,
    duplicates: Vec<(usize, String)>,
}

fn indent(rng: &mut Rng) -> &'static str {
    ["", "", " ", "  ", "   "][rng.below(5)]
}

/// Few numbers, so that duplicates happen.
fn id(rng: &mut Rng) -> String {
    format!(
        "{}-{:03}",
        rng.pick(&["RLY", "WS", "A1", "DASH"]),
        rng.below(8)
    )
}

/// Text that would add an ID or change the section if it were not code.
fn example_line(rng: &mut Rng) -> String {
    match rng.below(4) {
        0 => format!("| {} | example |", id(rng)),
        1 => "## 7. 수용 테스트".to_owned(),
        2 => "## 8. 다른 절".to_owned(),
        _ => format!("{} | example without leading bar", id(rng)),
    }
}

impl Doc {
    fn heading(&mut self, rng: &mut Rng) {
        let lead = indent(rng);
        match rng.below(6) {
            0 | 1 => {
                let title = rng.pick(&["7. 수용 테스트", "수용 테스트", "9. 수용 테스트 (자동)"]);
                self.lines.push(format!("{lead}## {title}"));
                self.accepting = true;
                self.found = true;
            }
            2 | 3 => {
                let title = rng.pick(&["4. 상태", "8. 미결정 사항", "1. 목적"]);
                self.lines.push(format!("{lead}## {title}"));
                self.accepting = false;
            }
            // A lower level heading stays in its section.
            _ => {
                let title = rng.pick(&["7.1 보충", "수용 테스트 참고", "4.2 값"]);
                self.lines.push(format!("{lead}### {title}"));
            }
        }
    }

    fn row(&mut self, rng: &mut Rng) {
        let id = id(rng);
        let lead = indent(rng);
        let bar = rng.pick(&["| ", "|", ""]);
        let cell = if rng.below(3) == 0 {
            format!("`{id}`")
        } else {
            id.clone()
        };
        self.lines.push(format!("{lead}{bar}{cell} | 기대 결과 |"));
        if self.accepting {
            if self.ids.contains(&id) {
                self.duplicates.push((self.lines.len(), id));
            } else {
                self.ids.push(id);
            }
        }
    }

    /// Lines that never name a scenario.
    fn other(&mut self, rng: &mut Rng) {
        let line = match rng.below(9) {
            0 => format!("| 화면 | {} |", id(rng)),
            1 => "| 시나리오 ID | 기대 결과 |".to_owned(),
            2 => "| --- | --- |".to_owned(),
            3 => "| RLY-TBD-001 | 미정 |".to_owned(),
            4 => format!("| {} 참고 | 설명 |", id(rng)),
            5 => format!("본문에서 {}를 말한다.", id(rng)),
            6 => String::new(),
            // Four or more spaces make a code block.
            7 => {
                self.lines.push(String::new());
                format!("{}{}", rng.pick(&["    ", "      "]), example_line(rng))
            }
            _ => "``두 개짜리`` 코드는 fence가 아니다".to_owned(),
        };
        self.lines.push(line);
    }

    /// A fenced block. Returns false when it stays open to the end of the file.
    fn fence(&mut self, rng: &mut Rng) -> bool {
        let (mark, other) = if rng.below(2) == 0 {
            ('`', '~')
        } else {
            ('~', '`')
        };
        let length = 3 + rng.below(3);
        let run = |c: char, n: usize| std::iter::repeat_n(c, n).collect::<String>();
        let info = rng.pick(&["", "", "markdown", " text"]);
        self.lines
            .push(format!("{}{}{info}", indent(rng), run(mark, length)));
        for _ in 0..rng.below(6) {
            let line = match rng.below(6) {
                // Too short to close.
                0 => run(mark, 1 + rng.below(length - 1)),
                // The other fence character never closes.
                1 => run(other, 3 + rng.below(4)),
                // A closing fence has no info string.
                2 => format!("{}rust", run(mark, length + rng.below(2))),
                // Indented four spaces it is content.
                3 => format!("    {}", run(mark, length)),
                _ => example_line(rng),
            };
            self.lines.push(line);
        }
        if rng.below(8) == 0 {
            return false;
        }
        let trailing = rng.pick(&["", "", "   "]);
        self.lines.push(format!(
            "{}{}{trailing}",
            indent(rng),
            run(mark, length + rng.below(3))
        ));
        true
    }
}

#[test]
fn fv_xtask_scenario_ids_come_only_from_acceptance_tables() {
    let runs: u64 = if crate::fv::extended() { 40_000 } else { 4_000 };
    for seed in 1..=runs {
        let mut rng = Rng(seed.wrapping_mul(0x2545_F491_4F6C_DD1D));
        let mut doc = Doc::default();
        for _ in 0..rng.below(20) {
            match rng.below(8) {
                0 | 1 => doc.heading(&mut rng),
                2..=4 => doc.row(&mut rng),
                5 | 6 => doc.other(&mut rng),
                _ => {
                    if !doc.fence(&mut rng) {
                        break;
                    }
                }
            }
        }
        let newline = if seed % 7 == 0 { "\r\n" } else { "\n" };
        let text = doc.lines.join(newline);
        let (ids, problems) = parse(&text);
        assert_eq!(ids, doc.ids, "seed {seed}:\n{text}");
        let missing = if !doc.found {
            Some("절이 없다")
        } else {
            doc.ids.is_empty().then_some("시나리오가 없다")
        };
        assert_eq!(
            problems.len(),
            doc.duplicates.len() + usize::from(missing.is_some()),
            "seed {seed}: {problems:?}\n{text}"
        );
        for (problem, (line, id)) in problems.iter().zip(&doc.duplicates) {
            assert!(
                problem.starts_with(&format!("{line}행:")) && problem.contains(id.as_str()),
                "seed {seed}: {problem}\n{text}"
            );
        }
        if let Some(missing) = missing {
            assert!(
                problems.last().is_some_and(|p| p.contains(missing)),
                "seed {seed}: {problems:?}\n{text}"
            );
        }
        crate::fv::hit("398");
    }
}
