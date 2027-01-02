// attach: xtask/src/ticket.rs
//! FV-400 and FV-401: `write_keys` on generated states of the two key paths.
//! A dangling link (junction on Windows) passes the existence check and then
//! fails to be created, which drives the failure after the private key.

use std::collections::BTreeMap;
use std::sync::Barrier;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "fv-xtask-keys-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(unix)]
fn dangling(link: &Path, target: &Path) {
    std::os::unix::fs::symlink(target, link).unwrap();
}

#[cfg(windows)]
fn dangling(link: &Path, target: &Path) {
    let output = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Before {
    Absent,
    Empty,
    File,
    Directory,
    Dangling,
}

const STATES: [Before; 5] = [
    Before::Absent,
    Before::Empty,
    Before::File,
    Before::Directory,
    Before::Dangling,
];

#[derive(Debug, PartialEq, Eq)]
enum Entry {
    File(Vec<u8>),
    Directory,
    Link,
}

/// What is at every name in `dir`, without following links.
fn listing(dir: &Path) -> BTreeMap<String, Entry> {
    let Ok(entries) = fs::read_dir(dir) else {
        return BTreeMap::new();
    };
    entries
        .map(|entry| {
            let entry = entry.unwrap();
            let kind = entry.file_type().unwrap();
            let what = if kind.is_symlink() {
                Entry::Link
            } else if kind.is_dir() {
                Entry::Directory
            } else {
                Entry::File(fs::read(entry.path()).unwrap())
            };
            (entry.file_name().to_string_lossy().into_owned(), what)
        })
        .collect()
}

fn kid_of(path: &Path, public: bool) -> String {
    let value: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let key = if public {
        assert!(value["keys"][0].get("d").is_none(), "public file has `d`");
        &value["keys"][0]
    } else {
        assert!(value["d"].is_string(), "private file has no `d`");
        &value
    };
    key["kid"].as_str().unwrap().to_owned()
}

#[test]
fn fv_xtask_keys_never_overwrite_and_failures_leave_no_half_pair() {
    let rounds = if crate::fv::extended() { 8 } else { 2 };
    for round in 0..rounds {
        for role in [Role::Viewer, Role::Server] {
            for private_before in STATES {
                for public_before in STATES {
                    let temp = Temp::new();
                    let nested = round % 2 == 1
                        && private_before == Before::Absent
                        && public_before == Before::Absent;
                    let dir = if nested {
                        temp.0.join("new").join("deeper")
                    } else {
                        temp.0.clone()
                    };
                    if !nested {
                        // The other role's keys and unrelated files must stay.
                        let other = match role {
                            Role::Viewer => Role::Server,
                            Role::Server => Role::Viewer,
                        };
                        fs::write(dir.join(other.private_file()), b"other private").unwrap();
                        fs::write(dir.join(other.public_file()), b"other public").unwrap();
                        fs::write(dir.join("relay.toml"), format!("round {round}")).unwrap();
                    }
                    let private = dir.join(role.private_file());
                    let public = dir.join(role.public_file());
                    for (path, before) in [(&private, private_before), (&public, public_before)] {
                        match before {
                            Before::Absent => {}
                            Before::Empty => fs::write(path, b"").unwrap(),
                            Before::File => {
                                fs::write(path, format!("mine {round} {}", path.display()))
                                    .unwrap();
                            }
                            Before::Directory => fs::create_dir(path).unwrap(),
                            Before::Dangling => dangling(path, &temp.0.join("nowhere").join("x")),
                        }
                    }
                    let start = listing(&dir);
                    let result = write_keys(&dir, role);
                    let context = format!("{role:?} {private_before:?} {public_before:?}");
                    let free = |before| before == Before::Absent;
                    let should_succeed = free(private_before) && free(public_before);
                    assert_eq!(result.is_ok(), should_succeed, "{context}");
                    let mut after = listing(&dir);
                    if let Ok(files) = &result {
                        assert_eq!(files.private, private, "{context}");
                        assert_eq!(files.public, public, "{context}");
                        assert_eq!(kid_of(&private, false), files.kid, "{context}");
                        assert_eq!(kid_of(&public, true), files.kid, "{context}");
                        after.remove(&role.private_file());
                        after.remove(&role.public_file());
                    }
                    // Nothing that existed changed, and a failed run added nothing.
                    assert_eq!(after, start, "{context}");
                    assert!(!temp.0.join("nowhere").exists(), "{context}");
                    crate::fv::hit("400");
                    // A link is invisible to the existence check, so creation
                    // itself fails: of the private key, or of the public key
                    // after the private key was written.
                    let visible =
                        |before| matches!(before, Before::Empty | Before::File | Before::Directory);
                    if !should_succeed && !visible(private_before) && !visible(public_before) {
                        crate::fv::hit("401");
                    }
                }
            }
        }
    }
}

/// The key directory cannot be made: a file is in the way.
#[test]
fn fv_xtask_keys_unusable_directory_creates_nothing() {
    for (role, below) in [
        (Role::Viewer, ""),
        (Role::Server, ""),
        (Role::Viewer, "a"),
        (Role::Server, "a/b"),
    ] {
        let temp = Temp::new();
        fs::write(temp.0.join("file"), b"keep").unwrap();
        let start = listing(&temp.0);
        let result = write_keys(&temp.0.join("file").join(below), role);
        assert!(result.is_err(), "{role:?} {below}");
        assert_eq!(listing(&temp.0), start, "{role:?} {below}");
        crate::fv::hit("400 401");
    }
}

/// Runs of the same command at the same time: the existence check passes for
/// several of them, and only the exclusive creation keeps them apart.
#[test]
fn fv_xtask_keys_concurrent_runs_keep_one_whole_pair() {
    const RUNS: usize = 8;
    let rounds = if crate::fv::extended() { 300 } else { 40 };
    for round in 0..rounds {
        let temp = Temp::new();
        let role = if round % 2 == 0 {
            Role::Viewer
        } else {
            Role::Server
        };
        let barrier = Barrier::new(RUNS);
        let results: Vec<Result<KeyFiles, Error>> = std::thread::scope(|scope| {
            let runs: Vec<_> = (0..RUNS)
                .map(|_| {
                    scope.spawn(|| {
                        barrier.wait();
                        write_keys(&temp.0, role)
                    })
                })
                .collect();
            runs.into_iter().map(|run| run.join().unwrap()).collect()
        });
        let winners: Vec<&KeyFiles> = results.iter().filter_map(|r| r.as_ref().ok()).collect();
        assert_eq!(winners.len(), 1, "round {round}");
        assert_eq!(
            kid_of(&temp.0.join(role.private_file()), false),
            winners[0].kid,
            "round {round}"
        );
        assert_eq!(
            kid_of(&temp.0.join(role.public_file()), true),
            winners[0].kid,
            "round {round}"
        );
        assert_eq!(listing(&temp.0).len(), 2, "round {round}");
        crate::fv::hit("400 401");
    }
}

/// Windows can create a new file with a read-only handle. This forces the
/// real write_all (not open) to fail, without filling the developer's disk.
#[cfg(windows)]
#[test]
fn fv_xtask_keys_failed_writes_and_refused_cleanup_name_the_right_files() {
    use std::os::windows::fs::OpenOptionsExt;

    for role in [Role::Viewer, Role::Server] {
        let temp = Temp::new();
        let private = temp.0.join(role.private_file());
        let public = temp.0.join(role.public_file());
        for path in [&private, &public] {
            let mut options = OpenOptions::new();
            options
                .write(true)
                .create_new(true)
                .access_mode(0x8000_0000);
            // Control: creating this file succeeds; only the write is refused.
            let mut control = options.open(path).unwrap();
            assert!(control.write_all(b"x").is_err());
            drop(control);
            fs::remove_file(path).unwrap();

            let value = Value::String("test-only-value".into());
            let failure = write_new(&options, path, &value).unwrap_err().to_string();
            assert!(failure.contains(&path.display().to_string()), "{failure}");
            assert!(!failure.contains("test-only-value"));
            assert!(!path.exists(), "left an incomplete file");
            crate::fv::hit("401");
        }

        // Both cleanup attempts can fail. The last error must not hide the
        // first path, and the operator needs both names to remove the files.
        let hold = |path: &Path| {
            OpenOptions::new()
                .create_new(true)
                .write(true)
                .share_mode(1 | 2)
                .open(path)
                .unwrap()
        };
        let guards = [hold(&public), hold(&private)];
        let cause = discard(&public, Error::new("write failed"));
        let text = discard(&private, cause).to_string();
        assert!(text.starts_with("write failed"), "{text}");
        for path in [&public, &private] {
            assert!(path.is_file());
            assert!(text.contains(&path.display().to_string()), "{text}");
        }
        drop(guards);
        crate::fv::hit("401");
    }
}

/// The cleanup after a failure: it removes the named file, and names a file it
/// cannot remove.
#[test]
fn fv_xtask_keys_discard_removes_or_names_the_file() {
    let runs = if crate::fv::extended() { 300 } else { 60 };
    for n in 0..runs {
        let temp = Temp::new();
        let role = if n % 2 == 0 {
            Role::Viewer
        } else {
            Role::Server
        };
        let path = temp.0.join(role.private_file());
        let message = format!("cause {n} {}", "x".repeat(n % 17));
        match n % 3 {
            0 => fs::write(&path, vec![b'k'; n]).unwrap(),
            1 => {}
            // A directory cannot be removed as a file.
            _ => fs::create_dir(&path).unwrap(),
        }
        let text = discard(&path, Error::new(message.clone())).to_string();
        if n % 3 == 2 {
            assert!(text.starts_with(&message), "{text}");
            assert!(text.contains(&path.display().to_string()), "{text}");
            assert!(path.is_dir());
        } else {
            assert_eq!(text, message);
            assert!(!path.exists());
        }
        crate::fv::hit("401");
    }
}
