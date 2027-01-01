// attach: src/serve.rs::tests
//! FV-177 and FV-181..191: the closed Windows console and the Windows service.
//!
//! A case that needs the SCM or a console event runs in a fresh process of this
//! test binary. There the SCM and console handler imports of the executable
//! point to an in-memory SCM, so the product code runs unchanged above a fake
//! OS boundary and no service of this PC is opened, created, or changed. The
//! hooks refuse to run when an SCM import cannot be redirected.
#![cfg(windows)]
#![allow(
    unsafe_code,
    reason = "test process only: redirects its own Win32 imports to an in-memory SCM"
)]

use std::ffi::{OsStr, OsString, c_void};
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::process::{Command as Process, ExitCode, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use vnc_relay_testkit::shutdown::{self, Fixture, RelayPair};

use super::*;
use crate::cli::{self, ServiceAction};

const ROLE: &str = "FV_SERVICE_ROLE";

// ---------------------------------------------------------------------------
// One case in one process.

struct Child {
    process: std::process::Child,
    directory: PathBuf,
    label: String,
}

struct Output {
    stdout: String,
    stderr: String,
}

fn role() -> Option<String> {
    std::env::var(ROLE).ok()
}

/// Runs the test `test` of this module again, in a new process with `role`.
fn spawn(test: &str, role: &str) -> Child {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let directory = std::env::temp_dir().join(format!(
        "vnc-relay-fv-service-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&directory).unwrap_or_else(|error| panic!("child directory: {error}"));
    let file = |name: &str| {
        fs::File::create(directory.join(name))
            .unwrap_or_else(|error| panic!("child {name}: {error}"))
    };
    let module = module_path!().split_once("::").map_or("", |(_, rest)| rest);
    let process = Process::new(
        std::env::current_exe().unwrap_or_else(|error| panic!("test executable: {error}")),
    )
    .args([
        "--exact",
        &format!("{module}::{test}"),
        "--nocapture",
        "--test-threads=1",
    ])
    .env(ROLE, role)
    .stdin(Stdio::null())
    .stdout(file("stdout"))
    .stderr(file("stderr"))
    .spawn()
    .unwrap_or_else(|error| panic!("child process: {error}"));
    Child {
        process,
        directory,
        label: format!("{test} [{role}]"),
    }
}

impl Child {
    /// Requires that the child judged all of its case.
    fn finish(mut self) -> Output {
        let deadline = Instant::now() + Duration::from_secs(90);
        let status = loop {
            match self.process.try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                _ => {
                    let _ = self.process.kill();
                    let _ = self.process.wait();
                    break None;
                }
            }
        };
        let read = |name: &str| {
            String::from_utf8_lossy(&fs::read(self.directory.join(name)).unwrap_or_default())
                .into_owned()
        };
        let output = Output {
            stdout: read("stdout"),
            stderr: read("stderr"),
        };
        let _ = fs::remove_dir_all(&self.directory);
        // A quoted child line must not look like a hit or a test result here.
        let quoted = |text: &str| {
            text.lines()
                .map(|line| format!("| {}\n", line.replace("FV-HIT", "child-hit")))
                .collect::<String>()
        };
        assert!(
            status.is_some_and(|status| status.success()) && output.stdout.contains("FV-DONE"),
            "assertion failed: {}: status {status:?}\n{}--- stderr\n{}",
            self.label,
            quoted(&output.stdout),
            quoted(&output.stderr),
        );
        output
    }
}

/// Records in this process the cases that a passed child judged.
fn replay(output: &Output) {
    for line in output.stdout.lines() {
        if let Some(at) = line.find("FV-HIT ") {
            crate::fv::hit(&line[at + "FV-HIT ".len()..]);
        }
    }
}

fn isolated(test: &str, role: &str) {
    replay(&spawn(test, role).finish());
}

fn say(text: &str) {
    let _ = writeln!(std::io::stdout(), "{text}");
}

fn done() {
    say("FV-DONE");
}

struct Seed(u64);

impl Seed {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit as u64) as usize
    }
}

// ---------------------------------------------------------------------------
// The fake OS boundary.

mod native {
    use super::*;

    pub type Raw = *mut c_void;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(name: *const u16) -> *const u8;
        fn VirtualProtect(address: *const c_void, size: usize, protect: u32, old: *mut u32) -> i32;
        fn SetLastError(code: u32);
        fn GetCurrentProcess() -> Raw;
        fn GetComputerNameW(buffer: *mut u16, length: *mut u32) -> i32;
        fn LocalFree(memory: Raw) -> Raw;
    }

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
            text: *const u16,
            revision: u32,
            descriptor: *mut Raw,
            size: *mut u32,
        ) -> i32;
        fn GetSecurityDescriptorDacl(
            descriptor: Raw,
            present: *mut i32,
            dacl: *mut Raw,
            defaulted: *mut i32,
        ) -> i32;
        fn ConvertStringSidToSidW(text: *const u16, sid: *mut Raw) -> i32;
        fn ConvertSidToStringSidW(sid: *const u8, text: *mut *const u16) -> i32;
        fn LookupAccountSidW(
            system: *const u16,
            sid: *const u8,
            name: *mut u16,
            name_len: *mut u32,
            domain: *mut u16,
            domain_len: *mut u32,
            kind: *mut i32,
        ) -> i32;
        fn LookupAccountNameW(
            system: *const u16,
            name: *const u16,
            sid: *mut u8,
            sid_len: *mut u32,
            domain: *mut u16,
            domain_len: *mut u32,
            kind: *mut i32,
        ) -> i32;
        fn GetLengthSid(sid: *const u8) -> u32;
        fn OpenProcessToken(process: Raw, access: u32, token: *mut Raw) -> i32;
        fn GetTokenInformation(
            token: Raw,
            class: i32,
            information: *mut c_void,
            length: u32,
            used: *mut u32,
        ) -> i32;
        fn CreateRestrictedToken(
            existing: Raw,
            flags: u32,
            disable_count: u32,
            disable: *const c_void,
            privilege_count: u32,
            privileges: *const c_void,
            restrict_count: u32,
            restrict: *const c_void,
            token: *mut Raw,
        ) -> i32;
        fn DuplicateToken(token: Raw, level: i32, duplicate: *mut Raw) -> i32;
        fn AccessCheck(
            descriptor: Raw,
            token: Raw,
            desired: u32,
            mapping: *const [u32; 4],
            privileges: *mut u32,
            privileges_len: *mut u32,
            granted: *mut u32,
            status: *mut i32,
        ) -> i32;
    }

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn CommandLineToArgvW(line: *const u16, count: *mut i32) -> *const *const u16;
    }

    /// The DACL that Windows 11 gives a new service (`sc.exe sdshow`).
    pub const DEFAULT_DACL: &str = "D:(A;;CCLCSWRPWPDTLOCRRC;;;SY)\
        (A;;CCDCLCSWRPWPDTLOCRSDRCWDWO;;;BA)(A;;CCLCSWLOCRRC;;;IU)(A;;CCLCSWLOCRRC;;;SU)";

    const MANAGER: usize = 0x5C30;
    const SERVICE: usize = 0x5E40;
    const STATUS: usize = 0x57A0;

    #[derive(Clone, Copy)]
    pub struct Faults {
        pub open_manager: u32,
        pub open_service: u32,
        pub create: u32,
        pub delayed: u32,
        pub get_security: u32,
        pub set_security: u32,
        pub query: u32,
        pub delete: u32,
        pub dispatch: u32,
        pub register: u32,
        /// Fails the report of the running state.
        pub report: u32,
    }

    impl Faults {
        pub const NONE: Self = Self {
            open_manager: 0,
            open_service: 0,
            create: 0,
            delayed: 0,
            get_security: 0,
            set_security: 0,
            query: 0,
            delete: 0,
            dispatch: 0,
            register: 0,
            report: 0,
        };
    }

    #[derive(Debug, Clone)]
    pub struct Created {
        pub name: String,
        pub display: String,
        pub service_type: u32,
        pub start_type: u32,
        pub error_control: u32,
        pub command: Vec<u16>,
        pub dependencies: bool,
        pub account: Option<String>,
        pub password: bool,
    }

    #[derive(Debug, Clone, Copy)]
    pub struct Report {
        pub state: u32,
        pub accepted: u32,
        pub win32: u32,
        pub specific: u32,
        pub checkpoint: u32,
        pub hint: u32,
        /// The log held `server_ready` when this report was made.
        pub ready_logged: bool,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Ace {
        pub kind: u8,
        pub flags: u8,
        pub mask: u32,
        pub sid: Vec<u8>,
    }

    pub struct Fake {
        pub registered: bool,
        pub state: u32,
        /// The state another user moves the service to as it is opened.
        pub race: u32,
        pub fail: Faults,
        pub calls: Vec<&'static str>,
        pub created: Option<Created>,
        pub delayed_start: Option<i32>,
        pub written: Option<Vec<Ace>>,
        pub reports: Vec<Report>,
        /// Reports that the SCM failed to take.
        pub lost: Vec<Report>,
        handler: (usize, usize),
        pub log: Option<PathBuf>,
    }

    impl Fake {
        pub const fn new() -> Self {
            Self {
                registered: false,
                state: 1,
                race: 0,
                fail: Faults::NONE,
                calls: Vec::new(),
                created: None,
                delayed_start: None,
                written: None,
                reports: Vec::new(),
                lost: Vec::new(),
                handler: (0, 0),
                log: None,
            }
        }
    }

    static FAKE: Mutex<Fake> = Mutex::new(Fake::new());
    static CHANGED: Condvar = Condvar::new();
    static CONSOLE: AtomicUsize = AtomicUsize::new(0);
    static GET_SECURITY: AtomicUsize = AtomicUsize::new(0);
    static SET_SECURITY: AtomicUsize = AtomicUsize::new(0);
    static INSTALLED: AtomicBool = AtomicBool::new(false);
    use std::sync::atomic::{AtomicBool, AtomicUsize};

    /// Whether every SCM import of this process points to the fake.
    pub fn installed() -> bool {
        INSTALLED.load(Ordering::SeqCst)
    }

    pub fn fake() -> MutexGuard<'static, Fake> {
        FAKE.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn reset() {
        *fake() = Fake::new();
    }

    pub fn wide(text: &OsStr) -> Vec<u16> {
        text.encode_wide().chain(Some(0)).collect()
    }

    unsafe fn units<'a>(text: *const u16) -> &'a [u16] {
        let mut length = 0;
        // SAFETY: the caller passes a NUL-terminated string.
        unsafe {
            while *text.add(length) != 0 {
                length += 1;
            }
            std::slice::from_raw_parts(text, length)
        }
    }

    unsafe fn string(text: *const u16) -> Option<String> {
        // SAFETY: a non-null argument is a NUL-terminated string.
        (!text.is_null()).then(|| String::from_utf16_lossy(unsafe { units(text) }))
    }

    /// Records the call and takes the injected failure of it.
    fn enter(name: &'static str, pick: impl FnOnce(&mut Fake) -> u32) -> u32 {
        let mut fake = fake();
        fake.calls.push(name);
        pick(&mut fake)
    }

    fn handle(code: u32, value: usize) -> Raw {
        if code == 0 {
            return value as Raw;
        }
        // SAFETY: only sets the thread's last error.
        unsafe { SetLastError(code) };
        std::ptr::null_mut()
    }

    fn success(code: u32) -> i32 {
        if code == 0 {
            return 1;
        }
        // SAFETY: only sets the thread's last error.
        unsafe { SetLastError(code) };
        0
    }

    unsafe extern "system" fn open_manager(_: *const u16, _: *const u16, _: u32) -> Raw {
        handle(enter("open_manager", |f| f.fail.open_manager), MANAGER)
    }

    unsafe extern "system" fn open_service(_: Raw, _: *const u16, _: u32) -> Raw {
        let code = enter("open_service", |f| {
            if f.fail.open_service != 0 {
                f.fail.open_service
            } else if !f.registered {
                1060
            } else {
                if f.race != 0 {
                    f.state = f.race;
                }
                0
            }
        });
        handle(code, SERVICE)
    }

    unsafe extern "system" fn create_service(
        _manager: Raw,
        name: *const u16,
        display: *const u16,
        _access: u32,
        service_type: u32,
        start_type: u32,
        error_control: u32,
        command: *const u16,
        _group: *const u16,
        _tag: *mut u32,
        dependencies: *const u16,
        account: *const u16,
        password: *const u16,
    ) -> Raw {
        // SAFETY: CreateServiceW string arguments are null or NUL-terminated.
        let created = unsafe {
            Created {
                name: string(name).unwrap_or_default(),
                display: string(display).unwrap_or_default(),
                service_type,
                start_type,
                error_control,
                command: units(command).to_vec(),
                dependencies: !dependencies.is_null() && *dependencies != 0,
                account: string(account),
                password: !password.is_null(),
            }
        };
        let code = enter("create", |f| {
            if f.fail.create != 0 {
                return f.fail.create;
            }
            if f.registered {
                return 1073;
            }
            f.registered = true;
            f.state = 1;
            f.created = Some(created);
            0
        });
        handle(code, SERVICE)
    }

    unsafe extern "system" fn change_config2(_: Raw, level: u32, info: *const i32) -> i32 {
        // SERVICE_CONFIG_DELAYED_AUTO_START_INFO is level 3.
        // SAFETY: for that level `info` points to one BOOL.
        let value = (level == 3).then(|| unsafe { *info });
        success(enter("configure", |f| {
            if f.fail.delayed == 0 {
                f.delayed_start = value;
            }
            f.fail.delayed
        }))
    }

    unsafe extern "system" fn query_status(
        _: Raw,
        _: u32,
        buffer: *mut u32,
        _: u32,
        needed: *mut u32,
    ) -> i32 {
        let mut state = 0;
        let code = enter("query", |f| {
            state = f.state;
            f.fail.query
        });
        if code == 0 {
            // SERVICE_STATUS_PROCESS is nine DWORDs.
            let status = [0x10, state, 0, 0, 0, 0, 0, 0, 0];
            // SAFETY: the caller's buffer holds one SERVICE_STATUS_PROCESS.
            unsafe {
                std::ptr::copy_nonoverlapping(status.as_ptr(), buffer, status.len());
                *needed = 36;
            }
        }
        success(code)
    }

    unsafe extern "system" fn delete_service(_: Raw) -> i32 {
        success(enter("delete", |f| {
            if f.fail.delete == 0 {
                f.registered = false;
            }
            f.fail.delete
        }))
    }

    unsafe extern "system" fn close_service(_: Raw) -> i32 {
        1
    }

    unsafe extern "system" fn start_service(_: Raw) -> i32 {
        success(enter("start", |_| 0))
    }

    unsafe extern "system" fn control_service(_: Raw) -> i32 {
        success(enter("control", |_| 0))
    }

    unsafe extern "system" fn set_status(_: Raw, status: *const [u32; 7]) -> i32 {
        // SAFETY: SERVICE_STATUS is seven DWORDs.
        let [_, state, accepted, win32, specific, checkpoint, hint] = unsafe { *status };
        let log = fake().log.clone();
        let ready_logged = state == 4
            && log.is_some_and(|log| {
                fs::read_to_string(log)
                    .is_ok_and(|text| text.contains("\"event\":\"server_ready\""))
            });
        let report = Report {
            state,
            accepted,
            win32,
            specific,
            checkpoint,
            hint,
            ready_logged,
        };
        let code = {
            let mut fake = fake();
            let code = if state == 4 { fake.fail.report } else { 0 };
            if code == 0 {
                fake.reports.push(report);
            } else {
                fake.lost.push(report);
            }
            code
        };
        CHANGED.notify_all();
        success(code)
    }

    unsafe extern "system" fn register_handler(
        _: *const u16,
        handler: usize,
        context: usize,
    ) -> Raw {
        let code = enter("register", |f| {
            if f.fail.register == 0 {
                f.handler = (handler, context);
            }
            f.fail.register
        });
        handle(code, STATUS)
    }

    unsafe extern "system" fn dispatcher(table: *const [usize; 2]) -> i32 {
        let code = enter("dispatch", |f| f.fail.dispatch);
        if code != 0 {
            return success(code);
        }
        // SAFETY: the first table entry holds the name and the service main
        // function, which the real dispatcher calls in the same way.
        unsafe {
            let main: extern "system" fn(u32, *mut *mut u16) = std::mem::transmute((*table)[1]);
            main(0, std::ptr::null_mut());
        }
        1
    }

    unsafe fn descriptor(sddl: &str) -> Raw {
        let text = wide(OsStr::new(sddl));
        let mut descriptor = std::ptr::null_mut();
        // SAFETY: the text is NUL-terminated and the out pointer is writable.
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                text.as_ptr(),
                1,
                &mut descriptor,
                std::ptr::null_mut(),
            )
        };
        assert_ne!(ok, 0, "SDDL {sddl}: {}", std::io::Error::last_os_error());
        descriptor
    }

    unsafe fn dacl_of(descriptor: Raw) -> Raw {
        let (mut present, mut defaulted, mut dacl) = (0, 0, std::ptr::null_mut());
        // SAFETY: the descriptor is valid and the out pointers are writable.
        let ok = unsafe {
            GetSecurityDescriptorDacl(descriptor, &mut present, &mut dacl, &mut defaulted)
        };
        assert!(ok != 0 && present != 0, "descriptor without DACL");
        dacl
    }

    unsafe fn entries(acl: *const u8) -> Vec<Ace> {
        // SAFETY: `acl` is a valid ACL; each ACE states its own size.
        unsafe {
            let count = acl.add(4).cast::<u16>().read_unaligned();
            let mut at = acl.add(8);
            (0..count)
                .map(|_| {
                    let sid = at.add(8);
                    let ace = Ace {
                        kind: *at,
                        flags: *at.add(1),
                        mask: at.add(4).cast::<u32>().read_unaligned(),
                        sid: std::slice::from_raw_parts(sid, GetLengthSid(sid) as usize).to_vec(),
                    };
                    at = at.add(usize::from(at.add(2).cast::<u16>().read_unaligned()));
                    ace
                })
                .collect()
        }
    }

    pub fn default_entries() -> Vec<Ace> {
        // SAFETY: the descriptor is freed after its DACL was copied.
        unsafe {
            let sd = descriptor(DEFAULT_DACL);
            let aces = entries(dacl_of(sd).cast());
            LocalFree(sd);
            aces
        }
    }

    type GetSecurity = unsafe extern "system" fn(
        Raw,
        i32,
        u32,
        *mut Raw,
        *mut Raw,
        *mut Raw,
        *mut Raw,
        *mut Raw,
    ) -> u32;
    type SetSecurity =
        unsafe extern "system" fn(Raw, i32, u32, Raw, Raw, *const u8, *const u8) -> u32;

    unsafe extern "system" fn get_security(
        object: Raw,
        kind: i32,
        information: u32,
        owner: *mut Raw,
        group: *mut Raw,
        dacl: *mut Raw,
        sacl: *mut Raw,
        out: *mut Raw,
    ) -> u32 {
        if object as usize != SERVICE {
            // SAFETY: the saved pointer is the import that this hook replaced.
            return unsafe {
                let real: GetSecurity = std::mem::transmute(GET_SECURITY.load(Ordering::SeqCst));
                real(object, kind, information, owner, group, dacl, sacl, out)
            };
        }
        let code = enter("get_security", |f| f.fail.get_security);
        if code == 0 {
            // SAFETY: the caller frees the descriptor with LocalFree, as for
            // the real call, and the DACL points into it.
            unsafe {
                let sd = descriptor(DEFAULT_DACL);
                *dacl = dacl_of(sd);
                *out = sd;
            }
        }
        code
    }

    unsafe extern "system" fn set_security(
        object: Raw,
        kind: i32,
        information: u32,
        owner: Raw,
        group: Raw,
        dacl: *const u8,
        sacl: *const u8,
    ) -> u32 {
        if object as usize != SERVICE {
            // SAFETY: the saved pointer is the import that this hook replaced.
            return unsafe {
                let real: SetSecurity = std::mem::transmute(SET_SECURITY.load(Ordering::SeqCst));
                real(object, kind, information, owner, group, dacl, sacl)
            };
        }
        // SAFETY: the caller passes the new DACL.
        let written = unsafe { entries(dacl) };
        enter("set_security", |f| {
            if f.fail.set_security == 0 {
                f.written = Some(written);
            }
            f.fail.set_security
        })
    }

    unsafe extern "system" fn console_handler(handler: usize, add: i32) -> i32 {
        if handler != 0 && add != 0 {
            CONSOLE.store(handler, Ordering::SeqCst);
        }
        1
    }

    /// Points every import slot of `name` in this executable to `hook`.
    fn redirect(name: &str, hook: usize, original: Option<&AtomicUsize>) -> usize {
        let mut count = 0;
        // SAFETY: walks the PE32+ import directory of the loaded executable and
        // rewrites pointer-sized slots while they are made writable.
        unsafe {
            let base = GetModuleHandleW(std::ptr::null());
            let word = |at: usize| base.add(at).cast::<u32>().read_unaligned() as usize;
            let nt = word(0x3c);
            let mut descriptor = word(nt + 24 + 112 + 8);
            while word(descriptor + 12) != 0 {
                let (names, slots) = (word(descriptor), word(descriptor + 16));
                descriptor += 20;
                if names == 0 {
                    continue;
                }
                for index in 0.. {
                    let thunk = base.add(names + 8 * index).cast::<u64>().read_unaligned();
                    if thunk == 0 {
                        break;
                    }
                    if thunk >> 63 != 0 {
                        continue;
                    }
                    let symbol = base.add(thunk as u32 as usize + 2);
                    if std::ffi::CStr::from_ptr(symbol.cast()).to_bytes() != name.as_bytes() {
                        continue;
                    }
                    let slot = base.add(slots + 8 * index).cast::<usize>().cast_mut();
                    let mut protection = 0;
                    assert_ne!(
                        VirtualProtect(slot.cast(), 8, 4, &mut protection),
                        0,
                        "unprotect {name}"
                    );
                    if let Some(original) = original {
                        original.store(slot.read(), Ordering::SeqCst);
                    }
                    slot.write(hook);
                    VirtualProtect(slot.cast(), 8, protection, &mut protection);
                    count += 1;
                }
            }
        }
        count
    }

    fn require(name: &str, hook: usize, original: Option<&AtomicUsize>) {
        assert!(
            redirect(name, hook, original) > 0,
            "{name} is not redirected: refusing to run against this PC"
        );
    }

    /// Replaces the SCM of this process.
    pub fn install_scm() {
        require("OpenSCManagerW", open_manager as *const () as usize, None);
        require("OpenServiceW", open_service as *const () as usize, None);
        require("CreateServiceW", create_service as *const () as usize, None);
        require(
            "ChangeServiceConfig2W",
            change_config2 as *const () as usize,
            None,
        );
        require(
            "QueryServiceStatusEx",
            query_status as *const () as usize,
            None,
        );
        require("DeleteService", delete_service as *const () as usize, None);
        require(
            "CloseServiceHandle",
            close_service as *const () as usize,
            None,
        );
        require("SetServiceStatus", set_status as *const () as usize, None);
        require(
            "RegisterServiceCtrlHandlerExW",
            register_handler as *const () as usize,
            None,
        );
        require(
            "StartServiceCtrlDispatcherW",
            dispatcher as *const () as usize,
            None,
        );
        require(
            "GetSecurityInfo",
            get_security as *const () as usize,
            Some(&GET_SECURITY),
        );
        require(
            "SetSecurityInfo",
            set_security as *const () as usize,
            Some(&SET_SECURITY),
        );
        // The product imports neither unless it starts or controls a service.
        redirect("StartServiceW", start_service as *const () as usize, None);
        redirect(
            "ControlService",
            control_service as *const () as usize,
            None,
        );
        INSTALLED.store(true, Ordering::SeqCst);
    }

    /// Captures the console handler that tokio registers.
    pub fn install_console() {
        require(
            "SetConsoleCtrlHandler",
            console_handler as *const () as usize,
            None,
        );
    }

    /// Calls the registered handler as Windows does, on another thread.
    pub fn console_event(event: u32) {
        let handler = CONSOLE.load(Ordering::SeqCst);
        assert_ne!(handler, 0, "no console handler is registered");
        // SAFETY: the registered value is a PHANDLER_ROUTINE.
        let call = move || unsafe {
            let handler: unsafe extern "system" fn(u32) -> i32 = std::mem::transmute(handler);
            handler(event)
        };
        // A close event never returns from the handler.
        let thread = std::thread::spawn(call);
        if event != 2 {
            assert!(thread.join().is_ok());
        }
    }

    /// Delivers a control as the SCM does: only one that the service accepts.
    pub fn control(control: u32) -> u32 {
        let ((handler, context), accepted) = {
            let fake = fake();
            (
                fake.handler,
                fake.reports.last().map_or(0, |report| report.accepted),
            )
        };
        let accepted = match control {
            1 => accepted & 1 != 0,
            2 | 3 => accepted & 2 != 0,
            4 => true,
            5 => accepted & 4 != 0,
            _ => false,
        };
        if !accepted {
            return 1061;
        }
        assert_ne!(handler, 0, "the lifetime of the control handler ended");
        if matches!(control, 1 | 5) {
            // The handler library keeps the handler until the first stop or
            // shutdown control only, so it is never called again.
            fake().handler = (0, 0);
        }
        // SAFETY: the registered handler and its context, within their lifetime
        // as checked above, called as by the SCM.
        unsafe {
            let handler: unsafe extern "system" fn(u32, u32, Raw, usize) -> u32 =
                std::mem::transmute(handler);
            handler(control, 0, std::ptr::null_mut(), context)
        }
    }

    pub fn wait_reports(limit: Duration, wanted: impl Fn(&[Report]) -> bool) -> bool {
        let guard = fake();
        let (guard, timeout) = CHANGED
            .wait_timeout_while(guard, limit, |f| !wanted(&f.reports))
            .unwrap_or_else(PoisonError::into_inner);
        drop(guard);
        !timeout.timed_out()
    }

    pub fn argv(command: &[u16]) -> Vec<OsString> {
        let line: Vec<u16> = command.iter().copied().chain(Some(0)).collect();
        let mut count = 0;
        // SAFETY: the line is NUL-terminated; the result holds `count` strings.
        unsafe {
            let arguments = CommandLineToArgvW(line.as_ptr(), &mut count);
            assert!(!arguments.is_null());
            let result = (0..count as usize)
                .map(|index| OsString::from_wide(units(*arguments.add(index))))
                .collect();
            LocalFree(arguments.cast_mut().cast());
            result
        }
    }

    pub fn computer_name() -> String {
        let mut name = [0_u16; 64];
        let mut length = 64;
        // SAFETY: the buffer holds the stated number of units.
        let ok = unsafe { GetComputerNameW(name.as_mut_ptr(), &mut length) };
        assert_ne!(ok, 0, "computer name: {}", std::io::Error::last_os_error());
        String::from_utf16_lossy(&name[..length as usize])
    }

    pub fn sid(text: &str) -> Vec<u8> {
        let text = wide(OsStr::new(text));
        let mut sid: Raw = std::ptr::null_mut();
        // SAFETY: the text is NUL-terminated; the SID is copied, then freed.
        unsafe {
            assert_ne!(ConvertStringSidToSidW(text.as_ptr(), &mut sid), 0);
            let bytes =
                std::slice::from_raw_parts(sid.cast::<u8>(), GetLengthSid(sid.cast()) as usize)
                    .to_vec();
            LocalFree(sid);
            bytes
        }
    }

    pub fn sid_text(sid: &[u8]) -> String {
        let mut text = std::ptr::null();
        // SAFETY: a valid SID in, a LocalAlloc string out.
        unsafe {
            assert_ne!(ConvertSidToStringSidW(sid.as_ptr(), &mut text), 0);
            let result = String::from_utf16_lossy(units(text));
            LocalFree(text.cast_mut().cast());
            result
        }
    }

    /// `domain\name` of a SID of this PC.
    pub fn account_of(sid: &[u8]) -> String {
        let (mut name, mut domain) = ([0_u16; 256], [0_u16; 256]);
        let (mut name_len, mut domain_len, mut kind) = (256, 256, 0);
        // SAFETY: both buffers hold the stated number of units.
        let ok = unsafe {
            LookupAccountSidW(
                std::ptr::null(),
                sid.as_ptr(),
                name.as_mut_ptr(),
                &mut name_len,
                domain.as_mut_ptr(),
                &mut domain_len,
                &mut kind,
            )
        };
        assert_ne!(ok, 0, "account of {}", sid_text(sid));
        let name = String::from_utf16_lossy(&name[..name_len as usize]);
        match domain_len {
            0 => name,
            length => format!(
                "{}\\{name}",
                String::from_utf16_lossy(&domain[..length as usize])
            ),
        }
    }

    pub fn sid_of(account: &str) -> Vec<u8> {
        let account = wide(OsStr::new(account));
        let (mut sid, mut domain) = (vec![0_u8; 256], [0_u16; 256]);
        let (mut sid_len, mut domain_len, mut kind) = (256, 256, 0);
        // SAFETY: both buffers hold the stated sizes.
        let ok = unsafe {
            LookupAccountNameW(
                std::ptr::null(),
                account.as_ptr(),
                sid.as_mut_ptr(),
                &mut sid_len,
                domain.as_mut_ptr(),
                &mut domain_len,
                &mut kind,
            )
        };
        assert_ne!(ok, 0, "account lookup: {}", std::io::Error::last_os_error());
        // SAFETY: the lookup wrote a valid SID.
        sid.truncate(unsafe { GetLengthSid(sid.as_ptr()) } as usize);
        sid
    }

    /// A LUA (not elevated) impersonation token of the current user, and its SID.
    pub fn limited_user() -> (Raw, Vec<u8>) {
        // SAFETY: each out pointer is writable; the handles live until exit.
        unsafe {
            let mut token = std::ptr::null_mut();
            assert_ne!(
                OpenProcessToken(GetCurrentProcess(), 0x000F_01FF, &mut token),
                0
            );
            let mut user = [0_u64; 32];
            let mut used = 0;
            assert_ne!(
                GetTokenInformation(token, 1, user.as_mut_ptr().cast(), 256, &mut used),
                0
            );
            let sid = user[0] as usize as *const u8;
            let sid = std::slice::from_raw_parts(sid, GetLengthSid(sid) as usize).to_vec();
            let mut limited = std::ptr::null_mut();
            // DISABLE_MAX_PRIVILEGE | LUA_TOKEN
            assert_ne!(
                CreateRestrictedToken(
                    token,
                    0x1 | 0x4,
                    0,
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    &mut limited,
                ),
                0
            );
            let mut impersonation = std::ptr::null_mut();
            assert_ne!(DuplicateToken(limited, 2, &mut impersonation), 0);
            (impersonation, sid)
        }
    }

    /// The rights Windows grants `token` under a service DACL.
    pub fn granted(token: Raw, aces: &[Ace]) -> u32 {
        let mut sddl = String::from("O:SYG:SYD:");
        for ace in aces {
            sddl.push_str(&format!("(A;;{:#x};;;{})", ace.mask, sid_text(&ace.sid)));
        }
        let mapping = [0x0002_008D, 0x0002_0002, 0x0002_0170, 0x000F_01FF];
        let mut privileges = [0_u32; 32];
        let (mut length, mut granted, mut status) = (128, 0, 0);
        // SAFETY: the descriptor and token are valid; MAXIMUM_ALLOWED asks for
        // every granted right.
        unsafe {
            let sd = descriptor(&sddl);
            let ok = AccessCheck(
                sd,
                token,
                0x0200_0000,
                &mapping,
                privileges.as_mut_ptr(),
                &mut length,
                &mut granted,
                &mut status,
            );
            assert_ne!(ok, 0, "AccessCheck: {}", std::io::Error::last_os_error());
            LocalFree(sd);
        }
        if status == 0 { 0 } else { granted }
    }
}

// ---------------------------------------------------------------------------
// Servers under the fake boundary.

fn exit_code(code: u8) -> String {
    format!("{:?}", ExitCode::from(code))
}

fn command(action: ServiceAction) -> String {
    // Without the fake, only `service run` is safe: its dispatcher call fails.
    assert!(
        native::installed() || matches!(action, ServiceAction::Run { .. }),
        "refusing to install or uninstall against the real SCM"
    );
    format!("{:?}", crate::service::run(action))
}

/// The service with the application's own control queue in place of the queue
/// that the SCM handler fills.
fn serve_with_queue(
    config: PathBuf,
) -> (
    tokio::sync::mpsc::UnboundedSender<StopRequest>,
    JoinHandle<String>,
) {
    assert!(native::installed(), "the SCM is not replaced");
    let (sender, controls) = tokio::sync::mpsc::unbounded_channel();
    let server = std::thread::spawn(move || {
        let result = vnc_relay_adapters::windows_service::run(move |session| {
            let session = ServiceSession {
                controls,
                status: session.status,
            };
            start(&config, Host::Service(session))
        });
        exit_code(result.unwrap_or_else(|error| panic!("dispatch: {error:?}")))
    });
    (sender, server)
}

fn install(config: &Path, operators: &[String]) -> String {
    command(ServiceAction::Install {
        config: config.to_path_buf(),
        operators: operators.to_vec(),
    })
}

fn serve_as_service(config: PathBuf) -> JoinHandle<String> {
    std::thread::spawn(move || command(ServiceAction::Run { config }))
}

fn serve_in_terminal(config: PathBuf) -> JoinHandle<u8> {
    std::thread::spawn(move || start(&config, Host::Terminal))
}

fn join_within<T>(thread: JoinHandle<T>, limit: Duration, what: &str) -> T {
    let deadline = Instant::now() + limit;
    while !thread.is_finished() {
        assert!(
            Instant::now() < deadline,
            "{what}: still running after {limit:?}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    thread.join().unwrap_or_else(|_| panic!("{what}: panicked"))
}

fn log_path(config: &Path) -> PathBuf {
    config.with_file_name("stdout.log")
}

fn log_lines(config: &Path) -> Vec<serde_json::Value> {
    fs::read_to_string(log_path(config))
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

fn position(lines: &[serde_json::Value], event: &str) -> Option<usize> {
    lines.iter().position(|line| line["event"] == event)
}

fn read_text(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

fn write_text(path: &Path, text: &str) {
    fs::write(path, text).unwrap_or_else(|error| panic!("write {}: {error}", path.display()));
}

/// Replaces the `[log]` table that the fixture appended to its config.
fn set_log(config: &Path, table: &str) {
    let text = read_text(config);
    let at = text
        .find("\n[log]\n")
        .unwrap_or_else(|| panic!("fixture without log table"));
    write_text(config, &format!("{}{table}", &text[..at]));
}

fn wait_running(limit: Duration) {
    assert!(
        native::wait_reports(limit, |reports| reports.iter().any(|r| r.state == 4)),
        "the service never reported running: {:?}",
        native::fake().reports
    );
}

fn assert_closed(stream: &mut TcpStream) {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap_or_else(|error| panic!("read timeout: {error}"));
    let mut byte = [0];
    match stream.read(&mut byte) {
        Ok(0) => {}
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted
            ) => {}
        other => panic!("relay connection stayed open: {other:?}"),
    }
}

/// The record of a forced cleanup of one session.
fn assert_forced(config: &Path, grace: u64) {
    let lines = log_lines(config);
    let started = position(&lines, "shutdown_started");
    let forced = position(&lines, "shutdown_forced");
    let stopped = position(&lines, "server_stopped");
    assert!(
        started.is_some() && started < forced && forced < stopped,
        "{lines:?}"
    );
    let started = &lines[started.unwrap_or_default()];
    assert_eq!(started["trigger"], "requested");
    assert_eq!(started["grace_secs"].as_u64(), Some(grace));
    let forced = &lines[forced.unwrap_or_default()];
    assert_eq!(forced["remaining_sessions"].as_u64(), Some(1));
    let closed = position(&lines, "session_closed").map(|at| &lines[at]);
    assert_eq!(
        closed.map(|line| line["close_cause"].clone()),
        Some("server_shutdown".into()),
        "{lines:?}"
    );
}

/// Checkpoint and wait hint follow the state in every report of one run.
fn assert_progress(reports: &[native::Report]) {
    let mut previous: Option<native::Report> = None;
    for report in reports {
        let pending = matches!(report.state, 2 | 3);
        assert_eq!(report.checkpoint > 0, pending, "{reports:?}");
        assert_eq!(report.hint, if pending { 5_000 } else { 0 }, "{reports:?}");
        match previous {
            Some(last) if last.state == report.state => {
                assert!(pending, "a settled state was reported twice: {reports:?}");
                assert_eq!(report.checkpoint, last.checkpoint + 1, "{reports:?}");
            }
            Some(last) => {
                assert_ne!(last.state, 1, "report after stopped: {reports:?}");
                if pending {
                    assert_eq!(report.checkpoint, 1, "{reports:?}");
                }
            }
            None => {}
        }
        previous = Some(*report);
    }
}

fn states(reports: &[native::Report]) -> Vec<u32> {
    let mut states: Vec<u32> = reports.iter().map(|r| r.state).collect();
    states.dedup();
    states
}

// ---------------------------------------------------------------------------
// FV-177: the closed console.

/// Every sequence of up to three (four) pending console events.
fn console_decisions() {
    native::install_console();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap_or_else(|error| panic!("runtime: {error}"));
    let mut sequences: Vec<Vec<u32>> = vec![Vec::new()];
    let mut from = 0;
    for _ in 0..if crate::fv::extended() { 4 } else { 3 } {
        let to = sequences.len();
        for at in from..to {
            for event in 0..3 {
                let mut next = sequences[at].clone();
                next.push(event);
                sequences.push(next);
            }
        }
        from = to;
    }
    let mut seed = Seed(0x177);
    runtime.block_on(async {
        for events in sequences {
            let mut signal =
                ShutdownSignal::register().unwrap_or_else(|error| panic!("register: {error}"));
            // Probes that show when a delivered event is pending.
            let mut interrupt = tokio::signal::windows::ctrl_c()
                .unwrap_or_else(|error| panic!("Ctrl+C probe: {error}"));
            let mut pause = tokio::signal::windows::ctrl_break()
                .unwrap_or_else(|error| panic!("Ctrl+Break probe: {error}"));
            let mut close = tokio::signal::windows::ctrl_close()
                .unwrap_or_else(|error| panic!("close probe: {error}"));
            for &event in &events {
                native::console_event(event);
                match event {
                    0 => interrupt.recv().await,
                    1 => pause.recv().await,
                    _ => close.recv().await,
                };
            }
            let grace = match seed.below(4) {
                0 => Duration::ZERO,
                1 => Duration::from_millis(1),
                2 => Duration::from_secs(30),
                _ => Duration::from_secs(1 + seed.below(3_600) as u64),
            };
            match tokio::time::timeout(Duration::from_millis(10), signal.wait()).await {
                Err(_) => assert!(events.is_empty(), "{events:?} raised no request"),
                Ok(request) => {
                    assert!(!events.is_empty(), "a request without a console event");
                    let mut requests = Vec::new();
                    begin_relay_shutdown(request, grace, |g| requests.push(g));
                    if events.contains(&2) {
                        assert_eq!(requests, [grace, Duration::ZERO], "{events:?}");
                        crate::fv::hit(if events.contains(&0) {
                            "177 177/B1"
                        } else {
                            "177"
                        });
                    } else {
                        assert_eq!(requests, [grace], "{events:?}");
                        crate::fv::hit("177");
                    }
                }
            }
        }
    });
}

const CLOSE_SCRIPTS: [&[u32]; 6] = [&[2], &[0, 2], &[1, 2], &[2, 0], &[0], &[1]];

/// The console events of `script` on a running server with one session, G=60.
fn console_server(script: &[u32]) {
    native::install_console();
    let fixture = Fixture::new("fv-close", 60);
    let server = serve_in_terminal(fixture.config.clone());
    let deadline = Instant::now() + Duration::from_secs(20);
    while position(&log_lines(&fixture.config), "server_ready").is_none() {
        assert!(!server.is_finished() && Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    let mut pair = RelayPair::start(&fixture, "17700");
    let began = Instant::now();
    for &event in script {
        native::console_event(event);
    }
    if script.contains(&2) {
        let code = join_within(server, Duration::from_secs(5), "console close with G=60");
        assert_eq!(code, 0);
        assert!(began.elapsed() < Duration::from_secs(5));
        assert_closed(&mut pair.viewer);
        assert_closed(&mut pair.server);
        assert_forced(&fixture.config, 60);
        crate::fv::hit(if script.contains(&0) {
            "177 177/B1"
        } else {
            "177"
        });
    } else {
        while position(&log_lines(&fixture.config), "shutdown_started").is_none() {
            assert!(began.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(200));
        pair.transfer();
        pair.finish();
        assert_eq!(join_within(server, Duration::from_secs(10), "shutdown"), 0);
        assert_eq!(
            position(&log_lines(&fixture.config), "shutdown_forced"),
            None
        );
    }
}

#[test]
fn fv_service_console_close_priority() {
    if let Some(role) = role() {
        match role.parse::<usize>() {
            Ok(script) => console_server(CLOSE_SCRIPTS[script]),
            Err(_) => console_decisions(),
        }
        return done();
    }
    isolated("fv_service_console_close_priority", "decide");
    for script in 0..CLOSE_SCRIPTS.len() {
        isolated("fv_service_console_close_priority", &script.to_string());
    }
}

// ---------------------------------------------------------------------------
// FV-181, FV-182: install failures.

const FILE_FAULTS: [(&str, &str, u8); 11] = [
    ("syntax", "config_", 3),
    ("unknown-key", "config_", 3),
    ("log-stdout", "service_log_stdout", 3),
    ("log-default", "service_log_stdout", 3),
    ("config-missing", "config_", 3),
    ("accounts-missing", "accounts", 5),
    ("accounts-empty", "", 5),
    ("accounts-garbled", "accounts", 5),
    ("accounts-directory", "accounts", 5),
    ("tls-missing", "tls_file_invalid", 3),
    ("ticket-missing", "ticket_keys_invalid", 3),
];

/// Breaks the files of a fresh fixture in the named way.
fn break_files(fixture: &Fixture, fault: &str) {
    let config = &fixture.config;
    let accounts = config.with_file_name("admin-accounts.toml");
    let text = read_text(config);
    match fault {
        "syntax" => write_text(config, &format!("[[[\n{text}")),
        "unknown-key" => write_text(config, &format!("{text}bogus = 1\n")),
        "log-stdout" => set_log(config, "\n[log]\noutput = \"stdout\"\n"),
        "log-default" => set_log(config, ""),
        "log-directory" => set_log(config, "\n[log]\noutput = \".\"\n"),
        "config-missing" => fs::remove_file(config).unwrap_or_else(|e| panic!("{e}")),
        "accounts-missing" => fs::remove_file(&accounts).unwrap_or_else(|e| panic!("{e}")),
        "accounts-empty" => write_text(&accounts, "version = 1\n"),
        "accounts-garbled" => write_text(&accounts, "version = [\n"),
        "accounts-directory" => {
            fs::remove_file(&accounts).unwrap_or_else(|e| panic!("{e}"));
            fs::create_dir(&accounts).unwrap_or_else(|e| panic!("{e}"));
        }
        "tls-missing" => write_text(
            config,
            &text.replacen(
                "[management]\n",
                "[management]\ncert_file = \"absent.pem\"\nkey_file = \"absent.key\"\n",
                1,
            ),
        ),
        "ticket-missing" => write_text(
            config,
            &format!(
                "{text}[relay.ticket.viewer]\nenabled = true\nissuer = \"i\"\n\
                 relay_host = \"h\"\npublic_keys_file = \"absent.jwks\"\n"
            ),
        ),
        other => panic!("unknown fault {other}"),
    }
}

/// The names of operators that every Windows PC maps to a user or group.
fn operator_pool() -> Vec<(Vec<u8>, String)> {
    ["S-1-5-32-546", "S-1-5-32-551", "S-1-5-19", "S-1-5-32-545"]
        .iter()
        .map(|text| {
            let sid = native::sid(text);
            let name = native::account_of(&sid);
            (sid, name)
        })
        .collect()
}

/// Announces the expected diagnostics of the next command on stderr.
fn expect_stderr(expected: &[String]) {
    let _ = writeln!(std::io::stderr(), "## {}", expected.join("|"));
}

/// Each block holds only error lines of the expected code, and every expected
/// text. An empty block expects no error line.
fn check_stderr(stderr: &str, blocks: usize) {
    let parts: Vec<&str> = stderr.split("## ").skip(1).collect();
    assert_eq!(parts.len(), blocks, "{stderr}");
    for part in parts {
        let (expected, text) = part.split_once('\n').unwrap_or((part, ""));
        let mut expected = expected.split('|');
        let code = expected.next().unwrap_or_default();
        let errors: Vec<&str> = text.lines().filter(|l| l.starts_with("error[")).collect();
        if code == "-" {
            assert!(errors.is_empty(), "{part}");
            continue;
        }
        assert!(!errors.is_empty(), "no error line: {part}");
        for line in errors {
            assert!(line.starts_with(&format!("error[{code}")), "{part}");
        }
        for wanted in expected {
            assert!(text.contains(wanted), "`{wanted}` is missing: {part}");
        }
    }
}

fn precheck_child() {
    native::install_scm();
    let pool = operator_pool();
    let mut seed = Seed(0x181);
    let rounds = if crate::fv::extended() { 5 } else { 1 };
    for round in 0..rounds {
        let random = 1_100 + seed.below(5_000) as u32;
        let computer = native::computer_name();
        // (fault of the SCM, operator that does not resolve, code, exit)
        let mut cases: Vec<(&str, String, String, u8)> = vec![
            (
                "manager-denied",
                String::new(),
                "service_access_denied".into(),
                1,
            ),
            (
                "manager-error",
                String::new(),
                format!("service_failed|OS 오류 {random}"),
                1,
            ),
            ("exists", String::new(), "service_exists".into(), 1),
            (
                "query-denied",
                String::new(),
                "service_access_denied".into(),
                1,
            ),
            (
                "query-error",
                String::new(),
                format!("service_failed|OS 오류 {random}"),
                1,
            ),
            (
                "operator",
                format!("vnc-relay-absent-{round}-{random}"),
                "service_operator_unknown".into(),
                2,
            ),
            ("operator", computer, "service_operator_unknown".into(), 2),
        ];
        for (fault, code, exit) in FILE_FAULTS {
            cases.push((fault, String::new(), code.into(), exit));
        }
        for (case, unknown, code, exit) in cases {
            native::reset();
            let fixture = Fixture::new("fv-precheck", 5);
            let mut operators: Vec<String> = pool
                .iter()
                .filter(|_| seed.below(2) == 0)
                .map(|(_, name)| name.clone())
                .collect();
            let file_fault = FILE_FAULTS.iter().any(|(fault, _, _)| *fault == case);
            {
                let mut fake = native::fake();
                match case {
                    "manager-denied" => fake.fail.open_manager = 5,
                    "manager-error" => fake.fail.open_manager = random,
                    "exists" => fake.registered = true,
                    "query-denied" => fake.fail.open_service = 5,
                    "query-error" => fake.fail.open_service = random,
                    "operator" => {
                        operators.insert(seed.below(operators.len() + 1), unknown.clone());
                    }
                    _ => {}
                }
            }
            if file_fault {
                break_files(&fixture, case);
            }
            let registered = native::fake().registered;
            expect_stderr(&[code]);
            assert_eq!(
                install(&fixture.config, &operators),
                exit_code(exit),
                "{case}"
            );
            let fake = native::fake();
            assert_eq!(fake.registered, registered, "{case}");
            assert!(
                !fake.calls.contains(&"create") && !fake.calls.contains(&"delete"),
                "{case}: {:?}",
                fake.calls
            );
            // The existence query answered "absent" before the files failed.
            crate::fv::hit(if file_fault && fake.calls.contains(&"open_service") {
                "181 181/B1"
            } else {
                "181"
            });
        }
    }
}

#[test]
fn fv_service_install_precheck_registers_nothing() {
    if role().is_some() {
        precheck_child();
        return done();
    }
    let output = spawn("fv_service_install_precheck_registers_nothing", "run").finish();
    let rounds = if crate::fv::extended() { 5 } else { 1 };
    check_stderr(&output.stderr, rounds * (7 + FILE_FAULTS.len()));
    replay(&output);
}

fn rollback_child() {
    native::install_scm();
    let pool = operator_pool();
    let fixture = Fixture::new("fv-rollback", 5);
    let mut seed = Seed(0x182);
    let rounds = if crate::fv::extended() { 8 } else { 2 };
    for _ in 0..rounds {
        for stage in ["delayed", "get-security", "set-security"] {
            let random = 1_100 + seed.below(5_000) as u32;
            for delete in [0, 5, 1072, random] {
                native::reset();
                let failure = [5, 87, 1332, random][seed.below(4)];
                let first = seed.below(pool.len());
                let operators: Vec<String> = pool
                    .iter()
                    .cycle()
                    .skip(first)
                    .take(1 + seed.below(3))
                    .map(|(_, name)| name.clone())
                    .collect();
                {
                    let mut fake = native::fake();
                    fake.fail.delete = delete;
                    match stage {
                        "delayed" => fake.fail.delayed = failure,
                        "get-security" => fake.fail.get_security = failure,
                        _ => fake.fail.set_security = failure,
                    }
                }
                let mut expected = vec!["service_failed".to_owned(), format!("OS 오류 {failure}")];
                if delete == 0 {
                    expected.push("지웠다".into());
                } else {
                    expected.push(format!("OS 오류 {delete}"));
                    expected.push("sc.exe delete vnc-relay".into());
                }
                expect_stderr(&expected);
                assert_eq!(install(&fixture.config, &operators), exit_code(1));
                let fake = native::fake();
                assert!(fake.calls.contains(&"create") && fake.calls.contains(&"delete"));
                assert_eq!(fake.registered, delete != 0, "{stage} {delete}");
                crate::fv::hit(if stage != "delayed" && delete != 0 {
                    "182 182/B1"
                } else {
                    "182"
                });
            }
        }
    }
}

#[test]
fn fv_service_install_rolls_back_the_registration() {
    if role().is_some() {
        rollback_child();
        return done();
    }
    let output = spawn("fv_service_install_rolls_back_the_registration", "run").finish();
    let rounds = if crate::fv::extended() { 8 } else { 2 };
    check_stderr(&output.stderr, rounds * 12);
    replay(&output);
}

// ---------------------------------------------------------------------------
// FV-183: what the registration holds.

fn registration_child() {
    native::install_scm();
    let fixture = Fixture::new("fv-register", 5);
    let root = fixture
        .config
        .parent()
        .unwrap_or_else(|| panic!("fixture directory"))
        .to_path_buf();
    let text = read_text(&fixture.config);
    let accounts = read_text(&fixture.config.with_file_name("admin-accounts.toml"));
    let mut names = vec!["plain", "with space", "한글 설정", "p(1) & q", "deep/er"];
    if crate::fv::extended() {
        names.extend(["x.y", "  two  spaces", "a'b", "%TEMP%", "tail^"]);
    }
    let mut seed = Seed(0x183);
    for name in names {
        let directory = root.join(name);
        fs::create_dir_all(&directory).unwrap_or_else(|e| panic!("{e}"));
        write_text(&directory.join("relay.toml"), &text);
        write_text(&directory.join("admin-accounts.toml"), &accounts);
        let leaf = name.rsplit('/').next().unwrap_or(name);
        let relative = match seed.below(3) {
            0 => format!("{name}/relay.toml"),
            1 => format!(".\\{name}\\relay.toml"),
            _ => format!("{name}/../{leaf}/./relay.toml"),
        };
        std::env::set_current_dir(&root).unwrap_or_else(|e| panic!("{e}"));
        native::reset();
        assert_eq!(
            install(Path::new(&relative), &[]),
            exit_code(0),
            "{relative}"
        );
        let created = {
            let fake = native::fake();
            assert!(fake.registered && fake.state == 1, "{relative}");
            assert!(!fake.calls.contains(&"start") && !fake.calls.contains(&"control"));
            assert_eq!(fake.delayed_start, Some(1), "delayed automatic start");
            fake.created
                .clone()
                .unwrap_or_else(|| panic!("no registration"))
        };
        assert_eq!(created.name, "vnc-relay");
        assert_eq!(created.display, "VNC Relay");
        assert_eq!(created.account.as_deref(), Some(r"NT SERVICE\vnc-relay"));
        assert!(!created.password && !created.dependencies);
        // Own process, automatic start, normal error control.
        assert_eq!(
            (
                created.service_type,
                created.start_type,
                created.error_control
            ),
            (0x10, 2, 1)
        );
        let arguments = native::argv(&created.command);
        let executable = std::env::current_exe().unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(arguments.len(), 5, "{arguments:?}");
        assert_eq!(Path::new(&arguments[0]), executable);
        assert_eq!(
            arguments[1..4],
            ["service", "run", "--config"].map(OsString::from)
        );
        let registered = PathBuf::from(&arguments[4]);
        assert!(registered.is_absolute(), "{registered:?}");
        let canonical = |path: &Path| fs::canonicalize(path).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(canonical(&registered), canonical(Path::new(&relative)));
        if !arguments
            .iter()
            .any(|a| a.to_string_lossy().contains([' ', '\t', '"']))
        {
            assert!(!created.command.contains(&u16::from(b'"')));
        }
        crate::fv::hit("183");

        // The SCM starts the registered command from another directory.
        std::env::set_current_dir(std::env::temp_dir()).unwrap_or_else(|e| panic!("{e}"));
        let Ok(cli::Command::Service(action @ ServiceAction::Run { .. })) = cli::parse(arguments)
        else {
            panic!("the registered command is not `service run`");
        };
        native::reset();
        let _ = fs::remove_file(log_path(&fixture.config));
        let server = std::thread::spawn(move || command(action));
        wait_running(Duration::from_secs(20));
        let reply = shutdown::send(fixture.ports[1], "GET", "/readyz", &[], "");
        assert_eq!(reply.status, 200);
        assert_eq!(native::control(1), 0);
        assert_eq!(
            join_within(server, Duration::from_secs(10), "stop"),
            exit_code(0)
        );
        crate::fv::hit("183 183/B1");
    }
    std::env::set_current_dir(std::env::temp_dir()).unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn fv_service_install_registers_and_scm_launches() {
    if role().is_some() {
        registration_child();
        return done();
    }
    isolated("fv_service_install_registers_and_scm_launches", "run");
}

// ---------------------------------------------------------------------------
// FV-184: operator rights.

/// Start, stop, query status, query config (cli-v1 §1.9).
const OPERATOR_RIGHTS: u32 = 0x10 | 0x20 | 0x4 | 0x1;

fn mask_of(aces: &[native::Ace], sid: &[u8]) -> u32 {
    aces.iter()
        .filter(|ace| ace.sid == sid)
        .fold(0, |mask, ace| mask | ace.mask)
}

fn grant_child() {
    native::install_scm();
    let fixture = Fixture::new("fv-grant", 5);
    let (token, current) = native::limited_user();
    // The built-in Guest user: the SID of this computer and RID 501.
    let guest = {
        let machine = native::sid_text(&native::sid_of(&native::computer_name()));
        native::sid(&format!("{machine}-501"))
    };
    // Users, groups, and two trustees that the default DACL already names.
    let mut pool: Vec<Vec<u8>> = [
        "S-1-5-32-546",
        "S-1-5-32-551",
        "S-1-5-19",
        "S-1-5-20",
        "S-1-5-4",
        "S-1-5-32-544",
    ]
    .iter()
    .map(|text| native::sid(text))
    .collect();
    pool.push(current.clone());
    pool.push(guest.clone());
    let backup = native::sid("S-1-5-32-551");
    let unlisted = vec![guest.clone(), backup.clone()];
    let listed = vec![current.clone(), backup.clone()];
    let mut sets: Vec<Vec<Vec<u8>>> = vec![Vec::new(), unlisted.clone(), listed.clone()];
    sets.extend(pool.iter().map(|sid| vec![sid.clone()]));
    sets.push(vec![backup.clone(), backup.clone()]);
    let mut seed = Seed(0x184);
    for _ in 0..if crate::fv::extended() { 120 } else { 20 } {
        let mut set: Vec<Vec<u8>> = pool
            .iter()
            .filter(|_| seed.below(3) == 0)
            .cloned()
            .collect();
        if !set.is_empty() {
            let by = seed.below(set.len());
            set.rotate_left(by);
        }
        sets.push(set);
    }
    let default = native::default_entries();
    for set in sets {
        native::reset();
        let names: Vec<String> = set.iter().map(|sid| native::account_of(sid)).collect();
        assert_eq!(install(&fixture.config, &names), exit_code(0), "{names:?}");
        let written = {
            let fake = native::fake();
            assert!(fake.registered);
            if set.is_empty() {
                assert!(fake.written.is_none() && !fake.calls.contains(&"set_security"));
            }
            fake.written.clone()
        };
        assert_eq!(written.is_some(), !set.is_empty(), "{names:?}");
        let new = written.unwrap_or_else(|| default.clone());
        for ace in &new {
            assert_eq!((ace.kind, ace.flags), (0, 0), "plain allow entries only");
            assert!(
                set.contains(&ace.sid) || default.contains(ace),
                "{names:?}: an entry of no operator changed: {ace:?}"
            );
        }
        for ace in default.iter().filter(|ace| !set.contains(&ace.sid)) {
            assert!(new.contains(ace), "{names:?}: default entry lost: {ace:?}");
        }
        for sid in set.iter().chain(default.iter().map(|ace| &ace.sid)) {
            let added = if set.contains(sid) {
                OPERATOR_RIGHTS
            } else {
                0
            };
            assert_eq!(
                mask_of(&new, sid),
                mask_of(&default, sid) | added,
                "{names:?}: {}",
                native::sid_text(sid)
            );
        }
        if set == unlisted || set == listed {
            // A user and a group as operators, judged by Windows for a user
            // without elevation.
            let before = native::granted(token, &default);
            let after = native::granted(token, &new);
            if set == listed {
                assert_eq!(after, before | OPERATOR_RIGHTS);
            } else {
                assert_eq!(after, before);
                assert_eq!(after & 0x30, 0, "an unlisted user may start or stop");
            }
            crate::fv::hit("184 184/B1");
        } else {
            crate::fv::hit("184");
        }
    }
}

#[test]
fn fv_service_install_grants_only_operators() {
    if role().is_some() {
        grant_child();
        return done();
    }
    isolated("fv_service_install_grants_only_operators", "run");
}

// ---------------------------------------------------------------------------
// FV-185: uninstall.

fn uninstall_child() {
    native::install_scm();
    // (initial state, state raced in on open, open, query, delete failures)
    let mut cases: Vec<(u32, u32, u32, u32, u32)> = Vec::new();
    for state in 1..=7 {
        cases.push((state, 0, 0, 0, 0));
    }
    for race in [2, 3, 4] {
        cases.push((1, race, 0, 0, 0));
    }
    cases.push((4, 1, 0, 0, 0));
    for open in [1060, 5, 87] {
        cases.push((1, 0, open, 0, 0));
    }
    for error in [5, 87] {
        cases.push((1, 0, 0, error, 0));
    }
    for delete in [5, 1072, 6] {
        cases.push((1, 0, 0, 0, delete));
    }
    let mut seed = Seed(0x185);
    for _ in 0..if crate::fv::extended() { 300 } else { 40 } {
        let pick = |seed: &mut Seed, values: &[u32]| values[seed.below(values.len())];
        cases.push((
            1 + seed.below(7) as u32,
            pick(&mut seed, &[0, 0, 1, 2, 4]),
            pick(&mut seed, &[0, 0, 0, 0, 1060, 5]),
            pick(&mut seed, &[0, 0, 0, 0, 5]),
            pick(&mut seed, &[0, 0, 0, 5, 1072]),
        ));
    }
    for (state, race, open, query, delete) in cases {
        native::reset();
        {
            let mut fake = native::fake();
            fake.registered = open != 1060;
            fake.state = state;
            fake.race = race;
            fake.fail.open_service = if open == 1060 { 0 } else { open };
            fake.fail.query = query;
            fake.fail.delete = delete;
        }
        let observed = if race == 0 { state } else { race };
        let deletes = open == 0 && query == 0 && observed == 1;
        let denied_or_failed = |code: u32| {
            if code == 5 {
                "service_access_denied".to_owned()
            } else {
                format!("service_failed|OS 오류 {code}")
            }
        };
        let error = if open == 1060 {
            Some("service_not_found".to_owned())
        } else if open != 0 {
            Some(denied_or_failed(open))
        } else if query != 0 {
            Some(denied_or_failed(query))
        } else if observed != 1 {
            Some("service_running".to_owned())
        } else {
            (delete != 0).then(|| denied_or_failed(delete))
        };
        expect_stderr(&[error.clone().unwrap_or_else(|| "-".to_owned())]);
        say("## uninstall");
        assert_eq!(
            command(ServiceAction::Uninstall),
            exit_code(u8::from(error.is_some()))
        );
        say(if error.is_some() {
            "\n## refused"
        } else {
            "\n## removed"
        });
        let fake = native::fake();
        assert_eq!(
            fake.calls.contains(&"delete"),
            deletes,
            "{state} {race} {open} {query}: {:?}",
            fake.calls
        );
        assert_eq!(fake.registered, open != 1060 && !(deletes && delete == 0));
        crate::fv::hit(if race > 1 && open == 0 && query == 0 {
            "185 185/B1"
        } else {
            "185"
        });
    }
}

#[test]
fn fv_service_uninstall_deletes_only_a_stopped_service() {
    if role().is_some() {
        uninstall_child();
        return done();
    }
    let output = spawn("fv_service_uninstall_deletes_only_a_stopped_service", "run").finish();
    let blocks = output.stdout.matches("## uninstall").count();
    assert!(blocks > 40, "{}", output.stdout.len());
    check_stderr(&output.stderr, blocks);
    // The success sentence appears exactly for the removals.
    for part in output.stdout.split("## uninstall").skip(1) {
        let (written, outcome) = part.split_once("## ").unwrap_or((part, ""));
        assert_eq!(
            written.contains("서비스 'vnc-relay'를 제거했다."),
            outcome.starts_with("removed"),
            "{part}"
        );
    }
    replay(&output);
}

// ---------------------------------------------------------------------------
// FV-186: no SCM connection, no service body.

fn assert_body_not_started(fixture: &Fixture) {
    assert!(
        !log_path(&fixture.config).exists(),
        "the body opened the log"
    );
    for port in fixture.ports {
        assert!(
            TcpListener::bind(("127.0.0.1", port)).is_ok(),
            "a listener is open on {port}"
        );
    }
}

/// The `--config` forms of a `service run` that is typed in a terminal.
const TERMINAL_FORMS: usize = 3;

/// One `service run` against the real dispatcher. A process connects to the
/// dispatcher once, so each form has its own process.
fn terminal_child(form: usize) {
    let fixture = Fixture::new("fv-terminal", 5);
    let config = fixture
        .config
        .to_str()
        .unwrap_or_else(|| panic!("temp path"))
        .to_owned();
    let form: Vec<String> = match form {
        0 => vec!["--config".into(), config],
        1 => vec![format!("--config={config}")],
        _ => vec!["--config".into(), format!("{config}.absent")],
    };
    let arguments = ["vnc-relay", "service", "run"]
        .into_iter()
        .map(str::to_owned)
        .chain(form)
        .map(OsString::from);
    let Ok(cli::Command::Service(action @ ServiceAction::Run { .. })) = cli::parse(arguments)
    else {
        panic!("not a `service run` command");
    };
    expect_stderr(&["service_controller_unavailable".to_owned()]);
    assert_eq!(command(action), exit_code(2));
    assert_body_not_started(&fixture);
    crate::fv::hit("186 186/B1");
}

fn dispatch_child() {
    native::install_scm();
    let fixture = Fixture::new("fv-dispatch", 5);
    let mut seed = Seed(0x186);
    let mut codes = vec![1063, 5, 87, 1056];
    for _ in 0..if crate::fv::extended() { 60 } else { 8 } {
        codes.push(1_100 + seed.below(8_000) as u32);
    }
    for code in codes {
        for register in [false, true] {
            if register && code == 1063 {
                continue;
            }
            native::reset();
            if register {
                native::fake().fail.register = code;
            } else {
                native::fake().fail.dispatch = code;
            }
            let not_service = !register && code == 1063;
            expect_stderr(&[if not_service {
                "service_controller_unavailable".to_owned()
            } else {
                "-".to_owned()
            }]);
            let result = command(ServiceAction::Run {
                config: fixture.config.clone(),
            });
            assert_eq!(result, exit_code(if not_service { 2 } else { 1 }), "{code}");
            assert!(native::fake().reports.is_empty(), "{code}");
            assert_body_not_started(&fixture);
            crate::fv::hit("186");
        }
    }
}

#[test]
fn fv_service_run_without_scm_starts_nothing() {
    if let Some(role) = role() {
        match role.parse() {
            Ok(form) => terminal_child(form),
            Err(_) => dispatch_child(),
        }
        return done();
    }
    for form in 0..TERMINAL_FORMS {
        let output = spawn(
            "fv_service_run_without_scm_starts_nothing",
            &form.to_string(),
        )
        .finish();
        check_stderr(&output.stderr, 1);
        replay(&output);
    }
    let output = spawn("fv_service_run_without_scm_starts_nothing", "dispatch").finish();
    let random = if crate::fv::extended() { 60 } else { 8 };
    check_stderr(&output.stderr, 7 + 2 * random);
    replay(&output);
}

// ---------------------------------------------------------------------------
// FV-187: a service needs a log file.

fn assert_start_refused(fixture: &Fixture, result: &str, code: u8) {
    assert_eq!(result, exit_code(code));
    let reports = native::fake().reports.clone();
    assert_progress(&reports);
    assert_eq!(states(&reports), [2, 1], "{reports:?}");
    let last = reports.last().unwrap_or_else(|| panic!("no report"));
    assert_eq!((last.win32, last.specific), (1066, u32::from(code)));
    assert_eq!(position(&log_lines(&fixture.config), "server_ready"), None);
}

fn stdout_log_child() {
    native::install_scm();
    let mut tables = vec![
        "\n[log]\noutput = \"stdout\"\n",
        "\n[log]\noutput = 'stdout'\n",
        "\n[log]\n",
        "",
    ];
    if crate::fv::extended() {
        tables.extend([
            "\n[log]\noutput = \"\"\"stdout\"\"\"\n",
            "\n[log]\noutput = \"std\\u006fut\"\n",
        ]);
    }
    for table in tables {
        let fixture = Fixture::new("fv-stdout", 5);
        set_log(&fixture.config, table);
        native::reset();
        let server = serve_as_service(fixture.config.clone());
        let result = join_within(server, Duration::from_secs(10), "start with a stdout log");
        assert_start_refused(&fixture, &result, 3);
        assert_body_not_started(&fixture);
        crate::fv::hit("187");

        // Installed with a log file, then edited before the SCM starts it.
        let fixture = Fixture::new("fv-edited", 5);
        native::reset();
        assert_eq!(install(&fixture.config, &[]), exit_code(0));
        let registered = native::fake()
            .created
            .clone()
            .unwrap_or_else(|| panic!("no registration"));
        set_log(&fixture.config, table);
        let Ok(cli::Command::Service(action @ ServiceAction::Run { .. })) =
            cli::parse(native::argv(&registered.command))
        else {
            panic!("the registered command is not `service run`");
        };
        native::reset();
        let server = std::thread::spawn(move || command(action));
        let result = join_within(server, Duration::from_secs(10), "start after the edit");
        assert_start_refused(&fixture, &result, 3);
        assert_body_not_started(&fixture);
        crate::fv::hit("187 187/B1");
    }
}

#[test]
fn fv_service_refuses_a_stdout_log() {
    if role().is_some() {
        stdout_log_child();
        return done();
    }
    isolated("fv_service_refuses_a_stdout_log", "run");
}

// ---------------------------------------------------------------------------
// FV-188, FV-189: readiness and exit codes of the start.

const STARTS: [(&str, u8); 16] = [
    ("ok", 0),
    ("report-lost", 0),
    ("syntax", 3),
    ("unknown-key", 3),
    ("log-directory", 3),
    ("config-missing", 3),
    ("accounts-missing", 5),
    ("accounts-empty", 5),
    ("accounts-garbled", 5),
    ("accounts-directory", 5),
    ("tls-missing", 3),
    ("ticket-missing", 3),
    ("port-0", 4),
    ("port-1", 4),
    ("port-2", 4),
    ("port-3", 4),
];

fn start_child(name: &str, code: u8) {
    native::install_scm();
    let fixture = Fixture::new("fv-start", 5);
    if name == "report-lost" {
        return report_lost(&fixture);
    }
    let mut holder = None;
    if let Some(port) = name.strip_prefix("port-") {
        let port = fixture.ports[port.parse::<usize>().unwrap_or_default()];
        holder = Some(TcpListener::bind(("127.0.0.1", port)).unwrap_or_else(|e| panic!("{e}")));
    } else if name != "ok" {
        break_files(&fixture, name);
    }
    native::fake().log = Some(log_path(&fixture.config));
    if name == "ok" {
        let server = serve_as_service(fixture.config.clone());
        wait_running(Duration::from_secs(20));
        let reply = shutdown::send(fixture.ports[1], "GET", "/readyz", &[], "");
        assert_eq!(reply.status, 200);
        let reports = native::fake().reports.clone();
        assert_eq!(states(&reports), [2, 4]);
        assert!(reports.iter().all(|r| r.state != 4 || r.ready_logged));
        assert_eq!(native::control(1), 0);
        assert_eq!(
            join_within(server, Duration::from_secs(10), "stop"),
            exit_code(0)
        );
        let reports = native::fake().reports.clone();
        assert_progress(&reports);
        assert_eq!(states(&reports), [2, 4, 3, 1], "{reports:?}");
        let last = reports.last().unwrap_or_else(|| panic!("no report"));
        assert_eq!((last.win32, last.specific), (0, 0));
        crate::fv::hit("188 190");
    } else {
        // The terminal start of the same files gives the CLI exit code.
        let terminal = serve_in_terminal(fixture.config.clone());
        assert_eq!(
            join_within(terminal, Duration::from_secs(10), "terminal start"),
            code
        );
        let server = serve_as_service(fixture.config.clone());
        let result = join_within(server, Duration::from_secs(10), "failed start");
        assert_start_refused(&fixture, &result, code);
        let both = name == "accounts-directory" || name.starts_with("port-");
        crate::fv::hit(if both {
            "188 189 189/B1 190"
        } else {
            "188 189 190"
        });
    }
    drop(holder);
}

/// Readiness changes, then the SCM fails to take the running report.
fn report_lost(fixture: &Fixture) {
    {
        let mut fake = native::fake();
        fake.fail.report = 6;
        fake.log = Some(log_path(&fixture.config));
    }
    let (controls, server) = serve_with_queue(fixture.config.clone());
    let deadline = Instant::now() + Duration::from_secs(20);
    while native::fake().lost.is_empty() {
        assert!(!server.is_finished() && Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    let reply = shutdown::send(fixture.ports[1], "GET", "/readyz", &[], "");
    assert_eq!(reply.status, 200);
    std::thread::sleep(Duration::from_millis(1_200));
    {
        let fake = native::fake();
        assert_eq!(fake.lost.len(), 1, "{:?}", fake.lost);
        assert!(fake.lost[0].ready_logged);
        assert_eq!(states(&fake.reports), [2], "{:?}", fake.reports);
    }
    assert!(controls.send(StopRequest::Stop).is_ok());
    assert_eq!(
        join_within(server, Duration::from_secs(10), "stop"),
        exit_code(0)
    );
    let reports = native::fake().reports.clone();
    assert_eq!(states(&reports), [2, 3, 1], "{reports:?}");
    crate::fv::hit("188 188/B1");
}

#[test]
fn fv_service_reports_running_and_exit_codes() {
    if let Some(role) = role() {
        let (name, code) = STARTS[role.parse::<usize>().unwrap_or_else(|e| panic!("{e}"))];
        start_child(name, code);
        return done();
    }
    for case in 0..STARTS.len() {
        isolated(
            "fv_service_reports_running_and_exit_codes",
            &case.to_string(),
        );
    }
}

// ---------------------------------------------------------------------------
// FV-190: checkpoints of generated status sequences.

#[derive(Debug, Clone, Copy, PartialEq)]
enum Op {
    Running,
    Stopping,
    Pause,
    /// Waits for the next checkpoint, or sees that none comes.
    Tick,
}

fn script(case: u64) -> (Vec<Op>, u8) {
    use Op::{Running, Stopping, Tick};
    match case {
        0 => (vec![Tick, Running, Tick], 0),
        1 => (vec![Tick], 4),
        2 => (vec![Running, Stopping, Tick], 0),
        3 => (vec![Stopping, Tick], 5),
        _ => {
            let mut seed = Seed(0x190 + case * 0x9E37);
            // The server never reports running again once it is stopping.
            let mut stopping = false;
            let ops = (0..2 + seed.below(5))
                .map(|_| [Running, Stopping, Op::Pause, Tick][seed.below(4)])
                .filter(|&op| {
                    stopping |= op == Stopping;
                    !(stopping && op == Running)
                })
                .collect();
            (ops, [0, 1, 3, 4, 5][seed.below(5)])
        }
    }
}

fn report_child(case: u64) {
    native::install_scm();
    let (ops, code) = script(case);
    let expected = Arc::new(Mutex::new(vec![2_u32]));
    let raced = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let body = {
        let (ops, expected, raced) = (ops.clone(), Arc::clone(&expected), Arc::clone(&raced));
        move |session: ServiceSession| {
            let mut ticked = false;
            for op in ops {
                let mut states = expected.lock().unwrap_or_else(PoisonError::into_inner);
                let state = states.last().copied().unwrap_or_default();
                let mut next = state;
                match op {
                    Op::Running => {
                        session.status.running();
                        next = 4;
                    }
                    Op::Stopping => {
                        session.status.stopping();
                        next = 3;
                    }
                    Op::Pause => std::thread::sleep(Duration::from_millis(30)),
                    Op::Tick => {}
                }
                if next != state {
                    states.push(next);
                    if ticked && next == 4 {
                        raced.store(true, Ordering::SeqCst);
                    }
                }
                if op == Op::Tick {
                    let count = native::fake().reports.len();
                    if next == 4 {
                        std::thread::sleep(Duration::from_millis(1_200));
                        assert_eq!(native::fake().reports.len(), count, "running ticked");
                        ticked = false;
                    } else {
                        assert!(
                            native::wait_reports(Duration::from_secs(4), |r| r.len() > count),
                            "no checkpoint in a pending state"
                        );
                        ticked = true;
                    }
                } else {
                    ticked = false;
                }
            }
            if ticked {
                raced.store(true, Ordering::SeqCst);
            }
            code
        }
    };
    let result = vnc_relay_adapters::windows_service::run(body);
    assert_eq!(result, Ok(code));
    let count = native::fake().reports.len();
    std::thread::sleep(Duration::from_millis(1_200));
    let reports = native::fake().reports.clone();
    assert_eq!(reports.len(), count, "a report after stopped");
    let mut expected = expected
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    expected.push(1);
    assert_eq!(states(&reports), expected, "{ops:?}");
    assert_progress(&reports);
    for report in &reports {
        let accepted = match report.state {
            4 => 1 | 4,
            3 => 4,
            _ => 0,
        };
        assert_eq!(report.accepted, accepted, "{reports:?}");
    }
    let last = reports.last().unwrap_or_else(|| panic!("no report"));
    let exit = if code == 0 {
        (0, 0)
    } else {
        (1066, u32::from(code))
    };
    assert_eq!((last.win32, last.specific), exit);
    crate::fv::hit(if raced.load(Ordering::SeqCst) {
        "190 190/B1"
    } else {
        "190"
    });
}

#[test]
fn fv_service_checkpoints_only_while_pending() {
    if let Some(role) = role() {
        report_child(role.parse().unwrap_or_else(|e| panic!("{e}")));
        return done();
    }
    let cases: u64 = if crate::fv::extended() { 64 } else { 12 };
    for batch in (0..cases).collect::<Vec<_>>().chunks(4) {
        let children: Vec<Child> = batch
            .iter()
            .map(|case| {
                spawn(
                    "fv_service_checkpoints_only_while_pending",
                    &case.to_string(),
                )
            })
            .collect();
        for child in children {
            replay(&child.finish());
        }
    }
}

// ---------------------------------------------------------------------------
// FV-191: stop applies G, system shutdown ends it.

#[test]
fn fv_service_controls_map_to_shutdown_requests() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap_or_else(|error| panic!("runtime: {error}"));
    let mut seed = Seed(0x191);
    for _ in 0..if crate::fv::extended() { 2_000 } else { 200 } {
        let (sender, receiver) = tokio::sync::mpsc::unbounded_channel();
        let controls: Vec<bool> = (0..1 + seed.below(5)).map(|_| seed.below(2) == 0).collect();
        for &shutdown in &controls {
            let control = if shutdown {
                StopRequest::SystemShutdown
            } else {
                StopRequest::Stop
            };
            assert!(sender.send(control).is_ok());
        }
        let grace = Duration::from_millis(seed.below(100_000) as u64);
        let mut requests = Requests::Service(receiver);
        for shutdown in controls {
            let mut graces = Vec::new();
            begin_relay_shutdown(runtime.block_on(requests.wait()), grace, |g| graces.push(g));
            if shutdown {
                assert_eq!(graces, [grace, Duration::ZERO]);
            } else {
                assert_eq!(graces, [grace]);
            }
            crate::fv::hit("191");
        }
    }
}

/// A running service with one active session and grace `grace`.
fn controlled_server(grace: u64) -> (Fixture, JoinHandle<String>, RelayPair) {
    native::install_scm();
    let fixture = Fixture::new("fv-control", grace);
    let server = serve_as_service(fixture.config.clone());
    wait_running(Duration::from_secs(20));
    let pair = RelayPair::start(&fixture, "19100");
    (fixture, server, pair)
}

fn request_stop(pair: &mut RelayPair) {
    // Interrogate is answered and changes nothing.
    assert_eq!(native::control(4), 0);
    let accepted = native::fake().reports.last().map(|r| r.accepted);
    assert_eq!(accepted, Some(1 | 4), "stop and system shutdown");
    pair.transfer();
    assert_eq!(native::control(1), 0);
    assert!(native::wait_reports(Duration::from_secs(5), |reports| {
        reports.iter().any(|r| r.state == 3)
    }));
    // The SCM refuses a second stop; only a system shutdown may follow.
    let accepted = native::fake().reports.last().map(|r| r.accepted);
    assert_eq!(accepted, Some(4));
    std::thread::sleep(Duration::from_millis(200));
    pair.transfer();
}

fn assert_service_stopped(server: JoinHandle<String>, limit: Duration, what: &str) {
    assert_eq!(join_within(server, limit, what), exit_code(0));
    let reports = native::fake().reports.clone();
    assert_progress(&reports);
    assert_eq!(states(&reports), [2, 4, 3, 1], "{reports:?}");
    assert_eq!(reports.last().map(|r| (r.win32, r.specific)), Some((0, 0)));
}

fn control_child(case: &str) {
    match case {
        "shutdown" => {
            let (fixture, server, mut pair) = controlled_server(60);
            assert_eq!(native::control(5), 0);
            assert_service_stopped(server, Duration::from_secs(5), "system shutdown");
            assert_closed(&mut pair.viewer);
            assert_closed(&mut pair.server);
            assert_forced(&fixture.config, 60);
        }
        "stop-finish" => {
            let (fixture, server, mut pair) = controlled_server(60);
            request_stop(&mut pair);
            pair.finish();
            assert_service_stopped(server, Duration::from_secs(10), "drained stop");
            assert_eq!(
                position(&log_lines(&fixture.config), "shutdown_forced"),
                None
            );
        }
        grace => {
            let grace: u64 = grace.parse().unwrap_or_else(|e| panic!("{e}"));
            let (fixture, server, mut pair) = controlled_server(grace);
            let began = Instant::now();
            request_stop(&mut pair);
            assert_service_stopped(server, Duration::from_secs(grace + 8), "stop with grace");
            assert!(began.elapsed() >= Duration::from_secs(grace), "G cut short");
            assert_closed(&mut pair.viewer);
            assert_closed(&mut pair.server);
            assert_forced(&fixture.config, grace);
        }
    }
    crate::fv::hit("191");
}

#[test]
fn fv_service_stop_applies_grace_and_shutdown_forces() {
    if let Some(role) = role() {
        control_child(&role);
        return done();
    }
    let mut cases = vec!["shutdown", "stop-finish", "1", "2"];
    if crate::fv::extended() {
        cases.extend(["3", "5"]);
    }
    for case in cases {
        isolated("fv_service_stop_applies_grace_and_shutdown_forces", case);
    }
}

/// A system shutdown that arrives during the stop grace, instead of the second
/// stop that the SCM refuses. Both requests enter through the application's
/// control queue; delivery by the SCM handler is outside this case.
#[test]
fn fv_service_shutdown_during_stop_grace_forces() {
    if let Some(role) = role() {
        let grace = role.parse().unwrap_or_else(|e| panic!("{e}"));
        native::install_scm();
        let fixture = Fixture::new("fv-queued", grace);
        let (controls, server) = serve_with_queue(fixture.config.clone());
        wait_running(Duration::from_secs(20));
        let mut pair = RelayPair::start(&fixture, "19101");
        assert!(controls.send(StopRequest::Stop).is_ok());
        assert!(native::wait_reports(Duration::from_secs(5), |reports| {
            reports.iter().any(|r| r.state == 3)
        }));
        let accepted = native::fake().reports.last().map(|r| r.accepted);
        assert_eq!(accepted, Some(4), "only a system shutdown may follow");
        std::thread::sleep(Duration::from_millis(200));
        pair.transfer();
        assert!(controls.send(StopRequest::SystemShutdown).is_ok());
        assert_service_stopped(
            server,
            Duration::from_secs(5),
            "system shutdown during the stop grace did not force the cleanup",
        );
        assert_closed(&mut pair.viewer);
        assert_closed(&mut pair.server);
        assert_forced(&fixture.config, grace);
        crate::fv::hit("191 191/B1");
        return done();
    }
    for grace in ["60", "30"] {
        isolated("fv_service_shutdown_during_stop_grace_forces", grace);
    }
}
