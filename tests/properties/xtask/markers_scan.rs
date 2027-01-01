// attach: xtask/src/scenarios/markers.rs
//! FV-397: generated Rust sources. The generator records which marker lines sit
//! on a test function; every other marker line must be reported.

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
struct Source {
    text: String,
    lines: usize,
    ids: usize,
    modules: Vec<String>,
    tests: Vec<MarkedTest>,
    /// (line, reason) of every marker that must be reported.
    bad: Vec<(usize, &'static str)>,
}

/// A marker line that was written and not yet given to an item.
struct Written {
    line: usize,
    /// `None` when the line is malformed.
    parsed: Option<(String, String, bool)>,
}

impl Source {
    fn line(&mut self, text: &str) {
        for part in text.split('\n') {
            self.lines += 1;
            self.text.push_str(part);
            self.text.push('\n');
        }
    }

    /// Writes 0..3 marker lines with ordinary doc lines between them.
    fn markers(&mut self, rng: &mut Rng) -> Vec<Written> {
        let mut written = Vec::new();
        for _ in 0..rng.below(3) {
            if rng.below(3) == 0 {
                self.line(rng.pick(&["/// Does one thing.", "// spec: a.md:ZZ-1", "/// "]));
            }
            self.ids += 1;
            let n = self.ids;
            let (spec, prefix) = [
                ("relay.md", "RLY"),
                ("auth/login-screen.md", "SCN"),
                ("a_b.c.md", "A1"),
            ][rng.below(3)];
            let id = format!("{prefix}-{n}");
            let partial = rng.below(3) == 0;
            let tail = if partial { " partial" } else { "" };
            let parsed;
            let text = if rng.below(4) == 0 {
                parsed = None;
                match rng.below(9) {
                    0 => format!("/// spec: {spec} {id}"),
                    1 => format!("/// spec: {spec}:rly-{n}"),
                    2 => format!("/// spec: relay:{id}"),
                    3 => format!("/// spec: {spec}:{id} partly"),
                    4 => format!("/// spec: {spec}:{id} partial extra"),
                    5 => format!("/// spec: ../{spec}:{id}"),
                    6 => format!("/// spec: {spec}:{id}, {spec}:{id}"),
                    7 => format!("/// spec: {spec}:RLY-TBD-{n}"),
                    _ => "/// spec:".to_owned(),
                }
            } else {
                parsed = Some((spec.to_owned(), id.clone(), partial));
                if rng.below(3) == 0 {
                    format!("///spec:{spec}:{id}{tail}  ")
                } else {
                    format!("/// spec: {spec}:{id}{tail}")
                }
            };
            self.line(&text);
            written.push(Written {
                line: self.lines,
                parsed,
            });
        }
        written
    }

    fn report(&mut self, written: Vec<Written>) {
        for marker in written {
            let reason = if marker.parsed.is_some() {
                NOT_ON_TEST
            } else {
                MALFORMED
            };
            self.bad.push((marker.line, reason));
        }
    }

    fn noise(&mut self, rng: &mut Rng) {
        self.line(rng.pick(&[
            r#"const A: &str = "fn t() { /// spec: a.md:ZZ-2 }";"#,
            r##"const B: &str = r#"#[test] } "quoted" {"#;"##,
            "const C: char = '{';",
            r"const D: char = '\'';",
            r#"const E: &[u8] = b"}\"{";"#,
            "const F: u8 = b'}';",
            "/* { fn x() /* nested } */ #[test] */",
            "//// spec: a.md:ZZ-3",
            "// #[test] fn commented() {",
            "static G: [u8; 2] = [0; 2];",
            "fn h<'a>(x: &'a str) -> &'a str { x }",
            "const I: &str = \"line one {\n/// spec: a.md:ZZ-4\n}\";",
            "const J: char = '\\u{7D}';",
            "use std::fmt::{self, Write};",
            "#![allow(dead_code)]",
            "const 값: &str = \"한글 } { 문자열\";",
            "fn l() { 'outer: loop { break 'outer; } }",
        ]));
    }

    fn item(&mut self, rng: &mut Rng, depth: usize) {
        match rng.below(if depth < 3 { 7 } else { 6 }) {
            0 | 1 => self.test_fn(rng),
            2 => {
                let written = self.markers(rng);
                if rng.below(2) == 0 {
                    self.line(rng.pick(&["#[cfg(test)]", "#[inline]", "#[allow(dead_code)]"]));
                }
                self.ids += 1;
                let n = self.ids;
                let vis = rng.pick(&["", "pub ", "pub(crate) ", "async ", "const "]);
                self.line(&format!("{vis}fn helper{n}() {{}}"));
                self.report(written);
            }
            3 => {
                let written = self.markers(rng);
                let item = rng.pick(&[
                    "struct S;",
                    "struct S { field: u8 }",
                    "const K: u8 = 1;",
                    "type T = fn(u8) -> u8;",
                    "enum E { V }",
                    "impl S {}",
                    "use a::b;",
                    "mod elsewhere;",
                    "trait Q { fn q(&self); }",
                    "impl S { fn method(&self) {} }",
                    "fn generic<T>() where T: Send {}",
                    "extern \"C\" fn foreign() {}",
                ]);
                self.line(item);
                self.report(written);
            }
            // Markers on a field: the block ends before any function.
            4 => {
                self.line("struct Last {");
                let written = self.markers(rng);
                self.line("#[allow(unused)] last: u8 }");
                self.report(written);
            }
            5 => self.noise(rng),
            _ => {
                let written = self.markers(rng);
                if rng.below(2) == 0 {
                    self.line("#[cfg(test)]");
                }
                self.ids += 1;
                let name = format!("{}{}", rng.pick(&["m", "모듈_"]), self.ids);
                self.line(&format!("mod {name} {{"));
                self.report(written);
                self.modules.push(name);
                for _ in 0..rng.below(4) {
                    self.item(rng, depth + 1);
                }
                let last = self.markers(rng);
                self.report(last);
                self.modules.pop();
                self.line("}");
            }
        }
    }

    fn test_fn(&mut self, rng: &mut Rng) {
        let before = self.markers(rng);
        let extra = |source: &mut Self, rng: &mut Rng| {
            if rng.below(3) == 0 {
                source.line(rng.pick(&[
                    r#"#[ignore = "needs ] { UltraVNC"]"#,
                    r#"#[should_panic(expected = "]} fn")]"#,
                    "#[cfg(any(unix, windows))]",
                ]));
            }
        };
        extra(self, rng);
        self.line(rng.pick(&[
            "#[test]",
            "#[tokio::test]",
            r#"#[tokio::test(flavor = "multi_thread", worker_threads = 2)]"#,
            "#[ tokio :: test ]",
        ]));
        extra(self, rng);
        let after = if rng.below(4) == 0 {
            self.markers(rng)
        } else {
            Vec::new()
        };
        self.ids += 1;
        let name = format!("{}_{}", rng.pick(&["case", "검사", "_private"]), self.ids);
        let head = rng.pick(&["", "async ", "pub ", "pub(crate) async "]);
        // A marker on a statement of the body is not on a test function.
        self.line(&format!("{head}fn {name}() {{"));
        let inside = if rng.below(4) == 0 {
            let inside = self.markers(rng);
            self.line("let _x = 1;");
            inside
        } else {
            Vec::new()
        };
        self.line("}");
        let mut markers = Vec::new();
        for written in before.into_iter().chain(after) {
            match written.parsed {
                Some((spec, id, partial)) => markers.push(Marker {
                    line: written.line,
                    spec,
                    id,
                    partial,
                }),
                None => self.bad.push((written.line, MALFORMED)),
            }
        }
        if !markers.is_empty() {
            self.tests.push(MarkedTest {
                modules: self.modules.clone(),
                name,
                markers,
            });
        }
        self.report(inside);
    }
}

#[test]
fn fv_xtask_markers_attach_only_to_tests_and_none_is_dropped() {
    let runs: u64 = if crate::fv::extended() { 30_000 } else { 3_000 };
    for seed in 1..=runs {
        let mut rng = Rng(seed.wrapping_mul(0x2545_F491_4F6C_DD1D));
        let mut source = Source::default();
        for _ in 0..1 + rng.below(8) {
            source.item(&mut rng, 0);
        }
        // Markers at the end of the file.
        let last = source.markers(&mut rng);
        source.report(last);
        let text = if seed % 5 == 0 {
            source.text.replace('\n', "\r\n")
        } else {
            source.text.clone()
        };
        let scan = scan(&text);
        assert_eq!(scan.tests, source.tests, "seed {seed}:\n{text}");
        let mut reported: Vec<(usize, &str)> =
            scan.bad.iter().map(|bad| (bad.line, bad.reason)).collect();
        reported.sort_unstable();
        source.bad.sort_unstable();
        assert_eq!(reported, source.bad, "seed {seed}:\n{text}");
        crate::fv::hit("397");
    }
}
