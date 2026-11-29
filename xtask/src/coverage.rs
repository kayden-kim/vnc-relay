//! `cargo xtask coverage`: line coverage of the full test run, with the
//! scenario report of the same run (docs/how-to/measure-coverage.md).

use std::ffi::OsString;
use std::io::Write;
use std::path::Path;
use std::process::Output;

use serde_json::Value;

use crate::Error;
use crate::cargo::{self, Workspace};
use crate::progress::StatusLine;
use crate::scenarios;

/// The pinned tool. This command reads its `show-env --sh` output and its JSON summary.
const TOOL_VERSION: &str = "cargo-llvm-cov 0.9.2";

/// Instrumented builds go under the Cargo target directory, apart from the
/// normal build, so neither build replaces the other.
const TARGET_SUBDIR: &str = "llvm-cov-target";

/// LLVM continuous mode keeps the counters in the profile file while the
/// process runs, so a relay that a test kills still leaves its counts. ELF
/// and COFF need the counters relocated at run time for this mode.
const CONTINUOUS_RUSTFLAG: &str = "-Cllvm-args=-runtime-counter-relocation";
const PROFILE_SUFFIX: &str = ".profraw";
const CONTINUOUS_SUFFIX: &str = "%c.profraw";

/// The development tool and the shared test helpers are not product code.
/// `cargo llvm-cov report` keeps only the packages given with `-p`, and it
/// already leaves out `tests/` directories and Cargo registry sources.
const EXCLUDED_PACKAGES: [&str; 2] = ["xtask", "vnc-relay-testkit"];

/// Reports go to `.work/reports/coverage/<OS>/` in the repository root. The
/// two OS runs can share one working tree, so each keeps its own directory.
const REPORT_DIRS: [&str; 3] = [".work", "reports", "coverage"];
const SUMMARY_FILE: &str = "summary.json";

pub fn run(status: &StatusLine) -> Result<bool, Error> {
    let workspace = cargo::metadata()?;
    check_tool()?;
    let env = environment(&workspace)?;
    llvm_cov(&workspace, &env, &["clean", "--workspace"])?;
    let passed = scenarios::run(false, status, &env)?;

    let dir = REPORT_DIRS
        .iter()
        .fold(workspace.root.clone(), |dir, part| dir.join(part))
        .join(std::env::consts::OS);
    if dir.exists() {
        std::fs::remove_dir_all(&dir)?;
    }
    std::fs::create_dir_all(&dir)?;
    let summary_path = dir.join(SUMMARY_FILE);
    let mut summary_args = vec![
        OsString::from("report"),
        "--json".into(),
        "--summary-only".into(),
        "--output-path".into(),
    ];
    summary_args.push(summary_path.clone().into_os_string());
    summary_args.extend(product_packages(&workspace));
    llvm_cov(&workspace, &env, &summary_args)?;
    let mut html_args = vec![
        OsString::from("report"),
        "--html".into(),
        "--output-dir".into(),
    ];
    html_args.push(dir.clone().into_os_string());
    html_args.extend(product_packages(&workspace));
    llvm_cov(&workspace, &env, &html_args)?;

    let summary: Value = serde_json::from_slice(&std::fs::read(&summary_path)?)?;
    let coverage = LineCoverage::read(&summary, &workspace)?;
    let mut stdout = std::io::stdout().lock();
    for line in coverage.render() {
        writeln!(stdout, "{line}")?;
    }
    writeln!(
        stdout,
        "HTML: {}",
        dir.join("html").join("index.html").display()
    )?;
    writeln!(stdout, "JSON: {}", summary_path.display())?;
    if passed {
        writeln!(stdout, "coverage: 통과")?;
    } else {
        writeln!(
            stdout,
            "coverage: 실패 (시나리오 판정 실패, 커버리지 보고서는 만들었다)"
        )?;
    }
    Ok(passed)
}

/// `-p <name>` for every workspace package except `EXCLUDED_PACKAGES`.
/// Without it the report keeps only the root package.
fn product_packages(workspace: &Workspace) -> Vec<OsString> {
    workspace
        .packages
        .iter()
        .filter(|package| !EXCLUDED_PACKAGES.contains(&package.name.as_str()))
        .flat_map(|package| ["-p".into(), package.name.clone().into()])
        .collect()
}

fn check_tool() -> Result<(), Error> {
    let found = match cargo::command().args(["llvm-cov", "--version"]).output() {
        Ok(output) if output.status.success() => {
            String::from_utf8_lossy(&output.stdout).trim().to_owned()
        }
        Ok(_) | Err(_) => "없음".to_owned(),
    };
    if found == TOOL_VERSION {
        return Ok(());
    }
    Err(Error::new(format!(
        "{TOOL_VERSION}이 필요하다(찾은 것: {found}). 설치: docs/how-to/measure-coverage.md 2절"
    )))
}

/// The instrumentation settings of `cargo llvm-cov show-env`, changed to
/// continuous mode and to a target directory apart from the normal build.
fn environment(workspace: &Workspace) -> Result<Vec<(OsString, OsString)>, Error> {
    let target = workspace.target_dir.join(TARGET_SUBDIR);
    let output = cargo::command()
        .args(["llvm-cov", "show-env", "--sh"])
        .env("CARGO_TARGET_DIR", &target)
        .current_dir(&workspace.root)
        .output()?;
    check_output("cargo llvm-cov show-env", &output)?;
    let mut env = Vec::new();
    let mut profile = false;
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let Some((key, value)) = parse_export(line) else {
            return Err(Error::new(format!(
                "`cargo llvm-cov show-env --sh` 출력을 읽지 못했다: {line}"
            )));
        };
        let value = if key == "LLVM_PROFILE_FILE" {
            profile = true;
            continuous_profile(&value).ok_or_else(|| {
                Error::new(format!(
                    "LLVM_PROFILE_FILE이 {PROFILE_SUFFIX}로 끝나지 않는다: {value}"
                ))
            })?
        } else {
            value
        };
        env.push((OsString::from(key), OsString::from(value)));
    }
    if !profile {
        return Err(Error::new(
            "`cargo llvm-cov show-env --sh` 출력에 LLVM_PROFILE_FILE이 없다",
        ));
    }
    let mut rustflags = std::env::var_os("RUSTFLAGS").unwrap_or_default();
    if !rustflags.is_empty() {
        rustflags.push(" ");
    }
    rustflags.push(CONTINUOUS_RUSTFLAG);
    env.push(("RUSTFLAGS".into(), rustflags));
    env.push(("CARGO_TARGET_DIR".into(), target.into_os_string()));
    Ok(env)
}

fn llvm_cov(
    workspace: &Workspace,
    env: &[(OsString, OsString)],
    args: &[impl AsRef<std::ffi::OsStr>],
) -> Result<(), Error> {
    let output = cargo::command()
        .arg("llvm-cov")
        .args(args)
        .envs(env.iter().map(|(key, value)| (key, value)))
        .current_dir(&workspace.root)
        .output()?;
    let name = args
        .first()
        .map(|arg| arg.as_ref().to_string_lossy().into_owned())
        .unwrap_or_default();
    check_output(&format!("cargo llvm-cov {name}"), &output)
}

fn check_output(command: &str, output: &Output) -> Result<(), Error> {
    if output.status.success() {
        return Ok(());
    }
    Err(Error::new(format!(
        "`{command}` 실패 ({}): {}",
        output.status,
        String::from_utf8_lossy(&output.stderr).trim()
    )))
}

/// `export NAME=WORD`, where WORD is POSIX shell quoting: bare characters,
/// `'…'` segments, and `\x` escapes, as `show-env --sh` writes them.
fn parse_export(line: &str) -> Option<(String, String)> {
    let (key, word) = line.strip_prefix("export ")?.split_once('=')?;
    if key.is_empty() {
        return None;
    }
    let mut value = String::new();
    let mut chars = word.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' => loop {
                match chars.next()? {
                    '\'' => break,
                    quoted => value.push(quoted),
                }
            },
            '\\' => value.push(chars.next()?),
            bare => value.push(bare),
        }
    }
    Some((key.to_owned(), value))
}

/// `…%16m.profraw` becomes `…%16m%c.profraw`, which turns on continuous mode.
fn continuous_profile(pattern: &str) -> Option<String> {
    pattern
        .strip_suffix(PROFILE_SUFFIX)
        .map(|stem| format!("{stem}{CONTINUOUS_SUFFIX}"))
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Lines {
    covered: u64,
    count: u64,
}

impl Lines {
    fn add(&mut self, other: Self) {
        self.covered += other.covered;
        self.count += other.count;
    }

    /// `81.2% (12345/15200)`, rounded to tenths, or `- (0/0)` without lines.
    fn render(self) -> String {
        if self.count == 0 {
            return "- (0/0)".to_owned();
        }
        let tenths = (self.covered * 2000 + self.count) / (2 * self.count);
        format!(
            "{}.{}% ({}/{})",
            tenths / 10,
            tenths % 10,
            self.covered,
            self.count
        )
    }
}

/// Totals and per-package line counts of the JSON summary.
#[derive(Debug, PartialEq, Eq)]
struct LineCoverage {
    total: Lines,
    /// Package name and its counts, in name order. Packages without lines are left out.
    packages: Vec<(String, Lines)>,
}

impl LineCoverage {
    fn read(summary: &Value, workspace: &Workspace) -> Result<Self, Error> {
        let data = &summary["data"][0];
        let total = lines(&data["totals"]["lines"])
            .ok_or_else(|| Error::new("커버리지 요약에 totals.lines가 없다"))?;
        let files = data["files"]
            .as_array()
            .ok_or_else(|| Error::new("커버리지 요약에 files가 없다"))?;
        let dirs: Vec<(&str, &Path)> = workspace
            .packages
            .iter()
            .map(|package| (package.name.as_str(), package.dir.as_path()))
            .collect();
        let mut packages = std::collections::BTreeMap::<String, Lines>::new();
        for file in files {
            let (Some(name), Some(counts)) =
                (file["filename"].as_str(), lines(&file["summary"]["lines"]))
            else {
                return Err(Error::new("커버리지 요약의 파일 항목을 읽지 못했다"));
            };
            let package = owner(&dirs, Path::new(name)).unwrap_or("(작업 공간 밖)");
            packages.entry(package.to_owned()).or_default().add(counts);
        }
        Ok(Self {
            total,
            packages: packages
                .into_iter()
                .filter(|(_, counts)| counts.count > 0)
                .collect(),
        })
    }

    fn render(&self) -> Vec<String> {
        let width = self
            .packages
            .iter()
            .map(|(name, _)| name.chars().count())
            .max()
            .unwrap_or(0);
        let mut lines = vec![format!("라인 커버리지: {}", self.total.render())];
        lines.extend(
            self.packages
                .iter()
                .map(|(name, counts)| format!("  {name:<width$}  {}", counts.render())),
        );
        lines
    }
}

fn lines(value: &Value) -> Option<Lines> {
    Some(Lines {
        covered: value["covered"].as_u64()?,
        count: value["count"].as_u64()?,
    })
}

/// The package whose directory holds `file`, the deepest one when package
/// directories nest (the root package holds the member crates).
fn owner<'a>(dirs: &[(&'a str, &Path)], file: &Path) -> Option<&'a str> {
    dirs.iter()
        .filter(|(_, dir)| file.starts_with(dir))
        .max_by_key(|(_, dir)| dir.components().count())
        .map(|(name, _)| *name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_bare_quoted_and_escaped_export_values() {
        assert_eq!(
            parse_export("export CARGO_LLVM_COV=1"),
            Some(("CARGO_LLVM_COV".to_owned(), "1".to_owned()))
        );
        assert_eq!(
            parse_export(r"export RUSTC_WRAPPER='C:\Users\me\.cargo\bin\cargo-llvm-cov.exe'"),
            Some((
                "RUSTC_WRAPPER".to_owned(),
                r"C:\Users\me\.cargo\bin\cargo-llvm-cov.exe".to_owned()
            ))
        );
        assert_eq!(
            parse_export("export FLAGS='-Cinstrument-coverage\u{1f}--cfg=coverage'"),
            Some((
                "FLAGS".to_owned(),
                "-Cinstrument-coverage\u{1f}--cfg=coverage".to_owned()
            ))
        );
        assert_eq!(
            parse_export(r"export DIR='/home/it'\''s/target'"),
            Some(("DIR".to_owned(), "/home/it's/target".to_owned()))
        );
        assert_eq!(
            parse_export(r"export DIR=/a\ b"),
            Some(("DIR".to_owned(), "/a b".to_owned()))
        );
    }

    #[test]
    fn rejects_lines_that_are_not_complete_exports() {
        assert_eq!(parse_export("info: setting cfg(coverage)"), None);
        assert_eq!(parse_export("export =1"), None);
        assert_eq!(parse_export("export DIR='/open"), None);
        assert_eq!(parse_export(r"export DIR=/a\"), None);
    }

    #[test]
    fn adds_the_continuous_mode_marker_before_the_extension() {
        assert_eq!(
            continuous_profile(r"D:\w\target\vnc-relay-%p-%16m.profraw").as_deref(),
            Some(r"D:\w\target\vnc-relay-%p-%16m%c.profraw")
        );
        assert_eq!(continuous_profile("/t/vnc-relay-%p.profdata"), None);
    }

    #[test]
    fn assigns_each_file_to_the_deepest_package_directory() {
        let dirs = [
            ("vnc-relay", Path::new("/w")),
            ("vnc-relay-domain", Path::new("/w/crates/domain")),
        ];
        assert_eq!(
            owner(&dirs, Path::new("/w/crates/domain/src/lib.rs")),
            Some("vnc-relay-domain")
        );
        assert_eq!(owner(&dirs, Path::new("/w/src/main.rs")), Some("vnc-relay"));
        assert_eq!(owner(&dirs, Path::new("/elsewhere/lib.rs")), None);
    }

    #[test]
    fn reports_every_product_package_but_not_the_tool_or_test_helpers() {
        let package = |name: &str| crate::cargo::Package {
            name: name.to_owned(),
            version: "0.0.0".to_owned(),
            dir: std::path::PathBuf::from("/w"),
            targets: Vec::new(),
            dependencies: Vec::new(),
        };
        let workspace = Workspace {
            root: "/w".into(),
            target_dir: "/w/target".into(),
            packages: [
                "vnc-relay",
                "xtask",
                "vnc-relay-domain",
                "vnc-relay-testkit",
            ]
            .map(package)
            .into(),
        };
        assert_eq!(
            product_packages(&workspace),
            ["-p", "vnc-relay", "-p", "vnc-relay-domain"].map(OsString::from)
        );
    }

    #[test]
    fn renders_percent_with_exact_counts() {
        assert_eq!(
            Lines {
                covered: 1,
                count: 3
            }
            .render(),
            "33.3% (1/3)"
        );
        assert_eq!(Lines::default().render(), "- (0/0)");
    }
}
