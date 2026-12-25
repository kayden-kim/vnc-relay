//! `cargo xtask layers`: checks crate dependencies against the layer table in
//! docs/architectures/code-map.md section 1, and that member manifests take
//! every dependency from `[workspace.dependencies]`.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;

use crate::Error;
use crate::cargo::{self, Package};

/// External crates adopted in the PRD "구현 기술" row (docs/requirements/PRD.md).
/// Change this list in the same commit as the PRD row.
const APPROVED: &[&str] = &[
    "argon2",
    "aws-lc-rs",
    "axum",
    "clap",
    "maxminddb",
    "notify",
    "rpassword",
    "rustls",
    "rustls-pki-types",
    "serde",
    "serde_json",
    "socket2",
    "tokio",
    "tokio-rustls",
    "tokio-tungstenite",
    "toml",
    "toml_edit",
    "tray-icon",
    "windows-registry",
    "windows-service",
    "windows-sys",
];

enum External {
    None,
    Only(&'static [&'static str]),
    Approved,
}

struct Rule {
    package: &'static str,
    internal: &'static [&'static str],
    internal_dev: &'static [&'static str],
    external: External,
    /// External crates allowed only as dev-dependencies.
    external_dev: &'static [&'static str],
}

/// One row per layer in the code map. A new workspace package needs a row here
/// and in the code map.
const RULES: &[Rule] = &[
    Rule {
        package: "vnc-relay-domain",
        internal: &[],
        internal_dev: &[],
        external: External::None,
        external_dev: &[],
    },
    Rule {
        package: "vnc-relay-application",
        internal: &["vnc-relay-domain"],
        internal_dev: &[],
        external: External::Only(&["tokio"]),
        external_dev: &[],
    },
    Rule {
        package: "vnc-relay-adapters",
        internal: &["vnc-relay-domain", "vnc-relay-application"],
        internal_dev: &["vnc-relay-testkit"],
        external: External::Approved,
        external_dev: &[],
    },
    Rule {
        package: "vnc-relay-testkit",
        internal: &[
            "vnc-relay-domain",
            "vnc-relay-application",
            "vnc-relay-adapters",
        ],
        internal_dev: &[],
        external: External::Only(&["aws-lc-rs", "serde_json", "tokio", "tokio-tungstenite"]),
        external_dev: &[],
    },
    Rule {
        package: "vnc-relay",
        internal: &[
            "vnc-relay-domain",
            "vnc-relay-application",
            "vnc-relay-adapters",
        ],
        internal_dev: &["vnc-relay-testkit"],
        // Shared integration fixtures use testkit only as a dev-dependency.
        external: External::Only(&["clap", "tokio"]),
        external_dev: &[
            "aws-lc-rs",
            "rustls",
            "serde_json",
            "tokio-tungstenite",
            "windows-sys",
        ],
    },
    Rule {
        package: "vnc-relay-tray",
        internal: &["vnc-relay-application", "vnc-relay-adapters"],
        internal_dev: &[],
        external: External::Only(&[
            "tray-icon",
            "windows-registry",
            "windows-service",
            "windows-sys",
        ]),
        external_dev: &[],
    },
    Rule {
        package: "xtask",
        internal: &[],
        internal_dev: &[],
        external: External::Approved,
        external_dev: &[],
    },
];

pub fn run() -> Result<bool, Error> {
    let workspace = cargo::metadata()?;
    let mut violations = check(&workspace.packages);
    for package in &workspace.packages {
        let manifest = std::fs::read_to_string(package.dir.join("Cargo.toml"))?;
        violations.extend(local_dependencies(&manifest).into_iter().map(|name| {
            format!(
                "{} → {name}: 매니페스트에 따로 적은 의존이다. [workspace.dependencies]에 한 번만 적고 `workspace = true`로 받는다.",
                package.name
            )
        }));
    }
    let mut stdout = std::io::stdout().lock();
    for violation in &violations {
        writeln!(stdout, "위반: {violation}")?;
    }
    if violations.is_empty() {
        writeln!(
            stdout,
            "레이어 검사: 통과 (패키지 {}개)",
            workspace.packages.len()
        )?;
    } else {
        writeln!(stdout, "레이어 검사: 실패 (위반 {}건)", violations.len())?;
    }
    Ok(violations.is_empty())
}

fn check(packages: &[Package]) -> Vec<String> {
    let members: BTreeSet<&str> = packages.iter().map(|p| p.name.as_str()).collect();
    let mut violations = Vec::new();
    for package in packages {
        let Some(rule) = RULES.iter().find(|rule| rule.package == package.name) else {
            violations.push(format!(
                "{}: 코드 지도에 없는 패키지다. 코드 지도의 레이어 표와 xtask/src/layers.rs의 RULES를 함께 고친다.",
                package.name
            ));
            continue;
        };
        for dependency in &package.dependencies {
            let name = dependency.name.as_str();
            let allowed = if members.contains(name) {
                rule.internal.contains(&name)
                    || (dependency.kind == "dev" && rule.internal_dev.contains(&name))
            } else {
                (dependency.kind == "dev" && rule.external_dev.contains(&name))
                    || match rule.external {
                        External::None => false,
                        External::Only(list) => list.contains(&name),
                        External::Approved => APPROVED.contains(&name),
                    }
            };
            if !allowed {
                violations.push(format!(
                    "{} → {} ({}): 코드 지도가 허용하지 않는 의존이다.",
                    package.name, name, dependency.kind
                ));
            }
        }
    }
    violations
}

/// Names of the dependencies that a member manifest declares without
/// `workspace = true`. Reads only as much TOML as that takes: comments,
/// strings, values that span lines, and table headers and keys with dots.
fn local_dependencies(manifest: &str) -> Vec<String> {
    let mut inherited: BTreeMap<String, bool> = BTreeMap::new();
    let mut header: Vec<String> = Vec::new();
    for line in logical_lines(manifest) {
        let (path, value) = if let Some(table) = line.strip_prefix('[') {
            header = key_path(table.trim_matches(['[', ']']));
            (header.clone(), String::new())
        } else {
            let Some((key, value)) = split_unquoted(&line, '=') else {
                continue;
            };
            let mut path = header.clone();
            path.extend(key_path(key));
            (path, value.split_ascii_whitespace().collect::<String>())
        };
        // `[workspace.dependencies]` of the root manifest is the table itself.
        if path.first().is_some_and(|part| part == "workspace") {
            continue;
        }
        let Some(at) = path.iter().position(|part| {
            matches!(
                part.as_str(),
                "dependencies" | "dev-dependencies" | "build-dependencies"
            )
        }) else {
            continue;
        };
        let Some(name) = path.get(at + 1) else {
            continue;
        };
        let inherits = match path.get(at + 2) {
            Some(key) => key == "workspace" && value == "true",
            None => value.contains("{workspace=true") || value.contains(",workspace=true"),
        };
        *inherited.entry(name.clone()).or_default() |= inherits;
    }
    inherited
        .into_iter()
        .filter_map(|(name, inherits)| (!inherits).then_some(name))
        .collect()
}

/// Lines without comments, joined while a `[` or `{` is open.
fn logical_lines(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut quote = None;
    let mut depth = 0_i32;
    for line in text.lines() {
        for c in line.chars() {
            match (quote, c) {
                (Some(open), _) if c == open => quote = None,
                (None, '"' | '\'') => quote = Some(c),
                (None, '#') => break,
                (None, '[' | '{') => depth += 1,
                (None, ']' | '}') => depth -= 1,
                _ => {}
            }
            current.push(c);
        }
        if depth <= 0 {
            let logical = current.trim();
            if !logical.is_empty() {
                lines.push(logical.to_owned());
            }
            current.clear();
        }
    }
    lines
}

/// Splits at the first `separator` outside quotes.
fn split_unquoted(text: &str, separator: char) -> Option<(&str, &str)> {
    let mut quote = None;
    for (at, c) in text.char_indices() {
        match quote {
            Some(open) if c == open => quote = None,
            Some(_) => {}
            None if matches!(c, '"' | '\'') => quote = Some(c),
            None if c == separator => return Some((&text[..at], &text[at + c.len_utf8()..])),
            None => {}
        }
    }
    None
}

/// The parts of a dotted key, without quotes.
fn key_path(key: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut rest = key;
    while let Some((part, after)) = split_unquoted(rest, '.') {
        parts.push(part);
        rest = after;
    }
    parts.push(rest);
    parts
        .into_iter()
        .map(|part| part.trim().trim_matches(['"', '\'']).to_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cargo::Dependency;
    use std::path::PathBuf;

    fn package(name: &str, dependencies: &[&str]) -> Package {
        Package {
            name: name.to_owned(),
            version: "0.0.0".to_owned(),
            dir: PathBuf::new(),
            targets: Vec::new(),
            dependencies: dependencies
                .iter()
                .map(|name| Dependency {
                    name: (*name).to_owned(),
                    kind: "normal".to_owned(),
                })
                .collect(),
        }
    }

    #[test]
    fn rejects_dependency_pointing_up_the_layers() {
        let packages = [
            package("vnc-relay-domain", &["vnc-relay-application"]),
            package("vnc-relay-application", &[]),
        ];
        let violations = check(&packages);
        assert_eq!(violations.len(), 1);
        assert!(violations[0].starts_with("vnc-relay-domain → vnc-relay-application"));
    }

    #[test]
    fn testkit_is_only_a_dev_dependency_of_relay_and_adapters() {
        for consumer in ["vnc-relay", "vnc-relay-adapters"] {
            let mut packages = [
                package(consumer, &["vnc-relay-testkit"]),
                package("vnc-relay-testkit", &[]),
            ];
            assert_eq!(check(&packages).len(), 1);

            packages[0].dependencies[0].kind = "dev".to_owned();
            assert!(check(&packages).is_empty());
        }
    }

    #[test]
    fn rejects_unapproved_external_crate_and_unknown_package() {
        let packages = [
            package("vnc-relay-adapters", &["tokio", "anyhow"]),
            package("vnc-relay-extra", &[]),
        ];
        let violations = check(&packages);
        assert_eq!(violations.len(), 2);
        assert!(violations[0].starts_with("vnc-relay-adapters → anyhow"));
        assert!(violations[1].starts_with("vnc-relay-extra:"));
    }

    #[test]
    fn test_only_crates_of_the_relay_must_stay_dev_dependencies() {
        let mut packages = [package("vnc-relay", &["serde_json", "tokio"])];
        let violations = check(&packages);
        assert_eq!(violations.len(), 1);
        assert!(violations[0].starts_with("vnc-relay → serde_json (normal)"));

        packages[0].dependencies[0].kind = "dev".to_owned();
        assert!(check(&packages).is_empty());
    }

    #[test]
    fn rejects_a_dependency_written_outside_the_workspace_table() {
        let inherited = r#"
[workspace.dependencies]
clap = "4.6.7"
[package]
name = "p"
[dependencies]
clap.workspace = true
tokio = { workspace = true, features = [
    "rt", # } a comment
] }
[target.'cfg(target_os = "linux")'.dev-dependencies.rustls]
workspace = true
features = ["std"]
"#;
        assert!(local_dependencies(inherited).is_empty());

        // The same requirement as the workspace table is still a second copy.
        let local = r#"
[dependencies]
clap = { version = "4.6.7", default-features = false }
serde_json = "1.0.154"
[target.'cfg(windows)'.dev-dependencies.windows-sys]
version = "0.61.2"
"#;
        assert_eq!(
            local_dependencies(local),
            ["clap", "serde_json", "windows-sys"]
        );
    }
}
