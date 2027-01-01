// attach: tests/metrics.rs
//! FV-135 and FV-138 over the real process: the management metrics API, the
//! management summary and `/metrics` read one set of numbers, and the history
//! has its first point before the server says it is ready.

use super::*;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, bound: u64) -> u64 {
        self.next() % bound
    }
}

/// The JSON metrics as Prometheus series. Histograms become `_count` and
/// `_sum`. Values that move by themselves, and the admin connection count
/// that the scrape itself does not hold, are left out.
fn json_series(body: &Value) -> BTreeMap<Series, f64> {
    let mut series = BTreeMap::new();
    for metric in body["metrics"].as_array().expect("metrics") {
        let name = metric["name"].as_str().expect("name");
        if name.starts_with("process.") || name == "vnc_relay.admin_connection.usage" {
            continue;
        }
        let mut prometheus = name.replace('.', "_");
        match metric["unit"].as_str().expect("unit") {
            "s" => prometheus.push_str("_seconds"),
            "By" => prometheus.push_str("_bytes"),
            _ => {}
        }
        if metric["type"] == "counter" {
            prometheus.push_str("_total");
        }
        for point in metric["points"].as_array().expect("points") {
            let mut labels: Vec<(String, String)> = point["attributes"]
                .as_object()
                .expect("attributes")
                .iter()
                .map(|(key, value)| {
                    (
                        key.replace('.', "_"),
                        value.as_str().expect("attribute").to_owned(),
                    )
                })
                .collect();
            labels.sort();
            if metric["type"] == "histogram" {
                for part in ["count", "sum"] {
                    series.insert(
                        (format!("{prometheus}_{part}"), labels.clone()),
                        point[part].as_f64().expect("histogram"),
                    );
                }
            } else {
                series.insert(
                    (prometheus.clone(), labels),
                    point["value"].as_f64().expect("value"),
                );
            }
        }
    }
    series
}

/// The comparable part of the `/metrics` text.
fn scraped_series(text: &str) -> BTreeMap<Series, f64> {
    text_series(text)
        .into_iter()
        .filter(|((name, _), _)| {
            name != "target_info"
                && !name.starts_with("process_")
                && name != "vnc_relay_admin_connection_usage"
                && !name.ends_with("_bucket")
        })
        .collect()
}

/// Total of the points of one JSON metric whose labels include `wanted`.
fn total(series: &BTreeMap<Series, f64>, name: &str, wanted: &[(&str, &str)]) -> f64 {
    family(series, name)
        .iter()
        .filter(|(labels, _)| {
            wanted.iter().all(|(key, value)| {
                labels
                    .iter()
                    .any(|(label, actual)| label == key && actual == value)
            })
        })
        .map(|(_, value)| value)
        .sum()
}

/// The newest history point is no later than readiness.
fn check_first_point(server: &Server, body: &Value) {
    let ready = events(server)
        .iter()
        .find(|event| event["event"] == "server_ready")
        .and_then(|event| event["ts"].as_str())
        .expect("server_ready")
        .to_owned();
    let points = body["history"]["points"].as_array().expect("points");
    let first = points.first().expect("a point right after start");
    assert_eq!(first["seq"], 0, "{points:?}");
    let at = first["at"].as_str().expect("at");
    // Both are RFC 3339 UTC in one format, so text order is time order.
    assert_eq!(at.len(), ready.len(), "{at} {ready}");
    assert!(at <= ready.as_str(), "first point {at} after ready {ready}");
}

#[test]
fn fv_metrics_process_views_read_one_set_of_numbers() {
    let cases = if crate::fv::extended() { 12 } else { 4 };
    for seed in 0..cases {
        let mut rng = Rng(0x1350_0000 + seed);
        // The first two seeds cover both settings of `metrics.enabled`.
        let enabled = seed % 2 == 0;
        let name = format!("fv-views-{seed}");
        let server = if enabled {
            Server::start_custom(&name, None, false, METRICS_ON)
        } else {
            Server::start(&name, None)
        };
        let admin = server.login();
        // FV-138: the very first query already has the start point.
        check_first_point(&server, &metrics_json(&server, &admin));
        crate::fv::hit("138 138/B1");

        let mut waiting = Vec::new();
        for index in 0..rng.below(4) {
            waiting.push(server.waiting(&format!("{}", 910_000 + index)));
        }
        wait_for_waiting(&server, &admin, waiting.len());
        let mut pairs = Vec::new();
        let (mut upstream, mut downstream) = (0, 0);
        for index in 0..rng.below(4) {
            let mut pair = server.pair(&admin, "II", &format!("{}", 920_000 + index));
            let viewer_bytes = rng.below(20_000) as usize;
            let target_bytes = rng.below(20_000) as usize;
            pair.transfer(viewer_bytes, target_bytes);
            upstream += viewer_bytes;
            downstream += target_bytes;
            pairs.push(pair);
        }

        // Counters for bytes follow the delivery the peer saw; read all three
        // views again until the server has settled.
        let deadline = std::time::Instant::now() + LIMIT;
        let (json, scraped, summary) = loop {
            let before = json_series(&metrics_json(&server, &admin));
            let summary = server.query(&admin, "/api/v1/summary");
            let reply = status_get(&server, "/metrics");
            let after = json_series(&metrics_json(&server, &admin));
            let settled = before == after
                && total(&after, "vnc_relay_session_io_bytes_total", &[])
                    == (upstream + downstream) as f64
                && total(&after, "vnc_relay_connection_in_progress", &[]) == 0.0;
            if settled {
                break (after, reply, summary);
            }
            assert!(
                std::time::Instant::now() < deadline,
                "seed {seed}: {after:?}"
            );
            std::thread::sleep(Duration::from_millis(20));
        };

        // What the test itself did.
        assert_eq!(
            total(&json, "vnc_relay_waiting_count", &[]),
            waiting.len() as f64
        );
        assert_eq!(
            total(&json, "vnc_relay_session_count", &[("mode", "mode2")]),
            pairs.len() as f64
        );
        assert_eq!(
            total(
                &json,
                "vnc_relay_session_io_bytes_total",
                &[("direction", "viewer_to_target")]
            ),
            upstream as f64
        );

        // The management summary shows the same numbers.
        let metric = |name: &str| total(&json, name, &[]);
        for (field, name) in [
            ("/counts/active", "vnc_relay_session_count"),
            ("/counts/waiting", "vnc_relay_waiting_count"),
            (
                "/usage/relay_connections/current",
                "vnc_relay_relay_connection_usage",
            ),
            (
                "/usage/relay_connections/limit",
                "vnc_relay_relay_connection_limit",
            ),
        ] {
            assert_eq!(
                summary.pointer(field).and_then(Value::as_f64),
                Some(metric(name)),
                "seed {seed} {field}: {summary}"
            );
        }
        for (field, stage) in [
            ("/counts/handshaking", "initial_exchange"),
            ("/counts/target_connecting", "target_connect"),
        ] {
            assert_eq!(
                summary.pointer(field).and_then(Value::as_f64),
                Some(total(
                    &json,
                    "vnc_relay_connection_in_progress",
                    &[("stage", stage)]
                )),
                "seed {seed} {field}: {summary}"
            );
        }

        if enabled {
            assert_eq!(scraped.status, 200, "{}", scraped.body);
            assert_eq!(scraped_series(&scraped.body), json, "seed {seed}");
        } else {
            assert_eq!(scraped.status, 404, "{}", scraped.body);
        }
        crate::fv::hit(if enabled { "135" } else { "135 135/B1" });
        for pair in pairs {
            pair.close();
        }
        drop(waiting);
    }
}

fn wait_for_waiting(server: &Server, admin: &Admin, wanted: usize) {
    live::wait_for("waiting connections", LIMIT, || {
        server.query(admin, "/api/v1/waiting")["items"]
            .as_array()
            .is_some_and(|items| items.len() == wanted)
    });
}
