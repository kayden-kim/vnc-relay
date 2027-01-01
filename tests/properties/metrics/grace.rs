// attach: tests/windows_console.rs
//! FV-139 and FV-138 over the real process: the history keeps its ten-second
//! points through a shutdown grace that a relay session holds open.

use super::pseudo_console::ConsoleProcess;
use super::*;

fn log_text(fixture: &Fixture) -> String {
    std::fs::read_to_string(fixture.config.with_file_name("stdout.log")).expect("log")
}

fn event_time(fixture: &Fixture, name: &str) -> Option<String> {
    log_text(fixture)
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .find(|event| event["event"] == name)
        .and_then(|event| event["ts"].as_str().map(str::to_owned))
}

/// Milliseconds of day of an RFC 3339 UTC time `…T hh:mm:ss.sssZ`.
fn day_millis(time: &str) -> u64 {
    let clock = &time[11..time.len() - 1];
    let (hours, rest) = clock.split_once(':').expect("hours");
    let (minutes, seconds) = rest.split_once(':').expect("minutes");
    let seconds: f64 = seconds.parse().expect("seconds");
    hours.parse::<u64>().expect("hour") * 3_600_000
        + minutes.parse::<u64>().expect("minute") * 60_000
        + (seconds * 1000.0).round() as u64
}

fn history(fixture: &Fixture, admin: &Admin) -> Vec<(u64, String)> {
    let reply = fixture.query(admin, "/api/v1/metrics");
    let body: serde_json::Value = serde_json::from_str(&reply.body).expect("metrics JSON");
    body["history"]["points"]
        .as_array()
        .unwrap_or_else(|| panic!("points: {}", reply.body))
        .iter()
        .map(|point| {
            (
                point["seq"].as_u64().expect("seq"),
                point["at"].as_str().expect("at").to_owned(),
            )
        })
        .collect()
}

#[test]
fn fv_metrics_history_keeps_sampling_through_shutdown_grace() {
    let fixture = Fixture::new("fv-hist", 35);
    let mut process = ConsoleProcess::start(&fixture.config);
    fixture.wait_ready(&mut process);
    let admin = fixture.login();
    let ready = event_time(&fixture, "server_ready").expect("server_ready");
    let first = history(&fixture, &admin);
    assert_eq!(first[0].0, 0, "{first:?}");
    assert!(first[0].1 <= ready, "{first:?} after {ready}");
    crate::fv::hit("138 138/B1");

    let mut keeper = RelayPair::start(&fixture, "43000");
    process.request_stop();
    let deadline = Instant::now() + LIMIT;
    let stopping = loop {
        if let Some(time) = event_time(&fixture, "shutdown_started") {
            break time;
        }
        assert!(Instant::now() < deadline, "{}", log_text(&fixture));
        std::thread::sleep(Duration::from_millis(20));
    };
    // Two further sample times pass while the session holds the grace open.
    let began = Instant::now();
    while began.elapsed() < Duration::from_secs(22) {
        keeper.transfer();
        std::thread::sleep(Duration::from_millis(500));
    }
    assert_eq!(process.try_wait(), None, "grace must still be running");
    let points = history(&fixture, &admin);
    let after: Vec<_> = points.iter().filter(|(_, at)| *at > stopping).collect();
    assert!(after.len() >= 2, "{points:?}, shutdown at {stopping}");
    for (index, pair) in points.windows(2).enumerate() {
        assert_eq!(pair[0].0, index as u64);
        assert_eq!(pair[1].0, pair[0].0 + 1, "{points:?}");
        let gap = day_millis(&pair[1].1).wrapping_add(86_400_000) - day_millis(&pair[0].1);
        let gap = gap % 86_400_000;
        assert!((9_000..=11_500).contains(&gap), "{gap} ms in {points:?}");
    }
    crate::fv::hit("139 139/B1");

    keeper.finish();
    let deadline = Instant::now() + LIMIT;
    let code = loop {
        if let Some(code) = process.try_wait() {
            break code;
        }
        assert!(Instant::now() < deadline, "{}", log_text(&fixture));
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(code, 0, "{}", log_text(&fixture));
    assert!(!log_text(&fixture).contains("\"event\":\"shutdown_forced\""));
}
