// attach: xtask/src/main.rs
//! FV-395 (gate) and FV-402 (package) through the real command functions. A
//! script passed as `CARGO` to a child copy of this test binary stands in for
//! cargo, so no real gate, build, or package run happens. The workspaces are
//! temporary directories.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};

const STATE: &str = "FAKE_STATE";
const MODE: &str = "FV_XTASK_CHILD";

struct Temp(PathBuf);

impl Temp {
    fn new(tag: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "fv-xtask-{tag}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn put(path: &Path, bytes: impl AsRef<[u8]>) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

/// The stand-in cargo. `metadata` and `tree` answer from files; every other
/// call is logged and fails when `fail-<subcommand>` exists.
#[cfg(windows)]
fn fake_cargo(dir: &Path) -> PathBuf {
    let script = [
        "@echo off",
        r#"if "%~1"=="metadata" if exist "%FAKE_STATE%\fail-metadata" exit 1"#,
        r#"if "%~1"=="metadata" (type "%FAKE_STATE%\metadata.json" & exit 0)"#,
        r#"echo %*>>"%FAKE_STATE%\calls.log""#,
        r#"if "%~1"=="tree" (type "%FAKE_STATE%\tree.txt" & exit 0)"#,
        r#"if "%~1"=="build" goto build"#,
        r#"if not "%~1"=="test" goto other"#,
        r#"if not "%~3"=="--no-run" goto other"#,
        r#"if exist "%FAKE_STATE%\fail-test-build" exit 1"#,
        "exit 0",
        ":other",
        r#"if exist "%FAKE_STATE%\fail-%~1" exit 1"#,
        "exit 0",
        ":build",
        r#"if exist "%FAKE_STATE%\fail-build" exit 1"#,
        r#"copy /Y "%FAKE_STATE%\built\*" "%FAKE_STATE%\target\release\" >nul || exit 1"#,
        "exit 0",
        "",
    ]
    .join("\r\n");
    let path = dir.join("fake-cargo.cmd");
    put(&path, script);
    path
}

#[cfg(unix)]
fn fake_cargo(dir: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt as _;
    let script = r#"#!/bin/sh
if [ "$1" = metadata ]; then
  [ -e "$FAKE_STATE/fail-metadata" ] && exit 1
  exec cat "$FAKE_STATE/metadata.json"
fi
echo "$*" >> "$FAKE_STATE/calls.log"
case "$1" in
  tree) exec cat "$FAKE_STATE/tree.txt" ;;
  build) [ -e "$FAKE_STATE/fail-build" ] && exit 1
         cp -f "$FAKE_STATE"/built/* "$FAKE_STATE/target/release/"; exit $? ;;
  test) if [ "$3" = --no-run ]; then [ -e "$FAKE_STATE/fail-test-build" ] && exit 1; exit 0; fi ;;
esac
[ -e "$FAKE_STATE/fail-$1" ] && exit 1
exit 0
"#;
    let path = dir.join("fake-cargo.sh");
    put(&path, script);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// Runs the named child test with the fake cargo, inside `case/root`.
fn child(cargo: &Path, case: &Path, mode: &str, filter: &str) -> Output {
    Command::new(std::env::current_exe().unwrap())
        .args([filter, "--nocapture", "--test-threads=1"])
        .current_dir(case.join("root"))
        .env("CARGO", cargo)
        .env(STATE, case)
        .env(MODE, mode)
        .output()
        .unwrap()
}

fn child_case(mode: &str) -> Option<PathBuf> {
    (std::env::var(MODE).ok()? == mode).then(|| PathBuf::from(std::env::var_os(STATE).unwrap()))
}

/// Inputs that `tokens` needs; the child generates the outputs with the real command.
fn token_sources(root: &Path) {
    put(
        &root.join("docs/design/DESIGN.md"),
        "---\ncolors:\n  ink: \"#000000\"\n---\n",
    );
    for mockup in ["dashboard", "help-site"] {
        put(
            &root.join(format!("docs/design/mockups/{mockup}.html")),
            "/* DESIGN-TOKENS:START */\n/* DESIGN-TOKENS:END */\n",
        );
    }
    for file in [
        "components/icons.js",
        "components/alert.js",
        "components/button.js",
        "components/text-field.js",
        "components/language-select.js",
        "styles/base.css",
        "styles/components.css",
        "language.js",
    ] {
        put(&root.join("web/dashboard/app").join(file), "");
    }
    for font in [
        "Pretendard-Regular.subset.woff2",
        "Pretendard-Bold.subset.woff2",
        "LICENSE.txt",
    ] {
        put(&root.join("web/dashboard/fonts").join(font), font);
    }
}

fn metadata(case: &Path, packages: Value) -> String {
    json!({
        "workspace_root": case.join("root"),
        "target_directory": case.join("target"),
        "packages": packages,
        "resolve": {"nodes": []},
    })
    .to_string()
}

fn member(case: &Path, name: &str, version: &str) -> Value {
    json!({
        "id": format!("path+{name}@{version}"),
        "name": name,
        "version": version,
        "source": null,
        "manifest_path": case.join("root").join(name).join("Cargo.toml"),
        "targets": [],
        "dependencies": [],
    })
}

// ---------------------------------------------------------------- FV-395 gate

/// `cargo metadata` fails before the first check: no check runs and no verdict.
fn gate_without_metadata(cargo: &Path) {
    let temp = Temp::new("gate-metadata");
    let case = &temp.0;
    fs::create_dir_all(case.join("root")).unwrap();
    put(&case.join("fail-metadata"), "");
    let output = child(
        cargo,
        case,
        "gate",
        "fv_xtask_gate_stops_at_first_failure_and_passes_only_when_all_pass",
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert_eq!(fs::read_to_string(case.join("verdict")).unwrap(), "error");
    assert!(!stdout.contains("gate: 통과"), "{stdout}");
    assert!(
        !stderr.lines().any(|line| line.starts_with('[')),
        "{stderr}"
    );
    assert!(!case.join("calls.log").exists());
    crate::fv::hit("395");
}

/// The six checks of docs/how-to/set-up-and-verify.md section 3.4, in order.
const GATE_COMMANDS: [&str; 6] = [
    "cargo fmt --all --check",
    "cargo clippy --workspace --all-targets -- -D warnings",
    "cargo xtask layers",
    "cargo xtask tokens --check",
    "cargo xtask scenarios",
    "cargo deny check licenses",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    Pass,
    Fail,
    /// The check cannot give a verdict (its command returns an error).
    Error,
}

/// The body of one gate run, in the child process.
fn gate_child(case: &Path) {
    // Without workspace facts the gate has no verdict and starts no check.
    if case.join("fail-metadata").exists() {
        let verdict = match crate::gate::run() {
            Ok(passed) => passed.to_string(),
            Err(_) => "error".to_owned(),
        };
        put(&case.join("verdict"), verdict);
        return;
    }
    assert!(matches!(crate::tokens::run(false), Ok(true)));
    match fs::read_to_string(case.join("tokens-fault"))
        .unwrap_or_default()
        .as_str()
    {
        "fail" => {
            let path = case.join("root/web/dashboard/app/tokens.css");
            let mut css = fs::read(&path).unwrap();
            css.extend_from_slice(b"stale\n");
            put(&path, css);
        }
        "error" => fs::remove_file(case.join("root/docs/design/DESIGN.md")).unwrap(),
        _ => {}
    }
    let verdict = match crate::gate::run() {
        Ok(passed) => passed.to_string(),
        Err(error) => format!("error: {error}"),
    };
    put(&case.join("verdict"), verdict);
}

fn gate_case(cargo: &Path, verdicts: [Verdict; 6]) {
    let temp = Temp::new("gate");
    let case = &temp.0;
    let root = case.join("root");
    token_sources(&root);
    let [fmt, clippy, layers, tokens, scenarios, deny] = verdicts;
    let mut packages = Vec::new();
    if layers != Verdict::Pass {
        // A package the code map does not know is a violation; without its
        // manifest the check cannot finish.
        packages.push(member(case, "rogue", "0.1.0"));
        if layers == Verdict::Fail {
            put(&root.join("rogue/Cargo.toml"), "[package]\n");
        }
    }
    put(&case.join("metadata.json"), metadata(case, json!(packages)));
    for (marker, verdict) in [
        ("fail-fmt", fmt),
        ("fail-clippy", clippy),
        ("fail-deny", deny),
    ] {
        if verdict != Verdict::Pass {
            put(&case.join(marker), "");
        }
    }
    match tokens {
        Verdict::Pass => {}
        Verdict::Fail => put(&case.join("tokens-fault"), "fail"),
        Verdict::Error => put(&case.join("tokens-fault"), "error"),
    }
    match scenarios {
        Verdict::Pass => {}
        Verdict::Fail => put(&case.join("fail-test"), ""),
        Verdict::Error => put(&case.join("fail-test-build"), ""),
    }

    let output = child(
        cargo,
        case,
        "gate",
        "fv_xtask_gate_stops_at_first_failure_and_passes_only_when_all_pass",
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let context = format!("{verdicts:?}\n--- stdout\n{stdout}\n--- stderr\n{stderr}");
    assert!(output.status.success(), "child failed: {context}");

    let first_failure = verdicts.iter().position(|v| *v != Verdict::Pass);
    let reached = first_failure.map_or(6, |index| index + 1);
    assert_eq!(
        fs::read_to_string(case.join("verdict")).unwrap(),
        first_failure.is_none().to_string(),
        "{context}"
    );
    // Start and result line of every check that ran, and of no other.
    let lines: Vec<&str> = stderr
        .lines()
        .filter(|line| line.starts_with('['))
        .collect();
    assert_eq!(lines.len(), 2 * reached, "{context}");
    for index in 0..reached {
        let label = format!("[{}/6]", index + 1);
        assert_eq!(
            lines[2 * index],
            format!("{label} {}", GATE_COMMANDS[index]),
            "{context}"
        );
        let result = if Some(index) == first_failure {
            "실패"
        } else {
            "통과"
        };
        assert!(
            lines[2 * index + 1].starts_with(&format!("{label} {result} (")),
            "{context}"
        );
    }
    assert_eq!(
        stderr.contains("gate: 실패"),
        first_failure.is_some(),
        "{context}"
    );
    assert_eq!(
        stdout.contains("gate: 통과 (6검사"),
        first_failure.is_none(),
        "{context}"
    );
    // Effects of the checks themselves, independent of the gate's own lines.
    let calls = fs::read_to_string(case.join("calls.log")).unwrap_or_default();
    let called = |prefix: &str| calls.lines().any(|line| line.starts_with(prefix));
    assert!(called("fmt "), "{context}");
    assert_eq!(called("clippy "), reached >= 2, "{context}");
    assert_eq!(
        stdout.contains("레이어 검사:"),
        reached >= 3 && layers != Verdict::Error,
        "{context}"
    );
    assert_eq!(
        stdout.contains("tokens --check:"),
        reached >= 4 && tokens != Verdict::Error,
        "{context}"
    );
    assert_eq!(called("test "), reached >= 5, "{context}");
    assert_eq!(called("deny "), reached >= 6, "{context}");
    crate::fv::hit("395");
}

#[test]
fn fv_xtask_gate_stops_at_first_failure_and_passes_only_when_all_pass() {
    use Verdict::{Error, Fail, Pass};
    if let Some(case) = child_case("gate") {
        gate_child(&case);
        return;
    }
    let mut cases = Vec::new();
    for bits in 0..216_u32 {
        // Mixed radix 2,2,3,3,3,2: the cargo checks have no error case apart from failing.
        let mut rest = bits;
        let mut verdicts = [Pass; 6];
        for (index, radix) in [2, 2, 3, 3, 3, 2].into_iter().enumerate() {
            verdicts[index] = [Pass, Fail, Error][(rest % radix) as usize];
            rest /= radix;
        }
        let errors = verdicts.iter().filter(|v| **v == Error).count();
        // Default: every pass/fail combination, and each error alone or ahead
        // of failures in all later checks.
        let first_error_case = errors > 0 && {
            let at = verdicts.iter().position(|v| *v == Error).unwrap();
            verdicts[..at].iter().all(|v| *v == Pass)
                && (verdicts[at + 1..].iter().all(|v| *v == Pass)
                    || verdicts[at + 1..].iter().all(|v| *v == Fail))
        };
        if crate::fv::extended() || errors == 0 || first_error_case {
            cases.push(verdicts);
        }
    }
    let shared = Temp::new("gate-cargo");
    let cargo = fake_cargo(&shared.0);
    gate_without_metadata(&cargo);
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                while let Some(verdicts) = cases.get(next.fetch_add(1, Ordering::Relaxed)) {
                    gate_case(&cargo, *verdicts);
                }
            });
        }
    });
}

// ------------------------------------------------------------- FV-402 package

#[cfg(windows)]
const EXECUTABLES: &[&str] = &["vnc-relay.exe", "vnc-relay-tray.exe"];
#[cfg(not(windows))]
const EXECUTABLES: &[&str] = &["vnc-relay"];

const ROOT_FILES: [&str; 5] = [
    "README.md",
    "README.ko.md",
    "LICENSE",
    "THIRD-PARTY-NOTICES.txt",
    "GLOSSARY.md",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fault {
    None,
    Fetch,
    Build,
    StaleNotices,
    MissingNotices,
    MissingReadme,
    BadVersion,
    /// A file sits where the staging directory goes.
    StageBlocked,
    /// A directory sits where the archive goes.
    ArchiveBlocked,
}

/// The body of one package run, in the child process.
fn package_child(case: &Path) {
    let root = case.join("root");
    assert!(matches!(crate::notices::run(false), Ok(true)));
    match fs::read_to_string(case.join("fault")).unwrap().as_str() {
        "StaleNotices" => {
            let path = root.join("THIRD-PARTY-NOTICES.txt");
            let mut text = fs::read(&path).unwrap();
            text.extend_from_slice(b"stale\n");
            put(&path, text);
        }
        "MissingNotices" => fs::remove_file(root.join("THIRD-PARTY-NOTICES.txt")).unwrap(),
        "MissingReadme" => fs::remove_file(root.join("README.md")).unwrap(),
        _ => {}
    }
    let verdict = match crate::package::run() {
        Ok(passed) => passed.to_string(),
        Err(error) => format!("error: {error}"),
    };
    put(&case.join("verdict"), verdict);
}

/// Every entry under `dir`: files with their bytes, directories with `None`.
fn tree(dir: &Path) -> BTreeMap<String, Option<Vec<u8>>> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, Option<Vec<u8>>>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path
                .strip_prefix(base)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if path.is_dir() {
                out.insert(name, None);
                walk(base, &path, out);
            } else {
                out.insert(name, Some(fs::read(&path).unwrap()));
            }
        }
    }
    let mut out = BTreeMap::new();
    if dir.exists() {
        walk(dir, dir, &mut out);
    }
    out
}

fn extract(archive: &Path, into: &Path) {
    fs::create_dir_all(into).unwrap();
    #[cfg(windows)]
    let mut command =
        Command::new(Path::new(&std::env::var_os("SystemRoot").unwrap()).join("System32/tar.exe"));
    #[cfg(not(windows))]
    let mut command = Command::new("tar");
    let status = command
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(into)
        .status()
        .unwrap();
    assert!(status.success());
}

fn package_case(cargo: &Path, fault: Fault, seed: u64) {
    let temp = Temp::new("package");
    let case = &temp.0;
    let root = case.join("root");
    let pick = |n: u64| (seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 17) % n;
    let version = if fault == Fault::BadVersion {
        ["2027.01.0", "2027.13.0", "2027.1", "2027.1.0-rc.1"][(seed % 4) as usize]
    } else {
        ["2027.1.0", "2026.12.7", "2030.10.12"][pick(3) as usize]
    };
    put(
        &case.join("metadata.json"),
        metadata(case, json!([member(case, "vnc-relay", version)])),
    );
    put(
        &case.join("tree.txt"),
        format!("vnc-relay v{version} (path)\n"),
    );
    put(&root.join("Cargo.lock"), format!("lock {seed}\n"));
    put(
        &root.join("web/dashboard/fonts/LICENSE.txt"),
        format!("font license {seed}\n"),
    );
    put(
        &root.join("examples/relay.toml"),
        format!("seed = {seed}\n"),
    );
    for file in ROOT_FILES {
        if file != "THIRD-PARTY-NOTICES.txt" {
            put(&root.join(file), format!("{file} {seed}\n"));
        }
    }
    let docs: Vec<String> = (0..1 + pick(5))
        .map(|i| match i % 3 {
            0 => format!("doc{i}.md"),
            1 => format!("sub{i}/page.md"),
            _ => format!("sub{i}/deeper/page{i}.txt"),
        })
        .collect();
    for doc in &docs {
        put(&root.join("docs").join(doc), format!("{doc} {seed}"));
    }
    // What this build produces, and what an earlier run left behind.
    fs::create_dir_all(case.join("target/release")).unwrap();
    for executable in EXECUTABLES {
        put(
            &case.join("built").join(executable),
            format!("new {executable} {seed}"),
        );
        put(
            &case.join("target/release").join(executable),
            "old executable",
        );
    }
    put(
        &case.join("target/release/leftover.dll"),
        "not part of this run",
    );
    let name = format!(
        "vnc-relay-{version}-{}-x64",
        if cfg!(windows) { "windows" } else { "linux" }
    );
    let archive_name = format!("{name}.{}", if cfg!(windows) { "zip" } else { "tar.gz" });
    let out = case.join("target/package");
    let stale = seed % 4 != 0;
    if stale {
        let stage = out.join(&name);
        put(&stage.join("leftover.txt"), "earlier run");
        put(&stage.join("README.md"), "earlier readme");
        put(&stage.join("docs/removed.md"), "earlier doc");
        put(&stage.join(format!("old{}/nested.bin", pick(7))), "earlier");
        fs::create_dir_all(stage.join("empty-leftover")).unwrap();
        put(&out.join(&archive_name), "earlier archive");
        put(
            &out.join(format!("{archive_name}.sha256")),
            "earlier digest",
        );
    }
    match fault {
        Fault::Fetch => put(&case.join("fail-fetch"), ""),
        Fault::Build => put(&case.join("fail-build"), ""),
        Fault::StageBlocked => {
            let _ = fs::remove_dir_all(out.join(&name));
            put(&out.join(&name), "in the way");
        }
        Fault::ArchiveBlocked => {
            let _ = fs::remove_file(out.join(&archive_name));
            put(&out.join(&archive_name).join("kept"), "in the way");
        }
        _ => {}
    }
    put(&case.join("fault"), format!("{fault:?}"));
    let before = tree(&out);

    let output = child(
        cargo,
        case,
        "package",
        "fv_xtask_package_holds_only_this_run_and_failures_write_no_archive",
    );
    let context = format!(
        "{fault:?} seed {seed}\n--- stdout\n{}\n--- stderr\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.status.success(), "child failed: {context}");
    let verdict = fs::read_to_string(case.join("verdict")).unwrap();
    let after = tree(&out);
    match fault {
        Fault::None => assert_eq!(verdict, "true", "{context}"),
        Fault::StaleNotices => assert_eq!(verdict, "false", "{context}"),
        _ => assert!(verdict.starts_with("error: "), "{verdict} {context}"),
    }
    if fault == Fault::None {
        let unpacked = case.join("unpacked");
        extract(&out.join(&archive_name), &unpacked);
        let mut expected = BTreeMap::new();
        for executable in EXECUTABLES {
            expected.insert(
                (*executable).to_owned(),
                format!("new {executable} {seed}").into_bytes(),
            );
        }
        expected.insert(
            "relay.toml".to_owned(),
            fs::read(root.join("examples/relay.toml")).unwrap(),
        );
        for file in ROOT_FILES {
            expected.insert(file.to_owned(), fs::read(root.join(file)).unwrap());
        }
        for doc in &docs {
            expected.insert(format!("docs/{doc}"), format!("{doc} {seed}").into_bytes());
        }
        let mut directories = std::collections::BTreeSet::from([name.clone()]);
        for path in expected.keys() {
            for (at, _) in path.match_indices('/') {
                directories.insert(format!("{name}/{}", &path[..at]));
            }
        }
        let mut wanted: BTreeMap<String, Option<Vec<u8>>> = expected
            .into_iter()
            .map(|(path, bytes)| (format!("{name}/{path}"), Some(bytes)))
            .collect();
        wanted.extend(directories.into_iter().map(|dir| (dir, None)));
        assert_eq!(tree(&unpacked), wanted, "{context}");
        let digest = aws_lc_rs::digest::digest(
            &aws_lc_rs::digest::SHA256,
            &fs::read(out.join(&archive_name)).unwrap(),
        );
        let hex: String = digest.as_ref().iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            fs::read_to_string(out.join(format!("{archive_name}.sha256"))).unwrap(),
            format!("{hex}  {archive_name}\n"),
            "{context}"
        );
    } else if matches!(fault, Fault::MissingReadme | Fault::ArchiveBlocked) {
        // Staging may have started; no bundle or digest of this run exists.
        for file in [archive_name.clone(), format!("{archive_name}.sha256")] {
            assert_eq!(after.get(&file), before.get(&file), "{context}");
        }
    } else {
        assert_eq!(after, before, "{context}");
    }
    crate::fv::hit("402");
}

#[cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]
#[test]
fn fv_xtask_package_holds_only_this_run_and_failures_write_no_archive() {
    if let Some(case) = child_case("package") {
        package_child(&case);
        return;
    }
    let shared = Temp::new("package-cargo");
    let cargo = fake_cargo(&shared.0);
    let faults = [
        Fault::None,
        Fault::Fetch,
        Fault::Build,
        Fault::StaleNotices,
        Fault::MissingNotices,
        Fault::MissingReadme,
        Fault::BadVersion,
        Fault::StageBlocked,
        Fault::ArchiveBlocked,
    ];
    let per_fault = if crate::fv::extended() { 24 } else { 5 };
    let cases: Vec<(Fault, u64)> = faults
        .into_iter()
        .flat_map(|fault| (0..per_fault).map(move |seed| (fault, seed)))
        .collect();
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..6 {
            scope.spawn(|| {
                while let Some(&(fault, seed)) = cases.get(next.fetch_add(1, Ordering::Relaxed)) {
                    package_case(&cargo, fault, seed);
                }
            });
        }
    });
}
