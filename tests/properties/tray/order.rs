// attach: crates/tray/src/ui.rs
// observe: tray_icon
//
// Runs the real `ui::run` with the icon boundary observed: the handler
// registration is forwarded to tray-icon, and publishing the icon is recorded
// and refused, so no icon or worker thread ever exists.
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use windows_registry::CURRENT_USER;

pub(super) mod tray_icon {
    pub use ::tray_icon::{BadIcon, Icon, menu};
    use std::sync::Mutex;

    pub static CALLS: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    pub const REFUSED: &str = "fv: icon publication refused";

    fn record(call: &'static str) {
        CALLS.lock().expect("call log").push(call);
    }

    pub struct TrayIconEvent;
    impl TrayIconEvent {
        pub fn set_event_handler<F>(handler: Option<F>)
        where
            F: Fn(::tray_icon::TrayIconEvent) + Send + Sync + 'static,
        {
            record(if handler.is_some() {
                "handler"
            } else {
                "no-handler"
            });
            ::tray_icon::TrayIconEvent::set_event_handler(handler);
        }
    }

    /// Never exists: `build` always refuses.
    pub enum TrayIcon {}
    impl TrayIcon {
        pub fn set_tooltip<S: AsRef<str>>(&self, _: Option<S>) -> ::tray_icon::Result<()> {
            match *self {}
        }
    }

    pub struct TrayIconBuilder;
    impl TrayIconBuilder {
        pub fn new() -> Self {
            Self
        }
        pub fn with_menu(self, _: Box<dyn menu::ContextMenu>) -> Self {
            self
        }
        pub fn with_icon(self, _: Icon) -> Self {
            self
        }
        pub fn with_tooltip<S: AsRef<str>>(self, _: S) -> Self {
            self
        }
        pub fn with_menu_on_left_click(self, _: bool) -> Self {
            self
        }
        pub fn with_menu_on_right_click(self, _: bool) -> Self {
            self
        }
        pub fn build(self) -> ::tray_icon::Result<TrayIcon> {
            record("icon");
            Err(::tray_icon::Error::OsError(std::io::Error::other(REFUSED)))
        }
    }
}

const CHILD: &str = "FV_TRAY_ORDER";

/// Run in the second process, whose HKCU is private.
fn run_observed(directory: &std::ffi::OsStr) {
    // Compile-time proof that `run` builds through the observer: without it
    // this test would publish a real icon.
    let _: fn() -> tray_icon::TrayIconBuilder = super::TrayIconBuilder::new;
    crate::fv_tray_instance::hive::redirect_current_user(
        &std::path::Path::new(directory).join("hive.dat"),
    );
    assert!(
        CURRENT_USER.open("Software").is_err(),
        "HKEY_CURRENT_USER is not redirected"
    );
    let display = std::env::var("FV_TRAY_LANGUAGE").expect("language case");
    if !display.is_empty() {
        CURRENT_USER
            .create(r"Control Panel\Desktop")
            .and_then(|key| key.set_multi_string("PreferredUILanguages", &[display.as_str()]))
            .expect("private display language");
    }
    // Start-up must leave an absent or foreign Run value as it found it.
    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const VALUE: &str = "vnc-relay-tray";
    let prior = std::env::var("FV_TRAY_RUN").expect("Run case");
    if !prior.is_empty() {
        CURRENT_USER
            .create(RUN)
            .and_then(|key| key.set_string(VALUE, &prior))
            .expect("private Run value");
    }
    let stopped = super::run()
        .err()
        .is_some_and(|error| error.to_string().contains(tray_icon::REFUSED));
    let after = CURRENT_USER
        .open(RUN)
        .and_then(|key| key.get_string(VALUE))
        .unwrap_or_default();
    assert_eq!(after, prior, "start-up changed the Run value");
    let calls = tray_icon::CALLS.lock().expect("call log").join(",");
    println!("\nFV-ORDER:{calls}:{stopped}");
}

#[test]
fn fv_tray_handler_precedes_the_icon() {
    if let Some(directory) = std::env::var_os(CHILD) {
        return run_observed(&directory);
    }
    let module = module_path!();
    let module = module.split_once("::").map_or(module, |(_, rest)| rest);
    // The stored display language changes what `run` does before the handler.
    let other = r#""C:\other\vnc-relay-tray.exe""#;
    let cases = [("", ""), ("ko-KR", other), ("en-US", ""), ("ja-JP", other)];
    for (case, (display, prior)) in cases.into_iter().enumerate() {
        let directory =
            std::env::temp_dir().join(format!("fv-tray-order-{}-{case}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("temporary directory");
        let mut child = Command::new(std::env::current_exe().expect("test executable"))
            .arg(format!("{module}::fv_tray_handler_precedes_the_icon"))
            .args(["--exact", "--nocapture", "--test-threads=1"])
            .env(CHILD, &directory)
            .env("FV_TRAY_LANGUAGE", display)
            .env("FV_TRAY_RUN", prior)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("child test process");
        let deadline = Instant::now() + Duration::from_secs(20);
        while child.try_wait().expect("child status").is_none() {
            if Instant::now() >= deadline {
                child.kill().expect("kill child");
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let output = child.wait_with_output().expect("child output");
        std::fs::remove_dir_all(&directory).expect("remove private hive");
        let text = String::from_utf8_lossy(&output.stdout);
        let observed = text.lines().find_map(|line| line.strip_prefix("FV-ORDER:"));
        assert_eq!(observed, Some("handler,icon:true"), "{display:?}: {text}");
        crate::fv::hit("385 389");
    }
}
