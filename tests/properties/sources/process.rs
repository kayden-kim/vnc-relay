// attach: tests/sources.rs
//! FV-148 and FV-153 against real `serve` processes: config reloads keep the
//! statistics, a new process starts empty, and unusable databases never stop
//! readiness.

use super::*;

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

const BOTH: &str = "[ip_info]\ncountry_db = \"ipdb/country.mmdb\"\nasn_db = \"ipdb/asn.mmdb\"\n";

fn start_counting(name: &str) -> Server {
    Server::start_with_config_transform(name, None, false, |config, dir| {
        write_db(dir, "country.mmdb", &country_db("KR"));
        write_db(dir, "asn.mmdb", &asn_db());
        proxied(config, BOTH)
    })
}

/// Opens and drops `count` proxied clients and waits until they are counted.
fn clients(server: &Server, admin: &Admin, rng: &mut Rng, aborted: &mut u64, count: u64) {
    for _ in 0..count {
        let client = format!("198.51.100.{}", 1 + rng.below(4));
        let (status, stream) = ws_from(server, &client);
        assert_eq!(status, 101, "{client}");
        drop(stream);
    }
    *aborted += count;
    live::wait_for("clients counted", LIMIT, || {
        sources(server, admin)["totals"]["aborted"] == *aborted
    });
}

fn applied(server: &Server) -> usize {
    log_events(server)
        .iter()
        .filter(|event| event["event"] == "reload_applied")
        .count()
}

/// What a reload must leave alone.
fn kept(body: &Value) -> [Value; 5] {
    [
        body["stored"].clone(),
        body["dropped_before"].clone(),
        body["totals"].clone(),
        body["addresses"]["items"].clone(),
        body["countries"].clone(),
    ]
}

#[test]
fn fv_sources_process_reload_keeps_events_and_restart_clears() {
    let cases: u64 = if crate::fv::extended() { 3 } else { 1 };
    for seed in 0..cases {
        let mut rng = Rng::new(seed + 1);
        let server = start_counting("fv-sources-reload");
        let admin = server.login();
        let mut aborted = 0;
        let count = 2 + rng.below(4);
        clients(&server, &admin, &mut rng, &mut aborted, count);
        let mut limit = 16;
        for round in 0..3 {
            let before = kept(&sources(&server, &admin));
            let reloads = applied(&server);
            let next = if limit == 16 { 9 + rng.below(7) } else { 16 };
            let text = server.config_text().replace(
                &format!("relay_connections = {limit}\n"),
                &format!("relay_connections = {next}\n"),
            );
            limit = next;
            server.config_write(text);
            live::wait_for("config reloaded", Duration::from_secs(30), || {
                applied(&server) == reloads + 1
            });
            let after = kept(&sources(&server, &admin));
            assert_eq!(after, before, "seed {seed} round {round}: reload");
            crate::fv::hit("148");
            let count = 1 + rng.below(3);
            clients(&server, &admin, &mut rng, &mut aborted, count);
            assert_eq!(sources(&server, &admin)["totals"]["attempts"], aborted);
        }
        drop(server);
        let restarted = start_counting("fv-sources-restart");
        let admin = restarted.login();
        let body = sources(&restarted, &admin);
        assert_eq!(body["stored"], 0, "seed {seed}");
        assert_eq!(body["dropped_before"], Value::Null);
        assert_eq!(body["addresses"], json!({"total": 0, "items": []}));
        assert_eq!(body["countries"], json!({"total": 0, "items": []}));
        assert_eq!(body["asns"], json!({"total": 0, "items": []}));
        crate::fv::hit("148");
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum File {
    Good,
    Missing,
    Directory,
    Garbage,
    Truncated,
    OtherFields,
    TooLarge,
}

impl File {
    fn create(self, dir: &Path, name: &str, country: bool, rng: &mut Rng) {
        let good = if country { country_db("KR") } else { asn_db() };
        match self {
            Self::Good => write_db(dir, name, &good),
            Self::Missing => live::must(fs::create_dir_all(dir.join("ipdb"))),
            Self::Directory => live::must(fs::create_dir_all(dir.join("ipdb").join(name))),
            Self::Garbage => {
                let bytes: Vec<u8> = (0..1 + rng.below(400))
                    .map(|_| rng.below(256) as u8)
                    .collect();
                write_db(dir, name, &bytes);
            }
            Self::Truncated => {
                let length = 1 + rng.below(good.len() as u64 / 2) as usize;
                write_db(dir, name, &good[..length]);
            }
            Self::OtherFields => {
                // An ASN file for the country key and the other way round.
                let other = if country { asn_db() } else { country_db("KR") };
                write_db(dir, name, &other);
            }
            Self::TooLarge => {
                live::must(fs::create_dir_all(dir.join("ipdb")));
                let file = live::must(fs::File::create(dir.join("ipdb").join(name)));
                live::must(file.set_len(256 * 1024 * 1024 + 1));
            }
        }
    }

    fn reason(self) -> Option<&'static str> {
        match self {
            Self::Good => None,
            Self::Missing | Self::Directory => Some("file_unreadable"),
            Self::Garbage | Self::Truncated => Some("invalid_format"),
            Self::OtherFields => Some("unsupported_data"),
            Self::TooLarge => Some("file_too_large"),
        }
    }
}

#[test]
fn fv_ipdb_process_becomes_ready_with_unusable_databases() {
    let mut cases = vec![
        (File::Missing, File::Garbage),
        (File::Directory, File::TooLarge),
        (File::Truncated, File::OtherFields),
        (File::OtherFields, File::Good),
        (File::TooLarge, File::Missing),
        (File::Good, File::Directory),
    ];
    if crate::fv::extended() {
        cases.extend([
            (File::Garbage, File::Truncated),
            (File::Missing, File::Missing),
            (File::TooLarge, File::TooLarge),
        ]);
    }
    for (seed, (country, asn)) in cases.into_iter().enumerate() {
        let mut rng = Rng::new(seed as u64 + 50);
        let server = Server::start_with_config_transform(
            "fv-sources-startup",
            None,
            false,
            |config, dir| {
                country.create(dir, "country.mmdb", true, &mut rng);
                asn.create(dir, "asn.mmdb", false, &mut rng);
                proxied(config, BOTH)
            },
        );
        // `start` returned, so `/readyz` answered 200.
        let startup = startup_db_events(&server);
        let expected: Vec<(Value, Value, Value)> = [("country_db", country), ("asn_db", asn)]
            .into_iter()
            .map(|(key, file)| {
                let event = if file.reason().is_some() {
                    "ip_db_unavailable"
                } else {
                    "ip_db_loaded"
                };
                (
                    json!(event),
                    json!(format!("ip_info.{key}")),
                    file.reason().map_or(Value::Null, |reason| json!(reason)),
                )
            })
            .collect();
        assert_eq!(
            startup
                .iter()
                .map(|event| (
                    event["event"].clone(),
                    event["config_key"].clone(),
                    event["reason"].clone()
                ))
                .collect::<Vec<_>>(),
            expected,
            "{country:?} {asn:?}"
        );
        let admin = server.login();
        let body = sources(&server, &admin);
        for (key, file) in [("country", country), ("asn", asn)] {
            let db = &body["databases"][key];
            match file.reason() {
                Some(reason) => {
                    assert_eq!(db["state"], "unavailable", "{key} {file:?}");
                    assert_eq!(db["error"], reason, "{key} {file:?}");
                    assert_eq!(db["loaded_at"], Value::Null, "{key} {file:?}");
                }
                None => assert_eq!(db["state"], "loaded", "{key}"),
            }
        }
        // The relay serves connections without the missing information.
        let (status, stream) = ws_from(&server, "198.51.100.7");
        assert_eq!(status, 101);
        drop(stream);
        let mut body = Value::Null;
        live::wait_for("client counted", LIMIT, || {
            body = sources(&server, &admin);
            body["totals"]["aborted"] == 1
        });
        let item = &body["addresses"]["items"][0];
        assert_eq!(item["country"].is_null(), country != File::Good);
        assert_eq!(item["asn"].is_null(), asn != File::Good);
        crate::fv::hit("153 153/B1");
    }
}
