// attach: crates/adapters/src/config_file.rs
//! FV-378: the startup loader refuses the old listener tables and every key that
//! the config contract does not name.

use super::*;

const BASE: &str = r#"
[admin]
accounts_file = "admin-accounts.toml"

[management]
listen = "127.0.0.1:18080"

[status]
listen = "127.0.0.1:18081"
"#;

/// Every table that config-v4 §1.2 names; the empty name is the file itself.
const TABLES: [&str; 33] = [
    "",
    "admin",
    "admin.argon2",
    "relay",
    "relay.tcp_viewer",
    "relay.tcp_server",
    "relay.ws",
    "relay.ws.viewer",
    "relay.ws.server",
    "relay.wss",
    "relay.wss.viewer",
    "relay.wss.server",
    "relay.ticket",
    "relay.ticket.viewer",
    "relay.ticket.server",
    "relay.deny",
    "mode1",
    "mode2",
    "limits",
    "timeouts",
    "keepalive",
    "management",
    "management.login_limit",
    "management.session",
    "dashboard",
    "recent_closed",
    "recent_logs",
    "status",
    "metrics",
    "ip_info",
    "log",
    "reload",
    "reload.extra",
];

fn with(key: &str, value: toml_edit::Value) -> String {
    let mut doc: toml_edit::DocumentMut = BASE.parse().expect("base config");
    let mut item = doc.as_item_mut();
    for part in key.split('.') {
        item = &mut item[part];
    }
    *item = toml_edit::value(value);
    doc.to_string()
}

fn value(seed: usize) -> toml_edit::Value {
    match seed % 4 {
        0 => true.into(),
        1 => 7_i64.into(),
        2 => "127.0.0.1:5900".into(),
        _ => toml_edit::Value::Array(toml_edit::Array::from_iter(["127.0.0.1"])),
    }
}

#[test]
fn fv_reload_legacy_and_unknown_keys_refuse_the_start() {
    let dir = std::env::temp_dir().join(format!("vnc-relay-fv-reload-keys-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("scratch directory");
    let path = dir.join("vnc-relay.toml");
    std::fs::write(&path, BASE).expect("write base");
    load_candidate(&path).expect("the base config is valid");

    // (added key, key that the diagnostic names)
    let mut cases: Vec<(String, String)> = Vec::new();
    let rounds = if crate::fv::extended() { 24 } else { 3 };
    for (index, table) in TABLES.iter().enumerate() {
        for round in 0..rounds {
            let name = [
                "enable",
                "allows",
                "listen_addr",
                "zz_extra",
                "Enabled",
                "allow_list",
            ][(index + round) % 6];
            let name = format!(
                "{name}{}",
                if round < 6 {
                    String::new()
                } else {
                    round.to_string()
                }
            );
            let key = if table.is_empty() {
                name
            } else {
                format!("{table}.{name}")
            };
            // `reload.extra` is itself the unknown table.
            let expected = if *table == "reload.extra" {
                "reload.extra".to_owned()
            } else {
                key.clone()
            };
            cases.push((key, expected));
        }
    }
    // v3 listener tables (config-v4 §3.3) and keys in the wrong table.
    for table in ["ws_viewer", "ws_server", "wss_viewer", "wss_server"] {
        for leaf in ["enabled", "listen", "allow"] {
            cases.push((format!("relay.{table}.{leaf}"), format!("relay.{table}")));
        }
    }
    for key in [
        "relay.ws.cert_file",
        "relay.ws.key_file",
        "relay.ws.viewer.listen",
        "relay.wss.viewer.cert_file",
        "relay.tcp_viewer.allowed_origins",
    ] {
        cases.push((key.to_owned(), key.to_owned()));
    }

    for (index, (key, expected)) in cases.iter().enumerate() {
        let text = with(key, value(index));
        std::fs::write(&path, &text).expect("write config");
        let diagnostics = load_candidate(&path).expect_err("an unnamed key must refuse the start");
        assert!(
            diagnostics
                .iter()
                .any(|d| d.error == ConfigError::UnknownKey && d.key == *expected),
            "case {index} {key}: {diagnostics:?}\n{text}"
        );
        crate::fv::hit("378");
    }
    std::fs::remove_dir_all(dir).expect("remove scratch");
}
