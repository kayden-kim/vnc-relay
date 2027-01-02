// attach: crates/adapters/tests/accounts_contract.rs
//! FV-211..213, FV-215, FV-216: the real `AdminService` over the real account
//! file and Argon2id hasher in a scratch directory. Only the operator's typing
//! is scripted. Expected values follow cli-v1 §1.4–§1.6 and §2.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};

use vnc_relay_adapters::accounts_file::{
    self, AccountsFile, Argon2PasswordHashGateway, Argon2PasswordVerifyGateway, HashFloor,
};
use vnc_relay_application::accounts::{
    AccountsError, AdminError, AdminService, Diagnostic, LoadedAccounts, Warning,
};
use vnc_relay_application::ports::{
    AccountInputGateway, AccountStore, InputError, PasswordHashGateway, PasswordVerifyGateway,
};
use vnc_relay_domain::account::{Account, Argon2Params, Name, PasswordHash};

/// Cheap parameters: the properties here do not depend on the cost.
const PARAMS: Argon2Params = Argon2Params {
    memory_kib: 64,
    iterations: 1,
    parallelism: 1,
};
const NAMES: [&str; 4] = ["alice", "bob", "carol", "dave"];
const PASSWORD: &str = "correct horse battery";

struct Rng(u64);

impl Rng {
    fn below(&mut self, bound: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % bound as u64) as usize
    }
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "vnc-relay-fv-accounts-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn file(&self) -> PathBuf {
        self.0.join("accounts.toml")
    }

    fn lock(&self) -> PathBuf {
        self.0.join("accounts.toml.lock")
    }

    fn temp(&self) -> PathBuf {
        self.0
            .join(format!("accounts.toml.{}.tmp", std::process::id()))
    }

    fn entries(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.0)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn name(text: &str) -> Name {
    Name::parse(text).unwrap()
}

/// A syntactically valid record that no password matches. `tag` tells records
/// apart.
fn fixed_hash(tag: usize) -> PasswordHash {
    let letter = char::from(b'A' + (tag % 26) as u8);
    PasswordHash::parse(&format!(
        "$argon2id$v=19$m=19456,t=2,p=1$AAAAAAAAAAAAAAAAAAAAAA${}AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        letter
    ))
    .unwrap()
}

fn account(text: &str, tag: usize) -> Account {
    Account {
        name: name(text),
        password_hash: fixed_hash(tag),
    }
}

fn seed(file: &AccountsFile, accounts: &[Account]) {
    file.update(&mut |_| Ok(accounts.to_vec()), &mut |w| panic!("{w:?}"))
        .unwrap();
}

/// Name to hash text, as the file on disk holds it.
fn on_disk(path: &Path) -> BTreeMap<String, String> {
    accounts_file::load(path, HashFloor::Accept)
        .unwrap()
        .accounts
        .into_iter()
        .map(|a| (a.name.to_string(), a.password_hash.as_str().to_owned()))
        .collect()
}

/// The operator: hidden answers in order, one confirmation line, and a Ctrl+C
/// flag.
#[derive(Default)]
struct Typing {
    hidden: RefCell<VecDeque<Result<String, InputError>>>,
    line: RefCell<Option<Result<Option<String>, InputError>>>,
    prompts: Cell<usize>,
    canceled: Cell<bool>,
}

impl Typing {
    fn twice(first: &str, second: &str) -> Self {
        let typing = Self::default();
        typing
            .hidden
            .borrow_mut()
            .extend([Ok(first.to_owned()), Ok(second.to_owned())]);
        *typing.line.borrow_mut() = Some(Ok(Some("y\n".to_owned())));
        typing
    }
}

impl AccountInputGateway for Typing {
    fn hidden(&self, _prompt: &str) -> Result<String, InputError> {
        self.prompts.set(self.prompts.get() + 1);
        self.hidden.borrow_mut().pop_front().unwrap()
    }

    fn line(&self, _prompt: &str) -> Result<Option<String>, InputError> {
        self.prompts.set(self.prompts.get() + 1);
        self.line.borrow_mut().take().unwrap()
    }

    fn canceled(&self) -> bool {
        self.canceled.get()
    }
}

/// The real account file. `before_lock` runs as another command would, between
/// this command's first read and its lock.
struct Contended<'a> {
    file: AccountsFile,
    before_lock: RefCell<Option<Box<dyn FnOnce() + 'a>>>,
    updates: Cell<usize>,
}

impl<'a> Contended<'a> {
    fn new(file: AccountsFile) -> Self {
        Self {
            file,
            before_lock: RefCell::new(None),
            updates: Cell::new(0),
        }
    }
}

impl AccountStore for Contended<'_> {
    fn read(&self) -> Result<Option<LoadedAccounts>, Vec<Diagnostic>> {
        self.file.read()
    }

    fn update(
        &self,
        change: &mut dyn FnMut(Vec<Account>) -> Result<Vec<Account>, AdminError>,
        warn: &mut dyn FnMut(Warning),
    ) -> Result<(), AdminError> {
        self.updates.set(self.updates.get() + 1);
        if let Some(other) = self.before_lock.borrow_mut().take() {
            other();
        }
        self.file.update(change, warn)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Command {
    Add,
    Passwd,
    Remove,
    RemoveYes,
}

const COMMANDS: [Command; 4] = [
    Command::Add,
    Command::Passwd,
    Command::Remove,
    Command::RemoveYes,
];

fn run(service: &AdminService<'_>, command: Command, target: &str) -> Result<(), AdminError> {
    let target = name(target);
    let warn = &mut |_: Warning| {};
    match command {
        Command::Add => service.add(&target, warn),
        Command::Passwd => service.passwd(&target, warn),
        Command::Remove => service.remove(&target, false, warn),
        Command::RemoveYes => service.remove(&target, true, warn),
    }
}

/// Ctrl+C that arrives while the password hash is computed.
struct CancelDuringHash<'a>(&'a Cell<bool>);

impl PasswordHashGateway for CancelDuringHash<'_> {
    fn hash(
        &self,
        password: &vnc_relay_domain::account::Password,
        params: Argon2Params,
    ) -> Result<PasswordHash, vnc_relay_application::ports::HashError> {
        let hash = Argon2PasswordHashGateway.hash(password, params);
        self.0.set(true);
        hash
    }
}

#[test]
fn fv_accounts_canceled_input_changes_nothing() {
    let scratch = Scratch::new("cancel");
    let file = AccountsFile::new(scratch.file());
    seed(&file, &[account("alice", 0), account("bob", 1)]);
    let before = std::fs::read(scratch.file()).unwrap();
    for command in COMMANDS {
        let target = if command == Command::Add {
            "carol"
        } else {
            "alice"
        };
        let with_password = matches!(command, Command::Add | Command::Passwd);
        // Where the Ctrl+C is seen: 0 first prompt, 1 second prompt, 2 after
        // the last answer, right before the lock, 3 during hashing.
        for point in 0..4 {
            if !with_password && point == 1 {
                continue;
            }
            if point == 3 && !with_password {
                continue;
            }
            if command == Command::RemoveYes && point == 0 {
                continue;
            }
            let typing = Typing::twice(PASSWORD, PASSWORD);
            match (point, with_password) {
                (0, true) => {
                    typing.hidden.borrow_mut()[0] = Err(InputError::Canceled);
                }
                (1, true) => {
                    typing.hidden.borrow_mut()[1] = Err(InputError::Canceled);
                }
                (0, false) => *typing.line.borrow_mut() = Some(Err(InputError::Canceled)),
                (2, _) => typing.canceled.set(true),
                _ => {}
            }
            let during_hash = CancelDuringHash(&typing.canceled);
            let store = Contended::new(file.clone());
            let service = AdminService {
                store: &store,
                input: &typing,
                hasher: if point == 3 {
                    &during_hash
                } else {
                    &Argon2PasswordHashGateway
                },
                params: PARAMS,
            };
            assert_eq!(
                run(&service, command, target),
                Err(AdminError::InputCanceled),
                "{command:?} at {point}"
            );
            assert_eq!(store.updates.get(), 0, "{command:?} at {point}");
            assert_eq!(std::fs::read(scratch.file()).unwrap(), before);
            assert_eq!(scratch.entries(), ["accounts.toml"]);
            if point >= 2 {
                crate::fv::hit("211 211/B1");
            } else {
                crate::fv::hit("211");
            }
        }
    }
    // A confirmation other than y or yes is a cancel as well.
    for answer in [
        Some(""),
        Some("n\n"),
        Some("ye\n"),
        Some(" y\n"),
        Some("yess\n"),
        None,
    ] {
        let typing = Typing::default();
        *typing.line.borrow_mut() = Some(Ok(answer.map(str::to_owned)));
        let service = AdminService {
            store: &file,
            input: &typing,
            hasher: &Argon2PasswordHashGateway,
            params: PARAMS,
        };
        assert_eq!(
            run(&service, Command::Remove, "alice"),
            Err(AdminError::InputCanceled),
            "{answer:?}"
        );
        assert_eq!(std::fs::read(scratch.file()).unwrap(), before);
        crate::fv::hit("211");
    }
}

/// A password that keeps the rule of cli-v1 §1.2: 12 to 128 characters, at
/// most 512 bytes, no control character.
fn password(rng: &mut Rng) -> String {
    const CHARS: [char; 10] = ['a', 'Z', '0', ' ', '"', '\\', 'é', '한', '€', '𝄞'];
    let length = [12, 13, 40, 127, 128][rng.below(5)];
    let wide = rng.below(3) == 0;
    let mut text: String = (0..length)
        .map(|_| CHARS[rng.below(if wide { CHARS.len() } else { 6 })])
        .collect();
    while text.len() > 512 {
        text.pop();
    }
    text
}

#[test]
fn fv_accounts_save_only_a_salted_hash_of_a_confirmed_password() {
    let scratch = Scratch::new("hash");
    let file = AccountsFile::new(scratch.file());
    seed(&file, &[account("alice", 0)]);
    let mut rng = Rng(0x0212_0001);
    let rounds = if crate::fv::extended() { 600 } else { 90 };
    let mut salts = Vec::new();
    let repeated = "one password for many saves";
    for round in 0..rounds {
        let command = [Command::Add, Command::Passwd][rng.below(2)];
        let target = if command == Command::Add {
            "bob"
        } else {
            "alice"
        };
        let good = if round % 4 == 0 {
            repeated.to_owned()
        } else {
            password(&mut rng)
        };
        // 0 saves; 1 breaks the rule; 2 mismatches; 3 the hash fails.
        let fault = [0, 0, 1, 2, 3][rng.below(5)];
        let mut first = good.clone();
        let mut second = good.clone();
        let mut params = PARAMS;
        match fault {
            1 => {
                first = match rng.below(4) {
                    0 => good.chars().take(11).collect(),
                    1 => "a".repeat(129),
                    2 => "𝄞".repeat(128) + "a",
                    _ => format!("{}\u{7}", "a".repeat(20)),
                };
                second.clone_from(&first);
            }
            2 => match rng.below(3) {
                0 => second.push(' '),
                1 => {
                    second.pop();
                }
                _ => second = second.chars().rev().collect::<String>() + "!",
            },
            3 => match rng.below(3) {
                0 => params.memory_kib = 1,
                1 => params.iterations = 0,
                _ => params.parallelism = 0,
            },
            _ => {}
        }
        let before = std::fs::read(scratch.file()).unwrap();
        let typing = Typing::twice(&first, &second);
        let store = Contended::new(file.clone());
        let service = AdminService {
            store: &store,
            input: &typing,
            hasher: &Argon2PasswordHashGateway,
            params,
        };
        let result = run(&service, command, target);
        let rules = match fault {
            0 => {
                assert_eq!(result, Ok(()), "round {round}");
                let text = std::fs::read_to_string(scratch.file()).unwrap();
                assert!(!text.contains(&good), "round {round}");
                let saved = accounts_file::load(&scratch.file(), HashFloor::Accept)
                    .unwrap()
                    .accounts
                    .into_iter()
                    .find(|a| a.name == name(target))
                    .unwrap()
                    .password_hash;
                assert!(saved.as_str().starts_with("$argon2id$v=19$m=64,t=1,p=1$"));
                assert_eq!(saved.salt().len(), 16);
                assert!(!salts.contains(&saved.salt().to_vec()), "salt reused");
                salts.push(saved.salt().to_vec());
                let verify = |typed: &str| {
                    Argon2PasswordVerifyGateway
                        .verify(typed, &saved)
                        .map_err(|e| e.0)
                };
                assert_eq!(verify(&good), Ok(true));
                assert_eq!(verify(&format!("{good}.")), Ok(false));
                if command == Command::Add {
                    file.update(
                        &mut |mut all| {
                            all.retain(|a| a.name != name("bob"));
                            Ok(all)
                        },
                        &mut |_| {},
                    )
                    .unwrap();
                }
                "212"
            }
            _ => {
                match (fault, &result) {
                    (1, Err(AdminError::PasswordInvalid(_))) => assert_eq!(typing.prompts.get(), 1),
                    (2, Err(AdminError::PasswordMismatch))
                    | (3, Err(AdminError::RuntimeUnavailable(_))) => {}
                    _ => panic!("round {round} fault {fault}: {result:?}"),
                }
                assert_eq!(store.updates.get(), 0);
                assert_eq!(std::fs::read(scratch.file()).unwrap(), before);
                assert_eq!(scratch.entries(), ["accounts.toml"]);
                if fault == 1 { "212" } else { "212 212/B1" }
            }
        };
        crate::fv::hit(rules);
    }
    assert!(salts.len() > rounds / 5);
}

#[test]
fn fv_accounts_existence_is_judged_again_under_the_lock() {
    let scratch = Scratch::new("current");
    let file = AccountsFile::new(scratch.file());
    let mut rng = Rng(0x0213_0001);
    let rounds = if crate::fv::extended() { 1_500 } else { 200 };
    let mut tag = 0;
    let mut flips = 0;
    seed(&file, &[account("alice", 0)]);
    let mut model = on_disk(&scratch.file());
    for round in 0..rounds {
        let command = COMMANDS[rng.below(4)];
        let target = NAMES[rng.below(3)];
        // What another command does between the read and the lock.
        let other_name = if rng.below(3) == 0 {
            NAMES[rng.below(4)]
        } else {
            target
        };
        let other_removes = model.contains_key(other_name);
        let other = rng.below(3) != 0;
        let wants_present = command != Command::Add;

        let present = model.contains_key(target);
        let mut expected_model = model.clone();
        let reaches_lock = present == wants_present;
        tag += 1;
        let other_hash = fixed_hash(tag);
        if reaches_lock && other {
            if other_removes {
                expected_model.remove(other_name);
            } else {
                expected_model.insert(other_name.to_owned(), other_hash.as_str().to_owned());
            }
        }
        let present_at_lock = expected_model.contains_key(target);
        let succeeds = reaches_lock && present_at_lock == wants_present;

        let typing = Typing::twice(PASSWORD, PASSWORD);
        let store = Contended::new(file.clone());
        if other {
            let file = file.clone();
            *store.before_lock.borrow_mut() = Some(Box::new(move || {
                file.update(
                    &mut |mut all| {
                        all.retain(|a| a.name != name(other_name));
                        if !other_removes {
                            all.push(Account {
                                name: name(other_name),
                                password_hash: other_hash.clone(),
                            });
                        }
                        Ok(all)
                    },
                    &mut |_| {},
                )
                .unwrap();
            }));
        }
        let service = AdminService {
            store: &store,
            input: &typing,
            hasher: &Argon2PasswordHashGateway,
            params: PARAMS,
        };
        let result = run(&service, command, target);
        let actual = on_disk(&scratch.file());
        if succeeds {
            assert_eq!(result, Ok(()), "round {round}: {command:?} {target}");
            match command {
                Command::Add | Command::Passwd => {
                    let saved = actual.get(target).unwrap().clone();
                    assert_ne!(Some(&saved), expected_model.get(target));
                    expected_model.insert(target.to_owned(), saved);
                }
                Command::Remove | Command::RemoveYes => {
                    expected_model.remove(target);
                }
            }
        } else {
            let error = if wants_present {
                AdminError::AccountNotFound(name(target))
            } else {
                AdminError::AccountExists(name(target))
            };
            assert_eq!(result, Err(error), "round {round}: {command:?} {target}");
        }
        assert_eq!(
            actual, expected_model,
            "round {round}: {command:?} {target}"
        );
        assert_eq!(scratch.entries(), ["accounts.toml"]);
        model = expected_model;
        if reaches_lock && present_at_lock != present {
            flips += 1;
            crate::fv::hit("213 213/B1");
        } else {
            crate::fv::hit("213");
        }
    }
    assert!(flips > rounds / 10);
}

/// Keeps `path` from being replaced or removed while the guard lives.
#[cfg(windows)]
fn pin(path: &Path) -> std::fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    // FILE_SHARE_READ | FILE_SHARE_WRITE, without FILE_SHARE_DELETE.
    std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0x1 | 0x2)
        .open(path)
        .unwrap()
}

/// On Unix a non-empty directory at `path` refuses both the rename onto it and
/// `remove_file`. The former file is kept beside it.
#[cfg(not(windows))]
fn pin(path: &Path) {
    let mut kept = path.as_os_str().to_owned();
    kept.push(".kept");
    std::fs::rename(path, &kept).unwrap();
    std::fs::create_dir(path).unwrap();
    std::fs::write(path.join("occupied"), b"x").unwrap();
}

#[cfg(windows)]
fn read_kept(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap()
}

#[cfg(not(windows))]
fn read_kept(path: &Path) -> Vec<u8> {
    let mut kept = path.as_os_str().to_owned();
    kept.push(".kept");
    std::fs::read(if path.is_dir() {
        PathBuf::from(kept)
    } else {
        path.to_path_buf()
    })
    .unwrap()
}

#[derive(Clone, Copy, Debug)]
enum Fault {
    ForeignLock,
    ForeignTemp,
    ChangeRefused,
    Unverifiable,
    Replace,
    ReplaceAndUnlock,
    UnlockOnly,
}

#[test]
fn fv_accounts_failed_save_keeps_the_file_and_foreign_files() {
    let faults = [
        Fault::ForeignLock,
        Fault::ForeignTemp,
        Fault::ChangeRefused,
        Fault::Unverifiable,
        Fault::Replace,
        Fault::ReplaceAndUnlock,
        Fault::UnlockOnly,
    ];
    let mut rng = Rng(0x0215_0001);
    let rounds = if crate::fv::extended() { 140 } else { 35 };
    for round in 0..rounds {
        let fault = faults[round % faults.len()];
        let scratch = Scratch::new(&format!("fail-{round}"));
        let file = AccountsFile::new(scratch.file());
        let accounts: Vec<Account> = NAMES[..1 + rng.below(3)]
            .iter()
            .map(|n| account(n, rng.below(26)))
            .collect();
        seed(&file, &accounts);
        let before = std::fs::read(scratch.file()).unwrap();
        let foreign = format!("foreign-{round}").into_bytes();
        match fault {
            Fault::ForeignLock => std::fs::write(scratch.lock(), &foreign).unwrap(),
            Fault::ForeignTemp => std::fs::write(scratch.temp(), &foreign).unwrap(),
            _ => {}
        }
        let mut pins = Vec::new();
        let mut warnings = Vec::new();
        let result = file.update(
            &mut |mut all| {
                if matches!(fault, Fault::ChangeRefused) {
                    return Err(AdminError::AccountExists(name("alice")));
                }
                all.push(account("dave", 7));
                if matches!(fault, Fault::Unverifiable) {
                    all.push(account("dave", 8));
                }
                if matches!(fault, Fault::Replace | Fault::ReplaceAndUnlock) {
                    pins.push(pin(&scratch.file()));
                }
                if matches!(fault, Fault::ReplaceAndUnlock | Fault::UnlockOnly) {
                    pins.push(pin(&scratch.lock()));
                }
                Ok(all)
            },
            &mut |w| warnings.push(w.code()),
        );
        let code = match &result {
            Ok(()) => None,
            Err(AdminError::Accounts(diagnostics)) => Some(diagnostics[0].error),
            Err(AdminError::AccountExists(_)) => None,
            Err(other) => panic!("{other:?}"),
        };
        let lock_left = matches!(
            fault,
            Fault::ForeignLock | Fault::ReplaceAndUnlock | Fault::UnlockOnly
        );
        match fault {
            Fault::ForeignLock => {
                assert_eq!(code, Some(AccountsError::FileLocked));
                assert_eq!(std::fs::read(scratch.lock()).unwrap(), foreign);
            }
            Fault::ForeignTemp => {
                assert_eq!(code, Some(AccountsError::WriteFailed));
                assert_eq!(std::fs::read(scratch.temp()).unwrap(), foreign);
            }
            Fault::ChangeRefused => {
                assert_eq!(result, Err(AdminError::AccountExists(name("alice"))));
            }
            Fault::Unverifiable | Fault::Replace | Fault::ReplaceAndUnlock => {
                assert_eq!(code, Some(AccountsError::WriteFailed), "{fault:?}");
            }
            Fault::UnlockOnly => assert_eq!(result, Ok(())),
        }
        if !matches!(fault, Fault::UnlockOnly) {
            assert_eq!(read_kept(&scratch.file()), before, "{fault:?}");
        } else {
            assert!(on_disk(&scratch.file()).contains_key("dave"));
        }
        assert_eq!(scratch.lock().exists(), lock_left, "{fault:?}");
        assert_eq!(
            scratch.temp().exists(),
            matches!(fault, Fault::ForeignTemp),
            "{fault:?}"
        );
        let cleanup = matches!(fault, Fault::ReplaceAndUnlock | Fault::UnlockOnly);
        assert_eq!(
            warnings,
            if cleanup {
                vec!["accounts_file_cleanup_failed"]
            } else {
                Vec::new()
            },
            "{fault:?}"
        );
        drop(pins);
        if matches!(fault, Fault::ReplaceAndUnlock) {
            crate::fv::hit("215 215/B1");
        } else {
            crate::fv::hit("215");
        }
    }
}

#[cfg(windows)]
mod protection {
    use std::path::Path;
    use std::process::Command;

    fn icacls(arguments: &[&std::ffi::OsStr]) {
        let output = Command::new("icacls").args(arguments).output().unwrap();
        assert!(
            output.status.success(),
            "icacls: {}",
            String::from_utf8_lossy(&output.stdout)
        );
    }

    pub fn own_sid() -> String {
        let output = Command::new("whoami")
            .args(["/user", "/fo", "csv", "/nh"])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&output.stdout);
        let start = text.find("S-1-").unwrap();
        text[start..]
            .chars()
            .take_while(|c| *c == 'S' || *c == '-' || c.is_ascii_digit())
            .collect()
    }

    /// Only the current user, inherited by everything in the directory.
    pub fn restrict(dir: &Path, sid: &str) {
        let grant = format!("*{sid}:(OI)(CI)F");
        icacls(&[
            dir.as_os_str(),
            "/inheritance:r".as_ref(),
            "/grant:r".as_ref(),
            grant.as_ref(),
        ]);
    }

    pub fn open_to_everyone(file: &Path, right: &str) {
        let grant = format!("*S-1-1-0:{right}");
        icacls(&[file.as_os_str(), "/grant".as_ref(), grant.as_ref()]);
    }

    /// The entries of the DACL in SDDL form, without the parentheses.
    pub fn entries(file: &Path, out: &Path) -> Vec<String> {
        icacls(&[file.as_os_str(), "/save".as_ref(), out.as_os_str()]);
        let bytes = std::fs::read(out).unwrap();
        std::fs::remove_file(out).unwrap();
        let text = String::from_utf16_lossy(
            &bytes
                .chunks_exact(2)
                .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                .collect::<Vec<_>>(),
        );
        let descriptor = text.lines().nth(1).unwrap();
        let dacl = &descriptor[descriptor.find("D:").unwrap()..];
        dacl.split('(')
            .skip(1)
            .map(|entry| entry.split(')').next().unwrap().to_owned())
            .collect()
    }
}

/// Windows: the CLI leaves access control to the directory (cli-v1 §1.6), so
/// the replacement must carry the directory's list and nothing the old file
/// was given.
#[cfg(windows)]
fn check_replacement_protection() {
    let sid = protection::own_sid();
    for (round, right) in ["R", "M", "F"].into_iter().enumerate() {
        let scratch = Scratch::new(&format!("acl-{round}"));
        protection::restrict(&scratch.0, &sid);
        // Read back the sole grant in SDDL: Windows may spell the user's
        // numeric SID as an alias (e.g. LA for the local administrator).
        let listing = scratch.0.join("acl.txt");
        let directory = protection::entries(&scratch.0, &listing);
        let [grant] = directory.as_slice() else {
            panic!("expected one directory grant: {directory:?}");
        };
        let (_, trustee) = grant.rsplit_once(';').unwrap();
        let expected = [format!("A;ID;FA;;;{trustee}")];

        let file = AccountsFile::new(scratch.file());
        seed(&file, &[account("alice", 0)]);
        let fresh = protection::entries(&scratch.file(), &listing);
        assert_eq!(fresh, expected, "new file");
        crate::fv::hit("216");
        protection::open_to_everyone(&scratch.file(), right);
        let widened = protection::entries(&scratch.file(), &listing);
        assert!(widened.iter().any(|e| e.ends_with(";WD")), "{widened:?}");
        file.update(
            &mut |mut all| {
                all.push(account("bob", round));
                Ok(all)
            },
            &mut |w| panic!("{w:?}"),
        )
        .unwrap();
        let replaced = protection::entries(&scratch.file(), &listing);
        assert_eq!(replaced, expected, "replaced");
        crate::fv::hit("216 216/B1");

        // Deny rename after the protected replacement was prepared. Neither
        // the old file's grant nor a readable temporary copy may survive it.
        let before = std::fs::read(scratch.file()).unwrap();
        let held = pin(&scratch.file());
        let result = file.update(
            &mut |mut all| {
                all.push(account("carol", round));
                Ok(all)
            },
            &mut |w| panic!("{w:?}"),
        );
        drop(held);
        assert!(matches!(
            result,
            Err(AdminError::Accounts(ref errors)) if errors[0].error == AccountsError::WriteFailed
        ));
        assert_eq!(std::fs::read(scratch.file()).unwrap(), before);
        assert_eq!(protection::entries(&scratch.file(), &listing), expected);
        assert_eq!(scratch.entries(), ["accounts.toml"]);
        crate::fv::hit("216 216/B1");
    }
}

#[test]
fn fv_accounts_replacement_uses_platform_access_control() {
    check_replacement_protection();
}

/// Unix: a new or replaced account file is readable and writable by the owner
/// only, whatever the old file allowed.
#[cfg(unix)]
fn check_replacement_protection() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    let scratch = Scratch::new("mode");
    let file = AccountsFile::new(scratch.file());
    seed(&file, &[account("alice", 0)]);
    assert_eq!(mode(&scratch.file()), 0o600);
    crate::fv::hit("216");
    for (round, old) in [0o600, 0o640, 0o644, 0o664, 0o666, 0o777]
        .into_iter()
        .enumerate()
    {
        std::fs::set_permissions(scratch.file(), std::fs::Permissions::from_mode(old)).unwrap();
        file.update(&mut |all| Ok(all), &mut |w| panic!("{w:?}"))
            .unwrap();
        assert_eq!(mode(&scratch.file()), 0o600, "round {round}: {old:o}");
        crate::fv::hit("216 216/B1");
    }
}
