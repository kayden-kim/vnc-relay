//! Contract tests of the config loader (docs/contracts/config-v4.md §5).

use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use vnc_relay_adapters::config_file;
use vnc_relay_application::settings::{
    AdminSessionSettings, AdminSettings, Argon2Settings, ConfigWarning, DashboardSettings,
    EntryPointSettings, IpInfoSettings, KeepaliveSettings, LimitSettings, LogOutput, LogSettings,
    LoginLimitSettings, ManagementSettings, MetricsSettings, Mode1Settings, Mode2Settings,
    RecentClosedSettings, RecentLogsSettings, RelaySettings, ReloadSettings, Settings,
    StatusSettings, TicketSettings, TimeoutSettings, TlsFiles, WsListenerSettings, WsRoleSettings,
};
use vnc_relay_domain::allow_list::{AllowList, IpItem};
use vnc_relay_domain::entry_point::{EntryPoint, ListenerKind};
use vnc_relay_domain::origin::Origin;
use vnc_relay_domain::target_policy::{TargetItem, TargetPolicy};

/// Always-required keys with plaintext loopback management.
const REQUIRED: &str = r#"
[admin]
accounts_file = "admin-accounts.toml"

[management]
listen = "127.0.0.1:18080"

[status]
listen = "127.0.0.1:18081"
"#;

fn base_dir() -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(r"C:\relay")
    } else {
        PathBuf::from("/etc/relay")
    }
}

fn parse_ok(text: &str) -> Settings {
    match config_file::parse(text, &base_dir()) {
        Ok(settings) => settings,
        Err(diagnostics) => panic!("unexpected diagnostics: {diagnostics:#?}"),
    }
}

/// `(code, key)` of every diagnostic, in order.
fn problems(text: &str) -> Vec<(&'static str, String)> {
    match config_file::parse(text, &base_dir()) {
        Ok(settings) => panic!("parsed unexpectedly: {settings:#?}"),
        Err(diagnostics) => diagnostics
            .into_iter()
            .map(|diagnostic| (diagnostic.error.code(), diagnostic.key))
            .collect(),
    }
}

fn problem(code: &'static str, key: &str) -> (&'static str, String) {
    (code, key.to_owned())
}

fn with_required(extra: &str) -> String {
    format!("{REQUIRED}\n{extra}")
}

fn addr(text: &str) -> SocketAddr {
    text.parse()
        .unwrap_or_else(|error| panic!("{text}: {error}"))
}

fn allow(items: &[&str]) -> AllowList {
    let parse =
        |text: &&str| IpItem::parse(text).unwrap_or_else(|error| panic!("{text}: {error:?}"));
    AllowList::new(items.iter().map(parse).collect())
}

fn secs(value: u64) -> Duration {
    Duration::from_secs(value)
}

fn tcp_entry_point(listen: &str, items: &[&str]) -> EntryPointSettings {
    EntryPointSettings {
        enabled: true,
        listen: Some(addr(listen)),
        allow: Some(allow(items)),
    }
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vnc-relay-config-{}-{name}", std::process::id()));
    if dir.exists() {
        std::fs::remove_dir_all(&dir)
            .unwrap_or_else(|error| panic!("clear {}: {error}", dir.display()));
    }
    std::fs::create_dir_all(&dir)
        .unwrap_or_else(|error| panic!("create {}: {error}", dir.display()));
    dir
}

#[test]
fn accepts_minimal_example_and_fills_every_default() {
    let settings = parse_ok(
        r#"
[admin]
accounts_file = "admin-accounts.toml"

[relay.tcp_viewer]
enabled = true
listen = "0.0.0.0:15901"
allow = ["198.51.100.0/24"]

[relay.tcp_server]
enabled = true
listen = "0.0.0.0:15902"
allow = ["203.0.113.10-203.0.113.20", "2001:db8::/32"]

[mode2]
enabled = true

[management]
listen = "127.0.0.1:18080"

[status]
listen = "127.0.0.1:18081"
"#,
    );
    let expected = Settings {
        admin: AdminSettings {
            accounts_file: base_dir().join("admin-accounts.toml"),
            argon2: Argon2Settings {
                memory_kib: 19_456,
                iterations: 2,
                parallelism: 1,
            },
        },
        relay: RelaySettings {
            tcp_viewer: tcp_entry_point("0.0.0.0:15901", &["198.51.100.0/24"]),
            tcp_server: tcp_entry_point(
                "0.0.0.0:15902",
                &["203.0.113.10-203.0.113.20", "2001:db8::/32"],
            ),
            ws: WsListenerSettings::default(),
            wss: WsListenerSettings::default(),
            ticket: TicketSettings::default(),
            deny: Default::default(),
        },
        mode1: Mode1Settings::default(),
        mode2: Mode2Settings { enabled: true },
        limits: LimitSettings {
            relay_connections: 1000,
            admin_connections: 64,
            waiting: 200,
            buffer_bytes: 131_072,
            ws_message_bytes: 1_048_576,
        },
        timeouts: TimeoutSettings {
            handshake: secs(10),
            tls_upgrade: secs(10),
            wait: secs(3600),
            connect: secs(10),
            close: secs(10),
            shutdown_grace: secs(30),
        },
        keepalive: KeepaliveSettings {
            tcp_idle: secs(60),
            tcp_interval: secs(10),
            tcp_probes: 6,
            ws_ping: secs(30),
            ws_pong_timeout: secs(30),
        },
        management: ManagementSettings {
            listen: addr("127.0.0.1:18080"),
            tls: None,
            config_edit: false,
            login_limit: LoginLimitSettings {
                per_account: 5,
                per_source: 20,
                window: secs(900),
                lockout: secs(900),
            },
            session: AdminSessionSettings {
                idle: secs(1800),
                max_lifetime: secs(43_200),
            },
        },
        dashboard: DashboardSettings {
            poll: secs(2),
            query_timeout: secs(5),
        },
        recent_closed: RecentClosedSettings { max_entries: 100 },
        recent_logs: RecentLogsSettings { max_entries: 1000 },
        status: StatusSettings {
            listen: addr("127.0.0.1:18081"),
        },
        metrics: MetricsSettings::default(),
        ip_info: IpInfoSettings::default(),
        log: LogSettings {
            output: LogOutput::Stdout,
        },
        reload: ReloadSettings {
            settle: secs(5),
            poll: secs(30),
        },
    };
    assert_eq!(settings, expected);
    assert_eq!(settings.warnings(), []);
}

#[test]
fn accepts_tls_example_and_resolves_relative_paths() {
    let settings = parse_ok(
        r#"
[admin]
accounts_file = "admin-accounts.toml"

[relay.wss]
listen = "0.0.0.0:15903"
cert_file = "certs/relay.pem"
key_file = "certs/relay.key"

[relay.wss.viewer]
enabled = true
allow = ["198.51.100.0/24"]
allowed_origins = ["https://viewer.example", "https://viewer.example:8443"]

[mode1]
enabled = true
allow_targets = ["192.0.2.0/24:5900-5905", "[2001:db8::/32]:5900", "pc1.example:5900"]

[mode2]
enabled = true

[management]
listen = "0.0.0.0:18443"
cert_file = "certs/admin.pem"
key_file = "certs/admin.key"

[status]
listen = "127.0.0.1:18081"

[log]
output = "stdout"
"#,
    );
    let certs = base_dir().join("certs");
    assert_eq!(
        settings.relay.wss,
        WsListenerSettings {
            listen: Some(addr("0.0.0.0:15903")),
            trusted_proxies: AllowList::default(),
            viewer: WsRoleSettings {
                enabled: true,
                allow: Some(allow(&["198.51.100.0/24"])),
                allowed_origins: vec![
                    Origin::parse("https://viewer.example").expect("origin"),
                    Origin::parse("https://viewer.example:8443").expect("origin"),
                ],
            },
            server: WsRoleSettings::default(),
            tls: Some(TlsFiles {
                cert_file: certs.join("relay.pem"),
                key_file: certs.join("relay.key"),
            }),
        }
    );
    let targets = [
        "192.0.2.0/24:5900-5905",
        "[2001:db8::/32]:5900",
        "pc1.example:5900",
    ]
    .map(|text| TargetItem::parse(text).expect("target"));
    assert_eq!(
        settings.mode1,
        Mode1Settings {
            enabled: true,
            allow_targets: Some(TargetPolicy::new(targets.to_vec())),
        }
    );
    assert_eq!(
        settings.management.tls,
        Some(TlsFiles {
            cert_file: certs.join("admin.pem"),
            key_file: certs.join("admin.key"),
        })
    );
    assert_eq!(settings.log.output, LogOutput::Stdout);
}

/// spec: operations.md:OPS-001 partial
#[test]
fn reports_every_problem_in_one_pass() {
    let found = problems(
        r#"
[admin]
acounts_file = "typo.toml"

[relay.tcp_viewer]
enabled = true
listen = "relay.example:5901"

[limits]
relay_connections = "1000"
buffer_bytes = 10.0
waiting = 0

[timeouts]
handshake_secs = 121

[management]
listen = "127.0.0.1"

[extra]
key = 1
"#,
    );
    assert_eq!(
        found,
        [
            problem("config_missing_key", "admin.accounts_file"),
            problem("config_unknown_key", "admin.acounts_file"),
            problem("config_listen_invalid", "relay.tcp_viewer.listen"),
            problem("config_missing_key", "relay.tcp_viewer.allow"),
            problem("config_type_mismatch", "limits.relay_connections"),
            problem("config_value_out_of_range", "limits.waiting"),
            problem("config_type_mismatch", "limits.buffer_bytes"),
            problem("config_value_out_of_range", "timeouts.handshake_secs"),
            problem("config_listen_invalid", "management.listen"),
            problem("config_missing_key", "status.listen"),
            problem("config_unknown_key", "extra"),
        ]
    );
}

/// spec: operations.md:OPS-001 partial
#[test]
fn rejects_syntax_errors_and_duplicate_keys_with_one_diagnostic() {
    for text in [
        "[admin\naccounts_file = \"a.toml\"\n",
        "[admin]\naccounts_file = \"a.toml\"\naccounts_file = \"b.toml\"\n",
        "[admin]\naccounts_file = \"a.toml\"\n[admin]\n",
        "[limits]\nrelay_connections = 99999999999999999999\n",
    ] {
        assert_eq!(
            problems(text),
            [problem("config_syntax_error", "")],
            "{text:?}"
        );
    }
}

/// spec: operations.md:OPS-001 partial
#[test]
fn rejects_missing_unreadable_and_non_utf8_files() {
    let dir = temp_dir("unreadable");
    let missing = dir.join("missing.toml");
    let non_utf8 = dir.join("non-utf8.toml");
    std::fs::write(&non_utf8, [0x5b, 0xff, 0xfe, 0x5d]).expect("write test file");

    for path in [&missing, &non_utf8, &dir] {
        let diagnostics = config_file::load(path).expect_err("unreadable file must fail");
        let found: Vec<_> = diagnostics
            .iter()
            .map(|d| (d.error.code(), d.key.as_str()))
            .collect();
        assert_eq!(
            found,
            [("config_file_unreadable", "")],
            "{}",
            path.display()
        );
    }
    std::fs::remove_dir_all(&dir).expect("remove test dir");
}

#[test]
fn load_resolves_relative_paths_against_the_config_directory() {
    let dir = temp_dir("relative");
    let config = dir.join("relay.toml");
    std::fs::write(
        &config,
        with_required("[log]\noutput = \"logs/relay.log\"\n"),
    )
    .expect("write config");

    let settings = config_file::load(&config).expect("valid config");
    assert_eq!(
        settings.admin.accounts_file,
        dir.join("admin-accounts.toml")
    );
    assert_eq!(
        settings.log.output,
        LogOutput::File(dir.join("logs/relay.log"))
    );
    std::fs::remove_dir_all(&dir).expect("remove test dir");
}

/// spec: operations.md:OPS-001 partial
#[test]
fn checks_every_numeric_key_at_its_bounds() {
    type Getter = fn(&Settings) -> u64;
    let cases: [(&str, &str, i64, i64, u64, Getter); 31] = [
        (
            "admin.argon2",
            "memory_kib",
            19_456,
            1_048_576,
            19_456,
            |s| s.admin.argon2.memory_kib.into(),
        ),
        ("admin.argon2", "iterations", 2, 10, 2, |s| {
            s.admin.argon2.iterations.into()
        }),
        ("admin.argon2", "parallelism", 1, 16, 1, |s| {
            s.admin.argon2.parallelism.into()
        }),
        ("limits", "relay_connections", 2, 65_535, 1000, |s| {
            s.limits.relay_connections.into()
        }),
        ("limits", "admin_connections", 1, 1024, 64, |s| {
            s.limits.admin_connections.into()
        }),
        ("limits", "waiting", 1, 1000, 200, |s| {
            s.limits.waiting.into()
        }),
        ("limits", "buffer_bytes", 16_384, 4_194_304, 131_072, |s| {
            s.limits.buffer_bytes.into()
        }),
        (
            "limits",
            "ws_message_bytes",
            65_536,
            16_777_216,
            1_048_576,
            |s| s.limits.ws_message_bytes.into(),
        ),
        ("timeouts", "handshake_secs", 1, 120, 10, |s| {
            s.timeouts.handshake.as_secs()
        }),
        ("timeouts", "tls_upgrade_secs", 1, 120, 10, |s| {
            s.timeouts.tls_upgrade.as_secs()
        }),
        ("timeouts", "wait_secs", 10, 86_400, 3600, |s| {
            s.timeouts.wait.as_secs()
        }),
        ("timeouts", "connect_secs", 1, 120, 10, |s| {
            s.timeouts.connect.as_secs()
        }),
        ("timeouts", "close_secs", 1, 120, 10, |s| {
            s.timeouts.close.as_secs()
        }),
        ("timeouts", "shutdown_grace_secs", 0, 600, 30, |s| {
            s.timeouts.shutdown_grace.as_secs()
        }),
        ("keepalive", "tcp_idle_secs", 10, 3600, 60, |s| {
            s.keepalive.tcp_idle.as_secs()
        }),
        ("keepalive", "tcp_interval_secs", 1, 300, 10, |s| {
            s.keepalive.tcp_interval.as_secs()
        }),
        ("keepalive", "tcp_probes", 1, 20, 6, |s| {
            s.keepalive.tcp_probes.into()
        }),
        ("keepalive", "ws_ping_secs", 5, 300, 30, |s| {
            s.keepalive.ws_ping.as_secs()
        }),
        ("keepalive", "ws_pong_timeout_secs", 5, 300, 30, |s| {
            s.keepalive.ws_pong_timeout.as_secs()
        }),
        ("management.login_limit", "per_account", 1, 100, 5, |s| {
            s.management.login_limit.per_account.into()
        }),
        ("management.login_limit", "per_source", 1, 100, 20, |s| {
            s.management.login_limit.per_source.into()
        }),
        (
            "management.login_limit",
            "window_secs",
            60,
            86_400,
            900,
            |s| s.management.login_limit.window.as_secs(),
        ),
        (
            "management.login_limit",
            "lockout_secs",
            60,
            86_400,
            900,
            |s| s.management.login_limit.lockout.as_secs(),
        ),
        ("management.session", "idle_secs", 300, 28_800, 1800, |s| {
            s.management.session.idle.as_secs()
        }),
        (
            "management.session",
            "max_lifetime_secs",
            3600,
            259_200,
            43_200,
            |s| s.management.session.max_lifetime.as_secs(),
        ),
        ("dashboard", "poll_secs", 1, 60, 2, |s| {
            s.dashboard.poll.as_secs()
        }),
        ("dashboard", "query_timeout_secs", 1, 60, 5, |s| {
            s.dashboard.query_timeout.as_secs()
        }),
        ("recent_closed", "max_entries", 0, 10_000, 100, |s| {
            s.recent_closed.max_entries.into()
        }),
        ("recent_logs", "max_entries", 0, 10_000, 1000, |s| {
            s.recent_logs.max_entries.into()
        }),
        ("reload", "settle_secs", 1, 60, 5, |s| {
            s.reload.settle.as_secs()
        }),
        ("reload", "poll_secs", 5, 600, 30, |s| {
            s.reload.poll.as_secs()
        }),
    ];
    let defaults = parse_ok(REQUIRED);
    for (table, key, min, max, default, get) in cases {
        let path = format!("{table}.{key}");
        // Keep Lw ≤ L when L is at its minimum.
        let extra = if key == "relay_connections" {
            "waiting = 1\n"
        } else {
            ""
        };
        let text = |value: &str| with_required(&format!("[{table}]\n{key} = {value}\n{extra}"));

        assert_eq!(get(&defaults), default, "{path} default");
        for value in [min, max] {
            let expected = u64::try_from(value).expect("bounds are not negative");
            assert_eq!(
                get(&parse_ok(&text(&value.to_string()))),
                expected,
                "{path} = {value}"
            );
        }
        for value in [min - 1, max + 1] {
            assert_eq!(
                problems(&text(&value.to_string())),
                [problem("config_value_out_of_range", &path)],
                "{path} = {value}"
            );
        }
        for value in [format!("\"{min}\""), format!("{min}.0"), "true".to_owned()] {
            assert_eq!(
                problems(&text(&value)),
                [problem("config_type_mismatch", &path)],
                "{path} = {value}"
            );
        }
    }
}

/// spec: operations.md:OPS-001 partial
#[test]
fn checks_relations_between_values() {
    let at_limit = with_required(
        "[limits]\nrelay_connections = 300\nwaiting = 300\nbuffer_bytes = 16384\n\
         [management.session]\nidle_secs = 3600\nmax_lifetime_secs = 3600\n",
    );
    let settings = parse_ok(&at_limit);
    assert_eq!(settings.limits.waiting, 300);
    assert_eq!(settings.management.session.idle, secs(3600));

    // `initial_message_bytes` was removed in 2.0.0, so a v1 file that still
    // sets it is refused like any unknown key (config-v4 §3.1).
    let over = with_required(
        "[limits]\nrelay_connections = 300\nwaiting = 301\ninitial_message_bytes = 4096\nbuffer_bytes = 16384\n\
         [management.session]\nidle_secs = 3601\nmax_lifetime_secs = 3600\n",
    );
    assert_eq!(
        problems(&over),
        [
            problem("config_value_out_of_range", "limits.waiting"),
            problem("config_unknown_key", "limits.initial_message_bytes"),
            problem("config_relation_violated", "management.session.idle_secs"),
        ]
    );
}

/// spec: operations.md:OPS-001 partial
#[test]
fn applies_default_ports_only_to_tcp_entry_points() {
    let settings = parse_ok(&with_required(
        "[relay.tcp_viewer]\nenabled = true\nlisten = \"203.0.113.10\"\nallow = []\n\
         [relay.tcp_server]\nenabled = true\nlisten = \"[2001:db8::1]\"\nallow = []\n",
    ));
    assert_eq!(
        settings.relay.tcp_viewer.listen,
        Some(addr("203.0.113.10:5901"))
    );
    assert_eq!(
        settings.relay.tcp_server.listen,
        Some(addr("[2001:db8::1]:5500"))
    );

    let settings = parse_ok(&with_required(
        "[relay.tcp_viewer]\nenabled = true\nlisten = \"203.0.113.10:6000\"\nallow = []\n",
    ));
    assert_eq!(
        settings.relay.tcp_viewer.listen,
        Some(addr("203.0.113.10:6000"))
    );

    let found = problems(
        r#"
[admin]
accounts_file = "a.toml"

[relay.tcp_viewer]
listen = "2001:db8::1"

[relay.tcp_server]
listen = "203.0.113.10:0"

[relay.ws]
listen = "203.0.113.10"

[relay.wss]
listen = "[2001:db8::1]"

[management]
listen = "127.0.0.1"

[status]
listen = "localhost:18081"
"#,
    );
    assert_eq!(
        found,
        [
            problem("config_listen_invalid", "relay.tcp_viewer.listen"),
            problem("config_listen_invalid", "relay.tcp_server.listen"),
            problem("config_listen_invalid", "relay.ws.listen"),
            problem("config_listen_invalid", "relay.wss.listen"),
            problem("config_listen_invalid", "management.listen"),
            problem("config_listen_invalid", "status.listen"),
        ]
    );
}

/// spec: operations.md:OPS-001 partial
#[test]
fn rejects_listen_conflicts_after_default_ports() {
    // The disabled tcp_server shares the management address and is not checked.
    let found = problems(
        r#"
[admin]
accounts_file = "a.toml"

[relay.tcp_viewer]
enabled = true
listen = "127.0.0.1"
allow = []

[relay.tcp_server]
listen = "127.0.0.1:18081"

[management]
listen = "127.0.0.1:18081"

[status]
listen = "127.0.0.1:5901"
"#,
    );
    assert_eq!(found, [problem("config_listen_conflict", "status.listen")]);

    let found = problems(&with_required(
        "[relay.tcp_server]\nenabled = true\nlisten = \"127.0.0.1:18080\"\nallow = []\n",
    ));
    assert_eq!(
        found,
        [problem("config_listen_conflict", "management.listen")]
    );
}

/// spec: operations.md:OPS-038 partial
#[test]
fn requires_allow_list_only_for_enabled_entry_points() {
    let found = problems(&with_required(
        "[relay.tcp_viewer]\nenabled = true\n\
         [relay.ws]\nlisten = \"127.0.0.1:18090\"\n[relay.ws.viewer]\nenabled = true\n\
         [relay.wss]\nlisten = \"127.0.0.1:18091\"\n[relay.wss.viewer]\nenabled = true\nallow = []\n",
    ));
    assert_eq!(
        found,
        [
            problem("config_missing_key", "relay.tcp_viewer.listen"),
            problem("config_missing_key", "relay.tcp_viewer.allow"),
            problem("config_missing_key", "relay.ws.viewer.allow"),
            problem("config_missing_key", "relay.wss.cert_file"),
            problem("config_missing_key", "relay.wss.key_file"),
        ]
    );

    // Disabled entry points skip the required-key check.
    let settings = parse_ok(&with_required("[relay.tcp_server]\nenabled = false\n"));
    assert_eq!(settings.relay.tcp_server, EntryPointSettings::default());

    // Disabled entry points still get format checks.
    assert_eq!(
        problems(&with_required("[relay.tcp_server]\nallow = [\"*\"]\n")),
        [problem(
            "config_ip_item_invalid",
            "relay.tcp_server.allow[0]"
        )]
    );
}

/// spec: operations.md:OPS-038 partial
#[test]
fn accepts_an_empty_allow_list() {
    let settings = parse_ok(&with_required(
        "[relay.tcp_viewer]\nenabled = true\nlisten = \"0.0.0.0:15901\"\nallow = []\n",
    ));
    assert_eq!(settings.relay.tcp_viewer.allow, Some(AllowList::default()));
    assert_eq!(settings.warnings(), []);
}

/// spec: operations.md:OPS-038 partial
#[test]
fn accepts_items_covering_a_whole_family_with_warnings() {
    let settings = parse_ok(&with_required(
        r#"
[relay.tcp_viewer]
enabled = true
listen = "0.0.0.0:15901"
allow = ["0.0.0.0/0", "198.51.100.0/24", "::/0"]

[relay.tcp_server]
enabled = true
listen = "0.0.0.0:15902"
allow = ["0.0.0.0-255.255.255.255", "::-ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff"]

[relay.ws.viewer]
allow = ["0.0.0.0/1", "128.0.0.0/1"]

[mode1]
enabled = true
allow_targets = ["0.0.0.0/0:5900", "pc1.example:5900"]
"#,
    ));
    let source = |entry_point, text: &str| ConfigWarning::AllowAllSource {
        entry_point,
        item: IpItem::parse(text).expect("item"),
    };
    assert_eq!(
        settings.warnings(),
        [
            source(EntryPoint::TcpViewer, "0.0.0.0/0"),
            source(EntryPoint::TcpViewer, "::/0"),
            source(EntryPoint::TcpServer, "0.0.0.0-255.255.255.255"),
            source(
                EntryPoint::TcpServer,
                "::-ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff"
            ),
            ConfigWarning::AllowAllTarget {
                item: TargetItem::parse("0.0.0.0/0:5900").expect("target"),
            },
        ]
    );
}

/// spec: operations.md:OPS-067 partial
#[test]
fn warns_once_per_listener_and_whole_family_trusted_proxy_item() {
    let settings = parse_ok(&with_required(
        r#"
[relay.ws]
listen = "127.0.0.1:18090"
trusted_proxies = ["0.0.0.0/0", "::/0", "198.51.100.0/24"]
[relay.ws.viewer]
enabled = true
allow = []
[relay.ws.server]
enabled = true
allow = []

[relay.wss]
listen = "127.0.0.1:18443"
cert_file = "relay.pem"
key_file = "relay.key"
trusted_proxies = ["0.0.0.0-255.255.255.255", "::-ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff"]
[relay.wss.server]
enabled = true
allow = []
"#,
    ));
    let trust = |listener, text: &str| ConfigWarning::TrustAllProxies {
        listener,
        item: IpItem::parse(text).expect("item"),
    };
    assert_eq!(
        settings.warnings(),
        [
            ConfigWarning::PlaintextWsEnabled {
                listen: addr("127.0.0.1:18090"),
            },
            trust(ListenerKind::Ws, "0.0.0.0/0"),
            trust(ListenerKind::Ws, "::/0"),
            trust(ListenerKind::Wss, "0.0.0.0-255.255.255.255"),
            trust(
                ListenerKind::Wss,
                "::-ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff"
            ),
        ]
    );
    assert_eq!(trust(ListenerKind::Ws, "::/0").code(), "trust_all_proxies");
}

/// spec: operations.md:OPS-067 partial
#[test]
fn warns_for_disabled_proxy_lists_but_does_not_combine_partial_family_items() {
    let settings = parse_ok(&with_required(
        r#"
[relay.ws]
trusted_proxies = ["0.0.0.0/1", "128.0.0.0/1", "::/1", "8000::/1"]
[relay.wss]
trusted_proxies = ["::/0"]
"#,
    ));
    assert_eq!(
        settings.warnings(),
        [ConfigWarning::TrustAllProxies {
            listener: ListenerKind::Wss,
            item: IpItem::parse("::/0").expect("item"),
        }]
    );
}

/// spec: operations.md:OPS-100 partial
#[test]
fn deny_list_keeps_its_text_and_must_not_overlap_an_enabled_trusted_proxy() {
    // Omitted and empty lists deny nobody.
    assert!(parse_ok(REQUIRED).relay.deny.is_empty());
    let settings = parse_ok(&with_required(
        r#"
[relay.deny]
sources = ["203.0.113.9", "198.51.100.0/24", "2001:DB8::1-2001:db8::ff"]
"#,
    ));
    let texts: Vec<&str> = settings
        .relay
        .deny
        .entries()
        .iter()
        .map(|entry| entry.text())
        .collect();
    assert_eq!(
        texts,
        ["203.0.113.9", "198.51.100.0/24", "2001:DB8::1-2001:db8::ff"]
    );
    assert!(
        parse_ok(&with_required("[relay.deny]\nsources = []\n"))
            .relay
            .deny
            .is_empty()
    );

    let listeners = r#"
[relay.ws]
listen = "127.0.0.1:18090"
trusted_proxies = ["192.0.2.10"]
[relay.ws.viewer]
enabled = true
allow = []
[relay.wss]
trusted_proxies = ["198.51.100.0/24"]
"#;
    assert_eq!(
        problems(&with_required(&format!(
            "{listeners}\n[relay.deny]\nsources = [\"203.0.113.9\", \"192.0.2.0/24\"]\n"
        ))),
        [problem(
            "config_deny_overlaps_proxy",
            "relay.deny.sources[1]"
        )]
    );
    // The WSS listener has every role off, so its proxy list is not compared.
    let settings = parse_ok(&with_required(&format!(
        "{listeners}\n[relay.deny]\nsources = [\"198.51.100.7\"]\n"
    )));
    assert_eq!(settings.relay.deny.entries().len(), 1);
    assert_eq!(
        problems(&with_required(
            "[relay.deny]\nsources = [\"203.0.113.300\"]\n"
        ))[0]
            .1,
        "relay.deny.sources[0]"
    );
}

/// spec: operations.md:OPS-040 partial
#[test]
fn accepts_single_cidr_and_range_items_of_both_families() {
    let items = [
        "198.51.100.7",
        "198.51.100.0/24",
        "203.0.113.10-203.0.113.20",
        "2001:db8::1",
        "2001:db8::/32",
        "2001:db8::10-2001:db8::20",
    ];
    let list = items.map(|item| format!("\"{item}\"")).join(", ");
    let settings = parse_ok(&with_required(&format!(
        "[relay.tcp_viewer]\nenabled = true\nlisten = \"0.0.0.0:15901\"\nallow = [{list}]\n"
    )));
    assert_eq!(settings.relay.tcp_viewer.allow, Some(allow(&items)));
}

/// spec: operations.md:OPS-040 partial
#[test]
fn rejects_bad_ip_items_with_their_own_codes() {
    let found = problems(&with_required(
        r#"
[relay.tcp_viewer]
enabled = true
listen = "0.0.0.0:15901"
allow = [
    "203.0.113.20-203.0.113.10",
    "192.0.2.1-2001:db8::1",
    "192.0.2.1/24",
    "::ffff:192.0.2.1",
    "",
    "198.51.100.07",
    "198.51.100.0/24",
]
"#,
    ));
    assert_eq!(
        found,
        [
            problem("config_ip_range_reversed", "relay.tcp_viewer.allow[0]"),
            problem("config_ip_range_family_mixed", "relay.tcp_viewer.allow[1]"),
            problem("config_ip_item_invalid", "relay.tcp_viewer.allow[2]"),
            problem("config_ip_item_invalid", "relay.tcp_viewer.allow[3]"),
            problem("config_ip_item_invalid", "relay.tcp_viewer.allow[4]"),
            problem("config_ip_item_invalid", "relay.tcp_viewer.allow[5]"),
        ]
    );

    let found = problems(&with_required(
        "[relay.tcp_viewer]\nenabled = true\nlisten = \"0.0.0.0:15901\"\nallow = [\"192.0.2.1\", 7]\n",
    ));
    assert_eq!(
        found,
        [problem("config_type_mismatch", "relay.tcp_viewer.allow[1]")]
    );
}

#[test]
fn checks_origin_values_and_entry_point_specific_keys() {
    let found = problems(&with_required(
        r#"
[relay.tcp_viewer]
allowed_origins = ["https://viewer.example"]
cert_file = "a.pem"

[relay.ws.viewer]
allowed_origins = ["https://viewer.example", "null", "https://viewer.example/", "https://*.example"]
cert_file = "a.pem"
key_file = "a.key"
"#,
    ));
    assert_eq!(
        found,
        [
            problem("config_unknown_key", "relay.tcp_viewer.allowed_origins"),
            problem("config_unknown_key", "relay.tcp_viewer.cert_file"),
            problem(
                "config_origin_invalid",
                "relay.ws.viewer.allowed_origins[1]"
            ),
            problem(
                "config_origin_invalid",
                "relay.ws.viewer.allowed_origins[2]"
            ),
            problem(
                "config_origin_invalid",
                "relay.ws.viewer.allowed_origins[3]"
            ),
            problem("config_unknown_key", "relay.ws.viewer.cert_file"),
            problem("config_unknown_key", "relay.ws.viewer.key_file"),
        ]
    );
}

#[test]
fn checks_mode1_targets() {
    let found = problems(&with_required("[mode1]\nenabled = true\n"));
    assert_eq!(
        found,
        [problem("config_missing_key", "mode1.allow_targets")]
    );

    let found = problems(&with_required(
        r#"
[mode1]
allow_targets = [
    "192.0.2.20",
    "192.0.2.20:5905-5900",
    "[2001:db8::9-2001:db8::1]:5900",
    "*.example:5900",
    "192.0.2:5900",
    "pc1.example:5900",
]
"#,
    ));
    let expected: Vec<_> = (0..5)
        .map(|index| {
            problem(
                "config_target_item_invalid",
                &format!("mode1.allow_targets[{index}]"),
            )
        })
        .collect();
    assert_eq!(found, expected);

    let settings = parse_ok(&with_required(
        "[mode1]\nenabled = true\nallow_targets = []\n",
    ));
    assert_eq!(settings.mode1.allow_targets, Some(TargetPolicy::default()));
}

/// spec: operations.md:OPS-034 partial
#[test]
fn allows_plaintext_management_only_on_loopback() {
    let config = |management: &str| {
        format!(
            "[admin]\naccounts_file = \"a.toml\"\n[status]\nlisten = \"127.0.0.1:18081\"\n[management]\n{management}\n"
        )
    };
    for listen in ["127.0.0.1:18080", "127.10.0.1:18080", "[::1]:18080"] {
        let settings = parse_ok(&config(&format!("listen = \"{listen}\"")));
        assert_eq!(settings.management.listen, addr(listen));
        assert_eq!(settings.management.tls, None);
    }
    for listen in ["0.0.0.0:18080", "[::]:18080", "198.51.100.1:18080"] {
        assert_eq!(
            problems(&config(&format!("listen = \"{listen}\""))),
            [problem(
                "config_plaintext_management_not_loopback",
                "management.listen"
            )],
            "{listen}"
        );
    }
    assert_eq!(
        problems(&config(
            "listen = \"0.0.0.0:18443\"\ncert_file = \"admin.pem\""
        )),
        [problem("config_tls_pair_incomplete", "management.key_file")]
    );
    assert_eq!(
        problems(&config(
            "listen = \"0.0.0.0:18443\"\nkey_file = \"admin.key\""
        )),
        [problem(
            "config_tls_pair_incomplete",
            "management.cert_file"
        )]
    );
    let settings = parse_ok(&config(
        "listen = \"0.0.0.0:18443\"\ncert_file = \"admin.pem\"\nkey_file = \"admin.key\"",
    ));
    assert_eq!(
        settings.management.tls,
        Some(TlsFiles {
            cert_file: base_dir().join("admin.pem"),
            key_file: base_dir().join("admin.key"),
        })
    );
}

#[test]
fn warns_for_plaintext_ws_and_non_loopback_status() {
    let settings = parse_ok(
        r#"
[admin]
accounts_file = "a.toml"

[relay.ws]
listen = "127.0.0.1:18090"
[relay.ws.viewer]
enabled = true
allow = ["127.0.0.1"]

[management]
listen = "127.0.0.1:18080"

[status]
listen = "0.0.0.0:18081"
"#,
    );
    assert_eq!(
        settings.warnings(),
        [
            ConfigWarning::PlaintextWsEnabled {
                listen: addr("127.0.0.1:18090"),
            },
            ConfigWarning::StatusListenNotLoopback {
                listen: addr("0.0.0.0:18081"),
            },
        ]
    );
    let disabled = parse_ok(&with_required("[relay.ws]\nlisten = \"127.0.0.1:18090\"\n"));
    assert_eq!(disabled.warnings(), []);
}

#[test]
fn rejects_empty_paths_and_reads_log_output() {
    assert_eq!(
        problems(
            "[admin]\naccounts_file = \"\"\n[management]\nlisten = \"127.0.0.1:18080\"\n\
             [status]\nlisten = \"127.0.0.1:18081\"\n[log]\noutput = \"\"\n"
        ),
        [
            problem("config_value_out_of_range", "admin.accounts_file"),
            problem("config_value_out_of_range", "log.output"),
        ]
    );
    let output = |value: &str| {
        parse_ok(&with_required(&format!("[log]\noutput = '{value}'\n")))
            .log
            .output
    };
    assert_eq!(output("stdout"), LogOutput::Stdout);
    assert_eq!(
        output("./stdout"),
        LogOutput::File(base_dir().join("./stdout"))
    );
    let absolute = if cfg!(windows) {
        r"D:\logs\relay.log"
    } else {
        "/var/log/relay.log"
    };
    assert_eq!(output(absolute), LogOutput::File(PathBuf::from(absolute)));
}

#[test]
fn rejects_non_table_values_in_place_of_tables() {
    assert_eq!(
        problems(&format!("relay = 5\n{REQUIRED}")),
        [problem("config_type_mismatch", "relay")]
    );
    assert_eq!(
        problems(
            "[admin]\naccounts_file = \"a.toml\"\nargon2 = \"strong\"\n[management]\n\
             listen = \"127.0.0.1:18080\"\n[status]\nlisten = \"127.0.0.1:18081\"\n"
        ),
        [problem("config_type_mismatch", "admin.argon2")]
    );
}

/// spec: management.md:MGT-030 partial
/// spec: management.md:MGT-044 partial
#[test]
fn config_edit_is_opt_in_and_requires_a_boolean() {
    assert!(!parse_ok(REQUIRED).management.config_edit);
    let enabled = REQUIRED.replace(
        "listen = \"127.0.0.1:18080\"",
        "listen = \"127.0.0.1:18080\"\nconfig_edit = true",
    );
    assert!(parse_ok(&enabled).management.config_edit);
    assert_eq!(
        problems(&enabled.replace("config_edit = true", "config_edit = 1")),
        [problem("config_type_mismatch", "management.config_edit")],
    );
}

/// spec: management.md:MGT-028 partial
#[test]
fn candidate_presence_distinguishes_disabled_omissions_and_explicit_empty_lists() {
    let text = with_required(
        "[relay.ws.viewer]\nenabled = false\nallowed_origins = []\n\
         [relay.wss.viewer]\nenabled = false\n",
    );
    let candidate = vnc_relay_adapters::config_file::parse_candidate(text.as_bytes(), &base_dir())
        .unwrap_or_else(|diagnostics| panic!("{diagnostics:?}"));
    assert!(
        candidate
            .presence
            .keys
            .contains("relay.ws.viewer.allowed_origins")
    );
    assert!(
        !candidate
            .presence
            .keys
            .contains("relay.wss.viewer.allowed_origins")
    );
    assert!(!candidate.presence.keys.iter().any(|key| key.contains('[')));
    let items = vnc_relay_application::management::config::config_items(
        &candidate.settings,
        &candidate.presence,
    );
    let value = |key: &str| {
        &items
            .iter()
            .find(|item| item.key == key)
            .unwrap_or_else(|| panic!("missing {key}"))
            .value
    };
    assert_eq!(
        value("relay.ws.viewer.allowed_origins"),
        &vnc_relay_application::management::config::ConfigValue::Strings(vec![])
    );
    assert_eq!(
        value("relay.wss.viewer.allowed_origins"),
        &vnc_relay_application::management::config::ConfigValue::Null
    );
    let errors = vnc_relay_adapters::config_file::parse_candidate(&[0xff], &base_dir())
        .err()
        .unwrap_or_else(|| panic!("non UTF-8 unexpectedly accepted"));
    assert_eq!(errors.len(), 1);
    assert_eq!(
        errors[0].error,
        vnc_relay_application::settings::ConfigError::FileUnreadable
    );
    assert!(!errors[0].message.contains("ff"));
}

/// spec: operations.md:OPS-065 partial
#[test]
fn websocket_roles_share_one_listener_and_keep_independent_policies() {
    for listener in ["ws", "wss"] {
        for (viewer_enabled, server_enabled) in [(true, false), (false, true), (true, true)] {
            let tls = if listener == "wss" {
                "cert_file = 'tls/relay.pem'\nkey_file = 'tls/relay.key'\n"
            } else {
                ""
            };
            let text = with_required(&format!(
                "[relay.{listener}]\nlisten = '127.0.0.1:18090'\n{tls}\
                 [relay.{listener}.viewer]\nenabled = {viewer_enabled}\nallow = ['192.0.2.1']\n\
                 allowed_origins = ['https://viewer.example']\n\
                 [relay.{listener}.server]\nenabled = {server_enabled}\nallow = ['192.0.2.2']\n\
                 allowed_origins = ['https://server.example']\n"
            ));
            let settings = parse_ok(&text);
            let shared = if listener == "ws" {
                &settings.relay.ws
            } else {
                &settings.relay.wss
            };
            assert!(shared.enabled());
            assert_eq!(shared.listen, Some(addr("127.0.0.1:18090")));
            assert_eq!(shared.viewer.enabled, viewer_enabled);
            assert_eq!(shared.server.enabled, server_enabled);
            assert_eq!(shared.viewer.allow, Some(allow(&["192.0.2.1"])));
            assert_eq!(shared.server.allow, Some(allow(&["192.0.2.2"])));
            assert_eq!(
                shared.viewer.allowed_origins,
                [Origin::parse("https://viewer.example").expect("origin")]
            );
            assert_eq!(
                shared.server.allowed_origins,
                [Origin::parse("https://server.example").expect("origin")]
            );
            assert_eq!(shared.tls.is_some(), listener == "wss");
        }
    }
}

/// spec: operations.md:OPS-065 partial
#[test]
fn enabled_websocket_roles_require_role_allow_and_shared_listen_and_tls() {
    for listener in ["ws", "wss"] {
        for role in ["viewer", "server"] {
            let text = with_required(&format!("[relay.{listener}.{role}]\nenabled = true\n"));
            let mut expected = vec![
                problem(
                    "config_missing_key",
                    &format!("relay.{listener}.{role}.allow"),
                ),
                problem("config_missing_key", &format!("relay.{listener}.listen")),
            ];
            if listener == "wss" {
                expected.extend([
                    problem("config_missing_key", "relay.wss.cert_file"),
                    problem("config_missing_key", "relay.wss.key_file"),
                ]);
            }
            assert_eq!(problems(&text), expected);
            let supplied = text.replace("enabled = true", "enabled = true\nallow = []");
            expected.remove(0);
            assert_eq!(problems(&supplied), expected);
        }
    }
    let text = with_required(
        "[relay.wss]\nlisten = '127.0.0.1:18090'\ncert_file = 'cert.pem'\n\
         [relay.wss.server]\nenabled = true\nallow = []\n",
    );
    assert_eq!(
        problems(&text),
        [problem("config_missing_key", "relay.wss.key_file")]
    );
}

/// spec: operations.md:OPS-065 partial
#[test]
fn disabled_websocket_roles_and_listeners_validate_supplied_values() {
    for listener in ["ws", "wss"] {
        assert!(
            !parse_ok(&with_required(&format!(
                "[relay.{listener}.server]\nenabled = false\n"
            )))
            .relay
            .websocket(if listener == "ws" {
                vnc_relay_domain::entry_point::ListenerKind::Ws
            } else {
                vnc_relay_domain::entry_point::ListenerKind::Wss
            })
            .expect("websocket listener")
            .enabled()
        );
        for role in ["viewer", "server"] {
            for (field, value, code, suffix) in [
                ("enabled", "1", "config_type_mismatch", ""),
                ("allow", "'192.0.2.1'", "config_type_mismatch", ""),
                ("allow", "[1]", "config_type_mismatch", "[0]"),
                ("allow", "['*']", "config_ip_item_invalid", "[0]"),
                ("allowed_origins", "[false]", "config_type_mismatch", "[0]"),
                (
                    "allowed_origins",
                    "['null']",
                    "config_origin_invalid",
                    "[0]",
                ),
                (
                    "allowed_origins",
                    "['https://example:0']",
                    "config_origin_invalid",
                    "[0]",
                ),
            ] {
                assert_eq!(
                    problems(&with_required(&format!(
                        "[relay.{listener}.{role}]\n{field} = {value}\n"
                    ))),
                    [problem(
                        code,
                        &format!("relay.{listener}.{role}.{field}{suffix}")
                    )],
                );
            }
        }
        for value in ["'127.0.0.1'", "'127.0.0.1:0'", "'127.0.0.1:65536'"] {
            assert_eq!(
                problems(&with_required(&format!(
                    "[relay.{listener}]\nlisten = {value}\n"
                ))),
                [problem(
                    "config_listen_invalid",
                    &format!("relay.{listener}.listen")
                )]
            );
        }
    }
    for key in ["cert_file", "key_file"] {
        assert_eq!(
            problems(&with_required(&format!("[relay.wss]\n{key} = ''\n"))),
            [problem(
                "config_value_out_of_range",
                &format!("relay.wss.{key}")
            )]
        );
        assert_eq!(
            problems(&with_required(&format!("[relay.wss]\n{key} = false\n"))),
            [problem("config_type_mismatch", &format!("relay.wss.{key}"))]
        );
    }
}

/// spec: operations.md:OPS-065 partial
#[test]
fn websocket_listen_conflicts_are_checked_once_per_enabled_listener() {
    let text = with_required(
        "[relay.ws]\nlisten = '127.0.0.1:18090'\n\
         [relay.ws.viewer]\nenabled = true\nallow = []\n\
         [relay.ws.server]\nenabled = true\nallow = []\n\
         [relay.wss]\nlisten = '127.0.0.1:18090'\ncert_file = 'cert.pem'\nkey_file = 'key.pem'\n\
         [relay.wss.server]\nenabled = true\nallow = []\n",
    );
    assert_eq!(
        problems(&text),
        [problem("config_listen_conflict", "relay.wss.listen")]
    );
    parse_ok(&text.replace(
        "[relay.wss.server]\nenabled = true",
        "[relay.wss.server]\nenabled = false",
    ));
    let text = with_required(
        "[relay.ws]\nlisten = '127.0.0.1:18080'\n\
         [relay.ws.server]\nenabled = true\nallow = []\n",
    );
    assert_eq!(
        problems(&text),
        [problem("config_listen_conflict", "management.listen")]
    );
}

/// spec: operations.md:OPS-066 partial
#[test]
fn rejects_v3_websocket_tables_and_accepts_the_migrated_viewer_settings() {
    for table in ["ws_viewer", "wss_viewer"] {
        let text = with_required(&format!(
            "[relay.{table}]\nenabled = false\nlisten = '127.0.0.1:18090'\n\
             allow = ['192.0.2.1']\nallowed_origins = ['https://viewer.example']\n"
        ));
        assert_eq!(
            problems(&text),
            [problem("config_unknown_key", &format!("relay.{table}"))]
        );
    }
    for listener in ["ws", "wss"] {
        let tls = if listener == "wss" {
            "cert_file = 'cert.pem'\nkey_file = 'key.pem'\n"
        } else {
            ""
        };
        let settings = parse_ok(&with_required(&format!(
            "[relay.{listener}]\nlisten = '127.0.0.1:18090'\n{tls}\
             [relay.{listener}.viewer]\nenabled = true\nallow = ['192.0.2.1']\n\
             allowed_origins = ['https://viewer.example']\n"
        )));
        let shared = if listener == "ws" {
            settings.relay.ws
        } else {
            settings.relay.wss
        };
        assert!(shared.viewer.enabled);
        assert!(!shared.server.enabled);
        assert_eq!(shared.listen, Some(addr("127.0.0.1:18090")));
        assert_eq!(shared.viewer.allow, Some(allow(&["192.0.2.1"])));
        assert_eq!(
            shared.viewer.allowed_origins,
            [Origin::parse("https://viewer.example").expect("origin")]
        );
    }
}

/// spec: operations.md:OPS-065 partial
#[test]
fn rejects_keys_in_the_wrong_listener_or_role_table() {
    for (table, key, value) in [
        ("relay.ws", "enabled", "false"),
        ("relay.ws", "allow", "[]"),
        ("relay.ws", "allowed_origins", "[]"),
        ("relay.ws", "cert_file", "'cert.pem'"),
        ("relay.ws", "key_file", "'key.pem'"),
        ("relay.wss", "enabled", "false"),
        ("relay.wss", "allow", "[]"),
        ("relay.wss", "allowed_origins", "[]"),
        ("relay.tcp_viewer", "trusted_proxies", "[]"),
        ("relay.tcp_server", "trusted_proxies", "[]"),
    ] {
        assert_eq!(
            problems(&with_required(&format!("[{table}]\n{key} = {value}\n"))),
            [problem("config_unknown_key", &format!("{table}.{key}"))]
        );
    }
    for table in [
        "relay.ws.viewer",
        "relay.ws.server",
        "relay.wss.viewer",
        "relay.wss.server",
    ] {
        for key in ["listen", "cert_file", "key_file", "trusted_proxies"] {
            assert_eq!(
                problems(&with_required(&format!(
                    "[{table}]\n{key} = 'not-a-role-key'\n"
                ))),
                [problem("config_unknown_key", &format!("{table}.{key}"))]
            );
        }
    }
}

/// spec: operations.md:OPS-067 partial
#[test]
fn trusted_proxies_use_the_ip_item_grammar_even_on_disabled_listeners() {
    for listener in ["ws", "wss"] {
        let settings = parse_ok(&with_required(&format!(
            "[relay.{listener}]\ntrusted_proxies = ['192.0.2.1', '198.51.100.0/24', '2001:db8::1-2001:db8::9']\n"
        )));
        let shared = if listener == "ws" {
            settings.relay.ws
        } else {
            settings.relay.wss
        };
        assert!(!shared.enabled());
        assert_eq!(
            shared.trusted_proxies,
            allow(&["192.0.2.1", "198.51.100.0/24", "2001:db8::1-2001:db8::9"])
        );
        for (value, code, suffix) in [
            ("[]", "", ""),
            ("['192.0.2.9-192.0.2.1']", "config_ip_range_reversed", "[0]"),
            (
                "['192.0.2.1-2001:db8::1']",
                "config_ip_range_family_mixed",
                "[0]",
            ),
            ("['192.0.2.1/24']", "config_ip_item_invalid", "[0]"),
            ("['::ffff:c000:201']", "config_ip_item_invalid", "[0]"),
            ("['192.0.2.1 ']", "config_ip_item_invalid", "[0]"),
            ("[7]", "config_type_mismatch", "[0]"),
            ("'192.0.2.1'", "config_type_mismatch", ""),
        ] {
            let text = with_required(&format!("[relay.{listener}]\ntrusted_proxies = {value}\n"));
            if code.is_empty() {
                let settings = parse_ok(&text);
                assert!(settings.relay.ws.trusted_proxies.items().is_empty());
                assert!(settings.relay.wss.trusted_proxies.items().is_empty());
            } else {
                assert_eq!(
                    problems(&text),
                    [problem(
                        code,
                        &format!("relay.{listener}.trusted_proxies{suffix}")
                    )]
                );
            }
        }
    }
}

/// spec: operations.md:OPS-068 partial
#[test]
fn recent_logs_defaults_and_integer_bounds_are_enforced() {
    assert_eq!(parse_ok(REQUIRED).recent_logs.max_entries, 1000);
    for max_entries in [0, 10_000] {
        assert_eq!(
            parse_ok(&with_required(&format!(
                "[recent_logs]\nmax_entries = {max_entries}\n"
            )))
            .recent_logs
            .max_entries,
            max_entries
        );
    }
    for (value, code) in [
        ("-1", "config_value_out_of_range"),
        ("10001", "config_value_out_of_range"),
        ("'1000'", "config_type_mismatch"),
        ("1000.0", "config_type_mismatch"),
        ("true", "config_type_mismatch"),
    ] {
        assert_eq!(
            problems(&with_required(&format!(
                "[recent_logs]\nmax_entries = {value}\n"
            ))),
            [problem(code, "recent_logs.max_entries")]
        );
    }
}

/// spec: operations.md:OPS-092 partial
#[test]
fn metrics_enabled_defaults_false_and_requires_a_boolean() {
    assert!(!parse_ok(REQUIRED).metrics.enabled);
    assert!(!parse_ok(&with_required("[metrics]\n")).metrics.enabled);
    for enabled in [false, true] {
        assert_eq!(
            parse_ok(&with_required(&format!("[metrics]\nenabled = {enabled}\n")))
                .metrics
                .enabled,
            enabled
        );
    }
    for value in ["'yes'", "1"] {
        assert_eq!(
            problems(&with_required(&format!("[metrics]\nenabled = {value}\n"))),
            [problem("config_type_mismatch", "metrics.enabled")]
        );
    }
    assert_eq!(
        problems(&with_required("[metrics]\nunknown = true\n")),
        [problem("config_unknown_key", "metrics.unknown")]
    );
    assert_eq!(
        problems(&format!("metrics = true\n{REQUIRED}")),
        [problem("config_type_mismatch", "metrics")]
    );
}

/// spec: operations.md:OPS-095 partial
#[test]
fn ip_info_paths_are_optional_strings_relative_to_the_config_directory() {
    assert_eq!(parse_ok(REQUIRED).ip_info, IpInfoSettings::default());
    assert_eq!(
        parse_ok(&with_required("[ip_info]\n")).ip_info,
        IpInfoSettings::default()
    );
    let same = parse_ok(&with_required(
        "[ip_info]\ncountry_db = \"ipdb/ipinfo_lite.mmdb\"\nasn_db = \"ipdb/ipinfo_lite.mmdb\"\n",
    ));
    let resolved = base_dir().join("ipdb/ipinfo_lite.mmdb");
    assert_eq!(
        same.ip_info,
        IpInfoSettings {
            country_db: Some(resolved.clone()),
            asn_db: Some(resolved),
        }
    );
    let only_asn = parse_ok(&with_required("[ip_info]\nasn_db = \"asn.mmdb\"\n"));
    assert_eq!(only_asn.ip_info.country_db, None);
    assert_eq!(only_asn.ip_info.asn_db, Some(base_dir().join("asn.mmdb")));
    assert_eq!(
        problems(&with_required("[ip_info]\ncountry_db = \"\"\nasn_db = 3\n")),
        [
            problem("config_value_out_of_range", "ip_info.country_db"),
            problem("config_type_mismatch", "ip_info.asn_db"),
        ]
    );
    assert_eq!(
        problems(&with_required("[ip_info]\ncity_db = \"city.mmdb\"\n")),
        [problem("config_unknown_key", "ip_info.city_db")]
    );
}

/// spec: operations.md:OPS-065 partial
#[test]
fn nested_listener_and_role_tables_require_table_values() {
    for (text, key) in [
        ("[relay]\nws = false\n", "relay.ws"),
        ("[relay]\nwss = []\n", "relay.wss"),
        ("[relay.ws]\nviewer = false\n", "relay.ws.viewer"),
        ("[relay.ws]\nserver = 'disabled'\n", "relay.ws.server"),
        ("[relay.wss]\nviewer = []\n", "relay.wss.viewer"),
        ("[relay.wss]\nserver = 0\n", "relay.wss.server"),
    ] {
        assert_eq!(
            problems(&with_required(text)),
            [problem("config_type_mismatch", key)]
        );
    }
}

/// spec: operations.md:OPS-066 partial
#[test]
fn even_empty_v3_websocket_tables_are_unknown() {
    assert_eq!(
        problems(&with_required("[relay.ws_viewer]\n[relay.wss_viewer]\n")),
        [
            problem("config_unknown_key", "relay.ws_viewer"),
            problem("config_unknown_key", "relay.wss_viewer"),
        ]
    );
}

/// spec: operations.md:OPS-070 partial
#[test]
fn ticket_tables_check_defaults_required_keys_types_and_byte_bounds() {
    let default = parse_ok(REQUIRED).relay.ticket;
    assert!(!default.viewer.enabled && !default.server.enabled);
    assert_eq!(default.viewer.max_lifetime, secs(60));
    assert!(default.viewer.keys.is_empty());
    for role in ["viewer", "server"] {
        let table = format!("relay.ticket.{role}");
        for missing in ["issuer", "relay_host", "public_keys_file"] {
            let fields: String = [
                ("issuer", "\"issuer.example\""),
                ("relay_host", "\"relay.example\""),
                ("public_keys_file", "\"keys/public.jwks\""),
            ]
            .into_iter()
            .filter(|(key, _)| *key != missing)
            .map(|(key, value)| format!("{key} = {value}\n"))
            .collect();
            assert_eq!(
                problems(&with_required(&format!(
                    "[{table}]\nenabled = true\n{fields}"
                ))),
                [problem("config_missing_key", &format!("{table}.{missing}"))]
            );
        }
        for (value, valid) in [(9, false), (10, true), (600, true), (601, false)] {
            let text = with_required(&format!("[{table}]\nmax_lifetime_secs = {value}\n"));
            if valid {
                let settings = parse_ok(&text);
                let ticket = if role == "viewer" {
                    &settings.relay.ticket.viewer
                } else {
                    &settings.relay.ticket.server
                };
                assert_eq!(ticket.max_lifetime, secs(value));
            } else {
                assert_eq!(
                    problems(&text),
                    [problem(
                        "config_value_out_of_range",
                        &format!("{table}.max_lifetime_secs")
                    )]
                );
            }
        }
        for key in ["issuer", "relay_host"] {
            for value in ["".to_owned(), "é".repeat(129)] {
                assert_eq!(
                    problems(&with_required(&format!("[{table}]\n{key} = \"{value}\"\n"))),
                    [problem(
                        "config_value_out_of_range",
                        &format!("{table}.{key}")
                    )]
                );
            }
            parse_ok(&with_required(&format!(
                "[{table}]\n{key} = \"{}\"\n",
                "é".repeat(128)
            )));
        }
        let invalid = with_required(&format!(
            "[{table}]\nenabled = 1\nissuer = false\nrelay_host = []\npublic_keys_file = 7\nmax_lifetime_secs = \"60\"\nunknown = true\n"
        ));
        assert_eq!(problems(&invalid).len(), 6);
        assert_eq!(
            problems(&with_required(&format!(
                "[{table}]\npublic_keys_file = \"\"\n"
            ))),
            [problem(
                "config_value_out_of_range",
                &format!("{table}.public_keys_file")
            )]
        );
    }
    let settings = parse_ok(&with_required(
        "[relay.ticket.viewer]\nenabled = true\nissuer = \"issuer.example\"\nrelay_host = \"relay.example\"\npublic_keys_file = \"keys/viewer.jwks\"\n",
    ));
    assert_eq!(
        settings.relay.ticket.viewer.public_keys_file,
        Some(base_dir().join("keys/viewer.jwks"))
    );
    assert!(settings.relay.ticket.viewer.keys.is_empty());
    assert_eq!(
        problems(&with_required("[relay.ticket]\nunknown = true")),
        [problem("config_unknown_key", "relay.ticket.unknown")]
    );
}

#[test]
fn every_bad_array_element_is_reported() {
    let text = with_required(
        "[relay.tcp_viewer]\nallow = [42, \"not-an-ip\"]\n[relay.ws.viewer]\nallowed_origins = [1, \"bad\"]\n[mode1]\nallow_targets = [true, \"x\"]\n",
    );
    assert_eq!(
        problems(&text),
        [
            problem("config_type_mismatch", "relay.tcp_viewer.allow[0]"),
            problem("config_ip_item_invalid", "relay.tcp_viewer.allow[1]"),
            problem("config_type_mismatch", "relay.ws.viewer.allowed_origins[0]"),
            problem(
                "config_origin_invalid",
                "relay.ws.viewer.allowed_origins[1]"
            ),
            problem("config_type_mismatch", "mode1.allow_targets[0]"),
            problem("config_target_item_invalid", "mode1.allow_targets[1]"),
        ]
    );
}

#[test]
fn a_mistyped_parent_table_adds_no_missing_key() {
    assert_eq!(
        problems(
            "management = 1\n[admin]\naccounts_file = 'a.toml'\n[status]\nlisten = '127.0.0.1:18081'\n"
        ),
        [problem("config_type_mismatch", "management")]
    );
    assert_eq!(
        problems("admin = 1\nstatus = []\n[management]\nlisten = '127.0.0.1:18080'\n"),
        [
            problem("config_type_mismatch", "admin"),
            problem("config_type_mismatch", "status"),
        ]
    );
}

#[test]
fn listen_conflicts_are_reported_beside_unrelated_errors() {
    assert_eq!(
        problems(
            "[admin]\naccounts_file = 'a.toml'\n[management]\nlisten = '127.0.0.1:18080'\n[management.session]\nidle_secs = true\n[status]\nlisten = '127.0.0.1:18080'\n"
        ),
        [
            problem("config_type_mismatch", "management.session.idle_secs"),
            problem("config_listen_conflict", "status.listen"),
        ]
    );
}

#[cfg(windows)]
#[test]
fn drive_relative_path_values_are_refused() {
    assert_eq!(
        problems(
            "[admin]\naccounts_file = 'C:accounts.toml'\n[management]\nlisten = '127.0.0.1:18080'\n[status]\nlisten = '127.0.0.1:18081'\n[log]\noutput = 'D:relay.log'\n"
        ),
        [
            problem("config_value_out_of_range", "admin.accounts_file"),
            problem("config_value_out_of_range", "log.output"),
        ]
    );
    // A rooted value takes the drive of the config directory.
    let settings = parse_ok(&with_required(
        r"[log]
output = '\logs\relay.log'
",
    ));
    assert_eq!(
        settings.log.output,
        LogOutput::File(PathBuf::from(r"C:\logs\relay.log"))
    );
}

#[test]
fn log_output_must_not_be_a_file_the_relay_reads() {
    let dir = temp_dir("log-alias");
    std::fs::create_dir(dir.join("sub")).unwrap_or_else(|error| panic!("create sub: {error}"));
    let config = dir.join("relay.toml");
    let write = |path: &std::path::Path, text: &str| {
        std::fs::write(path, text)
            .unwrap_or_else(|error| panic!("write {}: {error}", path.display()));
    };
    for name in [
        "accounts.toml",
        "keys.jwks",
        "geo.mmdb",
        "cert.pem",
        "key.pem",
    ] {
        write(&dir.join(name), "input");
    }
    std::fs::hard_link(dir.join("accounts.toml"), dir.join("linked.log"))
        .unwrap_or_else(|error| panic!("hard link: {error}"));
    #[cfg(unix)]
    std::os::unix::fs::symlink(dir.join("accounts.toml"), dir.join("symlinked.log"))
        .unwrap_or_else(|error| panic!("symlink: {error}"));
    let text = |output: &str| {
        format!(
            "[admin]\naccounts_file = 'accounts.toml'\n[management]\nlisten = '127.0.0.1:18080'\ncert_file = 'cert.pem'\nkey_file = 'key.pem'\n[status]\nlisten = '127.0.0.1:18081'\n[relay.ticket.viewer]\npublic_keys_file = 'keys.jwks'\n[ip_info]\nasn_db = 'geo.mmdb'\ncountry_db = 'missing.mmdb'\n[log]\noutput = '{output}'\n"
        )
    };
    let mut outputs = vec![
        "relay.toml",
        "./sub/../relay.toml",
        "accounts.toml",
        "sub/../keys.jwks",
        "cert.pem",
        "key.pem",
        "geo.mmdb",
        "missing.mmdb",
        "linked.log",
    ];
    if cfg!(windows) {
        outputs.extend(["RELAY.TOML", "MISSING.MMDB"]);
    } else {
        outputs.push("symlinked.log");
    }
    for output in outputs {
        write(&config, &text(output));
        for diagnostics in [
            config_file::load(&config).err(),
            config_file::load_candidate(&config).err(),
        ] {
            let diagnostics = diagnostics.unwrap_or_else(|| panic!("{output} must be refused"));
            assert_eq!(
                diagnostics
                    .iter()
                    .map(|d| (d.error.code(), d.key.as_str()))
                    .collect::<Vec<_>>(),
                [("config_value_out_of_range", "log.output")],
                "{output}"
            );
        }
    }
    for output in ["relay.log", "sub/accounts.toml"] {
        write(&config, &text(output));
        assert!(config_file::load(&config).is_ok(), "{output}");
    }
    std::fs::remove_dir_all(&dir).unwrap_or_else(|error| panic!("clean: {error}"));
}
