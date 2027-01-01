// attach: crates/tray/src/ui.rs
//
// Builds the real muda menu (no tray icon, window or message loop) and judges
// what a user would see in it.
use super::*;
use crate::rules::{Reason, State};
use ::tray_icon::menu::MenuId;
use std::collections::VecDeque;
use std::path::PathBuf;
use windows_service::service::{ServiceExitCode, ServiceState};

struct Rng(u64);
impl Rng {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % limit as u64) as usize
    }
    fn flag(&mut self) -> bool {
        self.below(2) == 0
    }
}

fn scale(default: usize, extended: usize) -> usize {
    if crate::fv::extended() {
        extended
    } else {
        default
    }
}

fn language(rng: &mut Rng) -> Language {
    if rng.flag() {
        Language::Korean
    } else {
        Language::English
    }
}

fn word(language: Language, korean: &'static str, english: &'static str) -> &'static str {
    match language {
        Language::Korean => korean,
        Language::English => english,
    }
}

/// windows-tray §4.1, TRC-002..009.
fn status_text(state: State, language: Language) -> String {
    let (korean, english) = match state {
        State::Missing => ("서비스 없음", "Not installed"),
        State::Stopped(_) => ("중지됨", "Stopped"),
        State::Starting => ("시작 중", "Starting"),
        State::Running => ("실행 중", "Running"),
        State::NotReady => ("실행 중(준비 안 됨)", "Running (not ready)"),
        State::Stopping => ("중지 중", "Stopping"),
        State::Unknown => ("확인 불가", "Unknown"),
    };
    let mut text = format!("VNC Relay: {}", word(language, korean, english));
    if let State::Stopped(code) = state
        && code > 0
    {
        let label = word(language, "종료 코드", "exit code");
        text.push_str(&format!(" ({label} {code})"));
    }
    text
}

/// TRC-019..023.
fn reason_text(reason: Reason, language: Language) -> String {
    match reason {
        Reason::Denied => word(language, "권한 없음", "Access denied").into(),
        Reason::NotFound => word(language, "파일 없음", "File not found").into(),
        Reason::Invalid => word(language, "설정 오류", "Invalid config").into(),
        Reason::NoConfig => word(
            language,
            "등록 명령에 설정 경로 없음",
            "No config path in the service command",
        )
        .into(),
        Reason::Os(code) => format!("{} {code}", word(language, "OS 오류", "OS error")),
    }
}

fn config_line(reason: Reason, language: Language) -> String {
    let prefix = word(language, "설정을 읽지 못함", "Cannot read config");
    format!("{prefix}: {}", reason_text(reason, language))
}

fn failure_line(action: Action, reason: Reason, language: Language) -> String {
    let name = match action {
        Action::Start => word(language, "시작", "Start"),
        Action::Stop => word(language, "중지", "Stop"),
        Action::Dashboard => word(language, "대시보드 열기", "Open dashboard"),
        Action::Log => word(language, "로그 파일 위치 열기", "Open log file location"),
        Action::Config => word(language, "설정 파일 위치 열기", "Open config file location"),
        Action::SignIn(_) => word(language, "로그인할 때 시작", "Start at sign-in"),
    };
    let failed = word(language, "실패", "failed");
    format!("{name} {failed}: {}", reason_text(reason, language))
}

/// The whole menu in order; `None` is a separator.
fn layout(
    language: Language,
    state: State,
    config: Option<&str>,
    failure: Option<&str>,
) -> Vec<Option<String>> {
    let item = |korean, english| Some(word(language, korean, english).to_owned());
    let mut lines = vec![Some(status_text(state, language))];
    lines.extend(config.map(|line| Some(line.to_owned())));
    lines.extend(failure.map(|line| Some(line.to_owned())));
    lines.extend([
        None,
        item("시작", "Start"),
        item("중지", "Stop"),
        None,
        item("대시보드 열기", "Open dashboard"),
        item("로그 파일 위치 열기", "Open log file location"),
        item("설정 파일 위치 열기", "Open config file location"),
        None,
        item("로그인할 때 시작", "Start at sign-in"),
        None,
        item("트레이 끝내기", "Exit tray"),
    ]);
    lines
}

fn lines(items: &Items) -> Vec<Option<String>> {
    items
        .menu
        .items()
        .iter()
        .map(|kind| {
            kind.as_menuitem()
                .map(MenuItem::text)
                .or_else(|| kind.as_check_menuitem().map(CheckMenuItem::text))
        })
        .collect()
}

/// Start, stop, dashboard, log, config, sign-in as the menu reports them.
fn enabled(items: &Items) -> [bool; 6] {
    [
        items.start.is_enabled(),
        items.stop.is_enabled(),
        items.dashboard.is_enabled(),
        items.log.is_enabled(),
        items.config.is_enabled(),
        items.sign_in.is_enabled(),
    ]
}

/// windows-tray §4: the state table and the two location items.
fn expected_enabled(snapshot: &Snapshot) -> [bool; 6] {
    let state = snapshot.state;
    let installed = state != State::Missing;
    let readable = snapshot.config_error.is_none() && snapshot.dashboard.is_some();
    [
        matches!(state, State::Stopped(_)),
        matches!(state, State::Running | State::NotReady),
        state == State::Running && readable,
        installed && readable && snapshot.log.is_some(),
        installed && snapshot.config_path.is_some(),
        true,
    ]
}

fn reason(rng: &mut Rng) -> Reason {
    match rng.below(5) {
        0 => Reason::Denied,
        1 => Reason::NotFound,
        2 => Reason::Invalid,
        3 => Reason::NoConfig,
        _ => Reason::Os(rng.below(2000) as i32),
    }
}

fn action(rng: &mut Rng) -> Action {
    match rng.below(6) {
        0 => Action::Start,
        1 => Action::Stop,
        2 => Action::Dashboard,
        3 => Action::Log,
        4 => Action::Config,
        _ => Action::SignIn(rng.flag()),
    }
}

/// Only combinations one worker query can produce.
fn snapshot(rng: &mut Rng) -> Snapshot {
    let mut snapshot = Snapshot::initial();
    snapshot.sign_in = rng.flag();
    let state = [
        State::Missing,
        State::Stopped(0),
        State::Stopped(1 + rng.below(70_000) as u32),
        State::Starting,
        State::Running,
        State::NotReady,
        State::Stopping,
        State::Unknown,
    ][rng.below(8)];
    snapshot.state = state;
    if matches!(state, State::Missing | State::Unknown) {
        return snapshot;
    }
    let config = rng.below(4);
    if config == 0 && state != State::Running {
        snapshot.config_error = Some(Reason::NoConfig);
        return snapshot;
    }
    snapshot.config_path = Some(PathBuf::from(r"C:\fv\relay.toml"));
    if config == 1 && state != State::Running {
        snapshot.config_error =
            Some([Reason::Denied, Reason::NotFound, Reason::Invalid][rng.below(3)]);
        return snapshot;
    }
    snapshot.dashboard = Some("http://127.0.0.1:1/".into());
    snapshot.log = rng.flag().then(|| PathBuf::from(r"C:\fv\relay.log"));
    snapshot
}

fn event(id: &MenuId) -> MenuEvent {
    MenuEvent { id: id.clone() }
}

#[test]
fn fv_tray_menu_follows_the_state_table() {
    for (language, seed) in [(Language::Korean, 1), (Language::English, 2)] {
        let mut items = Items::new(language).expect("menu");
        // Before the first answer nothing but sign-in and exit can be chosen.
        assert_eq!(enabled(&items), [false, false, false, false, false, true]);
        assert!(items.exit.is_enabled() && !items.status.is_enabled());
        assert_eq!(lines(&items), layout(language, State::Unknown, None, None));
        crate::fv::hit("392");
        let mut rng = Rng(392 + seed);
        for case in 0..scale(400, 4_000) {
            let next = snapshot(&mut rng);
            items
                .apply(&next, Pending::default(), language)
                .expect("apply");
            assert_eq!(
                enabled(&items),
                expected_enabled(&next),
                "case {case} {:?}",
                next.state
            );
            assert_eq!(items.status.text(), status_text(next.state, language));
            assert!(items.exit.is_enabled() && !items.status.is_enabled());
            crate::fv::hit("392");
        }
    }
}

#[test]
fn fv_tray_service_states_map_to_the_table() {
    let states = [
        ServiceState::Stopped,
        ServiceState::StartPending,
        ServiceState::StopPending,
        ServiceState::Running,
        ServiceState::ContinuePending,
        ServiceState::PausePending,
        ServiceState::Paused,
    ];
    for source in states {
        for code in [0, 1, 3, 1066, 1077, u32::MAX] {
            for exit in [
                ServiceExitCode::Win32(code),
                ServiceExitCode::ServiceSpecific(code),
            ] {
                for ready in [false, true] {
                    let expected = match source {
                        // 1077 as a Win32 code means "never started", not an exit code.
                        ServiceState::Stopped => {
                            State::Stopped(if matches!(exit, ServiceExitCode::Win32(1077)) {
                                0
                            } else {
                                code
                            })
                        }
                        ServiceState::StartPending => State::Starting,
                        ServiceState::StopPending => State::Stopping,
                        ServiceState::Running if ready => State::Running,
                        ServiceState::Running => State::NotReady,
                        _ => State::Unknown,
                    };
                    let actual = State::from_service(source, exit, ready);
                    assert_eq!(actual, expected, "{source:?} {exit:?} {ready}");
                    assert_eq!(
                        actual == State::Running,
                        source == ServiceState::Running && ready
                    );
                    crate::fv::hit("391 392");
                }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Group {
    Service,
    SignIn,
}

/// Clicks only what the real menu leaves enabled, with a FIFO worker whose
/// periodic and post-action answers may lag behind later clicks.
#[test]
fn fv_tray_menu_keeps_one_request_in_flight() {
    let mut rng = Rng(3860);
    for case in 0..scale(150, 1_500) {
        let language = language(&mut rng);
        let mut items = Items::new(language).expect("menu");
        let mut pending = Pending::default();
        let mut generation = 0_u64;
        let mut handled = 0_u64;
        let mut observed = false;
        let mut table = expected_enabled(&Snapshot::initial());
        let mut queued: VecDeque<u64> = VecDeque::new();
        let mut replies: VecDeque<(Snapshot, u64)> = VecDeque::new();
        let mut outstanding: Vec<(u64, Group)> = Vec::new();
        for step in 0..60 {
            match rng.below(4) {
                0 => {
                    let choices = [
                        &items.start,
                        &items.stop,
                        &items.dashboard,
                        &items.log,
                        &items.config,
                    ];
                    let mut ids: Vec<MenuId> = choices
                        .iter()
                        .filter(|item| item.is_enabled())
                        .map(|item| item.id().clone())
                        .collect();
                    if items.sign_in.is_enabled() {
                        ids.push(items.sign_in.id().clone());
                    }
                    if ids.is_empty() {
                        continue;
                    }
                    let chosen = items
                        .action(&event(&ids[rng.below(ids.len())]), observed)
                        .expect("enabled item has an action");
                    generation += 1;
                    let group = match chosen {
                        Action::Start | Action::Stop => Some(Group::Service),
                        Action::SignIn(_) => Some(Group::SignIn),
                        _ => None,
                    };
                    if let Some(group) = group {
                        assert!(
                            outstanding.iter().all(|(_, other)| *other != group),
                            "case {case} step {step}: a second request could be chosen"
                        );
                        outstanding.push((generation, group));
                    }
                    // The same field assignment as `run`.
                    match group {
                        Some(Group::Service) => pending.service = Some(generation),
                        Some(Group::SignIn) => pending.sign_in = Some(generation),
                        None => {}
                    }
                    items.set_enabled(pending);
                    queued.push_back(generation);
                }
                1 => {
                    if let Some(next) = queued.pop_front() {
                        handled = next;
                        replies.push_back((snapshot(&mut rng), handled));
                    }
                }
                2 => replies.push_back((snapshot(&mut rng), handled)),
                _ => {
                    let Some((next, answered)) = replies.pop_front() else {
                        continue;
                    };
                    observed = next.sign_in;
                    table = expected_enabled(&next);
                    pending.answer(answered);
                    items.apply(&next, pending, language).expect("apply");
                    outstanding.retain(|(sent, _)| *sent > answered);
                }
            }
            let mut expected = table;
            if outstanding
                .iter()
                .any(|(_, group)| *group == Group::Service)
            {
                expected[0] = false;
                expected[1] = false;
            }
            if outstanding.iter().any(|(_, group)| *group == Group::SignIn) {
                expected[5] = false;
            }
            assert_eq!(enabled(&items), expected, "case {case} step {step}");
            crate::fv::hit("386");
        }
    }
}

#[test]
fn fv_tray_menu_config_and_failure_lines() {
    let mut rng = Rng(387);
    for case in 0..scale(150, 1_500) {
        let language = language(&mut rng);
        let mut items = Items::new(language).expect("menu");
        let mut state = State::Unknown;
        let mut config: Option<String> = None;
        let mut failure: Option<String> = None;
        let mut chose = false;
        for step in 0..40 {
            match rng.below(4) {
                0 | 1 => {
                    let next = snapshot(&mut rng);
                    state = next.state;
                    config = next
                        .config_error
                        .map(|reason| config_line(reason, language));
                    let pending = Pending {
                        service: rng.flag().then_some(1),
                        sign_in: rng.flag().then_some(2),
                    };
                    items.apply(&next, pending, language).expect("apply");
                }
                2 => {
                    let (failed, why) = (action(&mut rng), reason(&mut rng));
                    failure = Some(failure_line(failed, why, language));
                    items.show_failure(failed, why, language).expect("failure");
                    chose = true;
                }
                _ => {
                    failure = None;
                    items.clear_failure().expect("clear");
                    chose = true;
                }
            }
            assert_eq!(
                lines(&items),
                layout(language, state, config.as_deref(), failure.as_deref()),
                "case {case} step {step}"
            );
            assert!(
                items
                    .menu
                    .items()
                    .iter()
                    .skip(1)
                    .take(usize::from(config.is_some()) + usize::from(failure.is_some()))
                    .all(|kind| kind.as_menuitem().is_some_and(|item| !item.is_enabled())),
                "case {case} step {step}: information lines cannot be chosen"
            );
            crate::fv::hit("393");
            if chose {
                crate::fv::hit("387");
            }
        }
    }
}

#[test]
fn fv_tray_menu_check_shows_the_observed_value() {
    let mut rng = Rng(388);
    let language = Language::English;
    let mut items = Items::new(language).expect("menu");
    assert!(!items.sign_in.is_checked());
    for case in 0..scale(400, 4_000) {
        let next = snapshot(&mut rng);
        // Windows toggles a check item by itself when it is chosen.
        items.sign_in.set_checked(rng.flag());
        items
            .apply(&next, Pending::default(), language)
            .expect("apply");
        assert_eq!(items.sign_in.is_checked(), next.sign_in, "case {case}");
        crate::fv::hit("388");
        // Choosing the item asks for the opposite of what was read, never of
        // what the toggled check mark happens to show.
        items.sign_in.set_checked(rng.flag());
        let chosen = items.action(&event(items.sign_in.id()), next.sign_in);
        assert!(
            matches!(chosen, Some(Action::SignIn(wanted)) if wanted != next.sign_in),
            "case {case}"
        );
        crate::fv::hit("389");
    }
}

#[test]
fn fv_tray_menu_exit_has_no_outside_action() {
    let mut rng = Rng(390);
    for case in 0..scale(150, 1_500) {
        let language = language(&mut rng);
        let mut items = Items::new(language).expect("menu");
        let next = snapshot(&mut rng);
        items
            .apply(&next, Pending::default(), language)
            .expect("apply");
        if rng.flag() {
            items
                .show_failure(action(&mut rng), reason(&mut rng), language)
                .expect("failure");
        }
        let observed = rng.flag();
        assert!(items.exit.is_enabled());
        assert!(
            items.action(&event(items.exit.id()), observed).is_none(),
            "case {case}: exit asks for work"
        );
        // Exactly the six action items ask for work; nothing else in the menu
        // or an unrelated id does.
        let mut ids: Vec<MenuId> = items
            .menu
            .items()
            .iter()
            .map(|kind| kind.id().clone())
            .collect();
        ids.push(MenuId::new(format!("fv-{}", rng.below(1_000_000))));
        let working = [
            items.start.id(),
            items.stop.id(),
            items.dashboard.id(),
            items.log.id(),
            items.config.id(),
            items.sign_in.id(),
        ];
        for id in &ids {
            assert_eq!(
                items.action(&event(id), observed).is_some(),
                working.contains(&id),
                "case {case}: {id:?}"
            );
        }
        crate::fv::hit("390");
    }
}
