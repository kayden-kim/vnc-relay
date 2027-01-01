// attach: crates/app/src/ip_info.rs
//! FV-153..155, FV-157: the real `IpInfoService` and `IpLookup` over
//! generated sequences of database file contents.
#![cfg(test)]

use super::*;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, UNIX_EPOCH};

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

/// What a database file holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Content {
    Missing,
    TooLarge(u64),
    Broken(u64),
    Good {
        version: u8,
        country: bool,
        asn: bool,
    },
}

impl Content {
    fn fingerprint(self) -> Fingerprint {
        match self {
            Self::Missing => Fingerprint::Unreadable,
            Self::TooLarge(size) => Fingerprint::TooLarge(size),
            Self::Broken(kind) => Fingerprint::Content(1_000 + kind),
            Self::Good {
                version,
                country,
                asn,
            } => Fingerprint::Content(
                u64::from(version) * 4 + u64::from(country) * 2 + u64::from(asn),
            ),
        }
    }
}

fn country_of(version: u8) -> CountryCode {
    let text = [b'A' + version, b'A' + version];
    CountryCode::parse(std::str::from_utf8(&text).expect("ascii")).expect("code")
}

fn asn_of(version: u8) -> Asn {
    Asn::new(64_496 + u32::from(version)).expect("non-zero")
}

struct Db {
    version: u8,
    country: bool,
    asn: bool,
    metadata: IpDbMetadata,
}

impl IpDbLookupGateway for Db {
    fn metadata(&self) -> &IpDbMetadata {
        &self.metadata
    }

    fn supports(&self, key: IpDbKey) -> bool {
        match key {
            IpDbKey::Country => self.country,
            IpDbKey::Asn => self.asn,
        }
    }

    fn country(&self, _ip: IpAddr) -> Option<CountryCode> {
        self.country.then(|| country_of(self.version))
    }

    fn asn(&self, _ip: IpAddr) -> Option<Asn> {
        self.asn.then(|| asn_of(self.version))
    }

    fn as_name(&self, ip: IpAddr) -> Option<(Asn, String)> {
        self.asn(ip).map(|asn| (asn, "net".to_owned()))
    }
}

/// The files of the two configured paths. `after_read` replaces a file while
/// the service still works on what it has just read.
#[derive(Default)]
struct Files {
    contents: Mutex<Vec<(PathBuf, Content)>>,
    after_read: Mutex<Option<(PathBuf, Content)>>,
    reads: AtomicUsize,
}

impl Files {
    fn set(&self, path: &Path, content: Content) {
        let mut contents = lock(&self.contents);
        match contents.iter_mut().find(|(file, _)| file == path) {
            Some(entry) => entry.1 = content,
            None => contents.push((path.to_path_buf(), content)),
        }
    }

    fn get(&self, path: &Path) -> Content {
        lock(&self.contents)
            .iter()
            .find(|(file, _)| file == path)
            .map_or(Content::Missing, |entry| entry.1)
    }
}

impl IpDbFileGateway for Files {
    fn read(&self, path: &Path) -> IpDbRead {
        self.reads.fetch_add(1, Ordering::SeqCst);
        let content = self.get(path);
        let next = lock(&self.after_read).take();
        if let Some((path, next)) = next {
            self.set(&path, next);
        }
        let error = |failure| {
            Err(IpDbReadError {
                failure,
                detail: None,
            })
        };
        let result = match content {
            Content::Missing => error(IpDbError::FileUnreadable),
            Content::TooLarge(_) => error(IpDbError::FileTooLarge),
            Content::Broken(_) => error(IpDbError::InvalidFormat),
            Content::Good {
                version,
                country,
                asn,
            } => Ok(Arc::new(Db {
                version,
                country,
                asn,
                metadata: IpDbMetadata::new(&format!("v{version}"), UNIX_EPOCH),
            }) as Arc<dyn IpDbLookupGateway>),
        };
        IpDbRead {
            fingerprint: content.fingerprint(),
            result,
        }
    }
}

/// Every read of the service clock is one second later than the last.
#[derive(Default)]
struct Ticks(AtomicU64);

impl Clock for Ticks {
    fn monotonic(&self) -> Duration {
        Duration::ZERO
    }

    fn wall(&self) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(self.0.fetch_add(1, Ordering::SeqCst))
    }
}

#[derive(Default)]
struct Log(Mutex<Vec<Event>>);

/// `(key, database type or reason, phase)`.
type Logged = (IpDbKey, String, &'static str);

impl EventSink for Log {
    fn record(&self, event: &Event) {
        lock(&self.0).push(event.clone());
    }
}

impl Log {
    fn take(&self) -> Vec<Logged> {
        std::mem::take(&mut *lock(&self.0))
            .into_iter()
            .map(|event| match event {
                Event::IpDbLoaded {
                    key,
                    database_type,
                    phase,
                    ..
                } => (key, database_type, phase.as_str()),
                Event::IpDbUnavailable {
                    key, reason, phase, ..
                } => (key, reason.as_str().to_owned(), phase.as_str()),
                other => panic!("unexpected event {}", other.name()),
            })
            .collect()
    }
}

/// The contract for one key (config-v4 §1.12 rules 1-3).
#[derive(Clone, Default)]
struct KeyModel {
    /// Version in use and the fingerprint it was read with.
    current: Option<(u8, Fingerprint)>,
    loaded: Option<InUse>,
    failure: Option<(IpDbError, Fingerprint)>,
}

impl KeyModel {
    /// The log line this read must produce, if any.
    fn read(&mut self, key: IpDbKey, content: Content) -> Option<String> {
        let fingerprint = content.fingerprint();
        let reason = match content {
            Content::Missing => IpDbError::FileUnreadable,
            Content::TooLarge(_) => IpDbError::FileTooLarge,
            Content::Broken(_) => IpDbError::InvalidFormat,
            Content::Good {
                version,
                country,
                asn,
            } => {
                let usable = match key {
                    IpDbKey::Country => country,
                    IpDbKey::Asn => asn,
                };
                if usable {
                    let same = self.current == Some((version, fingerprint));
                    if same && self.failure.is_none() {
                        return None;
                    }
                    self.current = Some((version, fingerprint));
                    self.failure = None;
                    return Some(format!("v{version}"));
                }
                IpDbError::UnsupportedData
            }
        };
        let repeated = self.failure == Some((reason, fingerprint));
        self.failure = Some((reason, fingerprint));
        (!repeated).then(|| reason.as_str().to_owned())
    }
}

fn random_content(rng: &mut Rng) -> Content {
    match rng.below(10) {
        0 => Content::Missing,
        1 => Content::TooLarge(300_000_000 + rng.below(2)),
        2 | 3 => Content::Broken(rng.below(2)),
        4 => Content::Good {
            version: rng.below(3) as u8,
            country: rng.below(2) == 0,
            asn: rng.below(2) == 0,
        },
        _ => Content::Good {
            version: rng.below(3) as u8,
            country: true,
            asn: true,
        },
    }
}

struct Fx {
    paths: [Option<PathBuf>; 2],
    files: Arc<Files>,
    lookup: Arc<IpLookup>,
    log: Arc<Log>,
    service: IpInfoService,
    model: [KeyModel; 2],
}

impl Fx {
    fn new(country: Option<&str>, asn: Option<&str>) -> Self {
        let files = Arc::new(Files::default());
        let lookup = Arc::new(IpLookup::new());
        let log = Arc::new(Log::default());
        let paths = [country.map(PathBuf::from), asn.map(PathBuf::from)];
        let service = IpInfoService::new(
            paths[0].clone(),
            paths[1].clone(),
            Arc::clone(&files) as Arc<dyn IpDbFileGateway>,
            Arc::clone(&lookup),
            Arc::new(Ticks::default()),
            Arc::clone(&log) as Arc<dyn EventSink>,
        );
        Self {
            paths,
            files,
            lookup,
            log,
            service,
            model: Default::default(),
        }
    }

    /// Applies the contract for the keys of `changed` paths, given what each
    /// path held when it was read, then compares log, status and lookups.
    fn check(&mut self, read: &[(PathBuf, Content)], phase: &str, label: &str) {
        let mut expected_log = Vec::new();
        for key in IpDbKey::ALL {
            let index = key.index();
            let Some((_, content)) = self.paths[index]
                .as_ref()
                .and_then(|path| read.iter().find(|(file, _)| file == path))
            else {
                continue;
            };
            let previous = self.model[index].current;
            let line = self.model[index].read(key, *content);
            if let Some(line) = &line {
                expected_log.push((key, line.clone(), phase.to_owned()));
            }
            // A new load gets a new load time; anything else keeps it.
            let loaded_now = line.as_ref().is_some_and(|line| line.starts_with('v'));
            let status = &self.service.status()[index];
            if loaded_now {
                let in_use = status.in_use.clone().expect("loaded database in use");
                if let Some(before) = &self.model[index].loaded {
                    assert!(in_use.loaded_at > before.loaded_at, "{label}: load time");
                }
                self.model[index].loaded = Some(in_use);
            } else {
                assert_eq!(self.model[index].current, previous, "{label}");
            }
        }
        let logged: Vec<_> = self
            .log
            .take()
            .into_iter()
            .map(|(key, line, phase)| (key, line, phase.to_owned()))
            .collect();
        assert_eq!(logged, expected_log, "{label}: events");

        let status = self.service.status();
        for key in IpDbKey::ALL {
            let index = key.index();
            let model = &self.model[index];
            let error = model.failure.map(|failure| failure.0);
            let state = match (&self.paths[index], model.current, error) {
                (None, _, _) => IpDbState::NotConfigured,
                (_, Some(_), None) => IpDbState::Loaded,
                (_, Some(_), Some(_)) => IpDbState::Stale,
                (_, None, _) => IpDbState::Unavailable,
            };
            assert_eq!(status[index].state, state, "{label}: {key:?} state");
            assert_eq!(status[index].error, error, "{label}: {key:?} error");
            assert_eq!(
                status[index].in_use, model.loaded,
                "{label}: {key:?} in use"
            );
            assert_eq!(
                status[index]
                    .in_use
                    .as_ref()
                    .map(|in_use| in_use.metadata.database_type.clone()),
                model.current.map(|current| format!("v{}", current.0)),
                "{label}: {key:?} database"
            );
        }
        let (country, asn) = self.lookup.find("198.51.100.7".parse().expect("address"));
        assert_eq!(
            country,
            self.model[0].current.map(|current| country_of(current.0)),
            "{label}: country lookup"
        );
        assert_eq!(
            asn,
            self.model[1].current.map(|current| asn_of(current.0)),
            "{label}: ASN lookup"
        );
    }
}

/// FV-153: whatever each key's first file is, the first read returns and
/// reports each unusable key on its own.
#[test]
fn fv_ipdb_startup_reports_each_unusable_key() {
    let contents = [
        Content::Missing,
        Content::TooLarge(268_435_457),
        Content::Broken(0),
        Content::Good {
            version: 1,
            country: true,
            asn: true,
        },
        Content::Good {
            version: 1,
            country: false,
            asn: true,
        },
        Content::Good {
            version: 1,
            country: true,
            asn: false,
        },
        Content::Good {
            version: 1,
            country: false,
            asn: false,
        },
    ];
    let layouts: [(Option<&str>, Option<&str>); 5] = [
        (Some("c"), Some("a")),
        (Some("s"), Some("s")),
        (Some("c"), None),
        (None, Some("a")),
        (None, None),
    ];
    for (layout, &(country, asn)) in layouts.iter().enumerate() {
        for first in contents {
            for second in contents {
                let mut fx = Fx::new(country, asn);
                let mut read = Vec::new();
                for (path, content) in [(country, first), (asn, second)] {
                    let Some(path) = path.map(PathBuf::from) else {
                        continue;
                    };
                    if read.iter().any(|(file, _)| *file == path) {
                        continue;
                    }
                    fx.files.set(&path, content);
                    read.push((path, content));
                }
                let label = format!("layout {layout}: {first:?} {second:?}");
                let returned = fx.service.load_startup();
                assert_eq!(
                    returned,
                    read.iter()
                        .map(|(path, content)| (path.clone(), content.fingerprint()))
                        .collect::<Vec<_>>(),
                    "{label}: what each path held"
                );
                assert_eq!(fx.files.reads.load(Ordering::SeqCst), read.len(), "{label}");
                fx.check(&read, "startup", &label);
                let status = fx.service.status();
                let unusable = status
                    .iter()
                    .any(|status| status.state == IpDbState::Unavailable);
                if !read.is_empty() {
                    crate::fv::hit(if unusable { "153 153/B1" } else { "153" });
                }
            }
        }
    }
}

/// FV-155, FV-157: arbitrary replacements. A failed read keeps the database
/// in use; the same failing content warns once until a success or another
/// failure.
#[test]
fn fv_ipdb_reread_sequences_keep_good_database_and_warn_once() {
    let cases = if crate::fv::extended() { 4000 } else { 600 };
    for seed in 0..cases {
        let mut rng = Rng::new(seed + 10);
        let mut fx = Fx::new(Some("c"), Some("a"));
        let paths = [PathBuf::from("c"), PathBuf::from("a")];
        let mut read = Vec::new();
        for path in &paths {
            let content = random_content(&mut rng);
            fx.files.set(path, content);
            read.push((path.clone(), content));
        }
        fx.service.load_startup();
        fx.check(&read, "startup", &format!("seed {seed} start"));
        // Keys that had a good database, then a broken one.
        let mut broke = [false; 2];
        for step in 0..30 {
            let mut changed = Vec::new();
            let mut read = Vec::new();
            for path in &paths {
                if rng.below(3) == 0 {
                    continue;
                }
                // Keeping the content is a re-detection of the same bytes.
                if rng.below(4) != 0 {
                    fx.files.set(path, random_content(&mut rng));
                }
                changed.push(path.clone());
                read.push((path.clone(), fx.files.get(path)));
            }
            let before = fx.model.clone();
            let returned = fx.service.refresh(&changed);
            assert_eq!(
                returned,
                read.iter()
                    .map(|(path, content)| (path.clone(), content.fingerprint()))
                    .collect::<Vec<_>>()
            );
            let label = format!("seed {seed} step {step}: {read:?}");
            // `check` compares the events with the contract, warnings included.
            fx.check(&read, "reload", &label);
            for key in IpDbKey::ALL {
                let index = key.index();
                let Some((_, content)) = read.iter().find(|(path, _)| *path == paths[index]) else {
                    continue;
                };
                let had_good = before[index].current.is_some();
                let now = &fx.model[index];
                if had_good && now.failure.is_some() {
                    broke[index] = true;
                    crate::fv::hit("155");
                } else if broke[index] && now.failure.is_none() {
                    broke[index] = false;
                    crate::fv::hit("155 155/B1");
                }
                if let Some(failure) = before[index].failure
                    && now.failure.is_some()
                {
                    crate::fv::hit(if failure.1 == content.fingerprint() {
                        "157 157/B1"
                    } else {
                        "157"
                    });
                }
            }
        }
    }
}

/// FV-154: one file for both keys, replaced again while the service is still
/// working on the version it read.
#[test]
fn fv_ipdb_shared_file_replaces_both_keys_with_one_version() {
    let cases = if crate::fv::extended() { 3000 } else { 500 };
    for seed in 0..cases {
        let mut rng = Rng::new(seed + 20);
        let mut fx = Fx::new(Some("s"), Some("s"));
        let path = PathBuf::from("s");
        let good = |version: u8| Content::Good {
            version,
            country: true,
            asn: true,
        };
        fx.files.set(&path, good(0));
        fx.service.load_startup();
        fx.check(&[(path.clone(), good(0))], "startup", "start");
        for step in 0..20 {
            let content = match rng.below(6) {
                0 => Content::Broken(rng.below(2)),
                1 => Content::Missing,
                _ => good(rng.below(4) as u8),
            };
            fx.files.set(&path, content);
            let during = (rng.below(2) == 0).then(|| good(4 + rng.below(3) as u8));
            *lock(&fx.files.after_read) = during.map(|next| (path.clone(), next));
            let reads = fx.files.reads.load(Ordering::SeqCst);
            let returned = fx.service.refresh(std::slice::from_ref(&path));
            assert_eq!(
                fx.files.reads.load(Ordering::SeqCst),
                reads + 1,
                "one read for both keys"
            );
            assert_eq!(returned, [(path.clone(), content.fingerprint())]);
            let label = format!("seed {seed} step {step}: {content:?} then {during:?}");
            fx.check(&[(path.clone(), content)], "reload", &label);
            assert_eq!(fx.model[0].current, fx.model[1].current, "{label}");
            if let Some(next) = during {
                // The file changed under the read; the next read takes it whole.
                fx.service.refresh(std::slice::from_ref(&path));
                fx.check(&[(path.clone(), next)], "reload", &label);
                assert_eq!(fx.model[0].current, fx.model[1].current, "{label}");
                crate::fv::hit("154 154/B1");
            } else {
                crate::fv::hit("154");
            }
        }
    }
}

/// FV-154: lookups running beside replacements never pair two versions.
#[test]
fn fv_ipdb_concurrent_lookup_never_mixes_versions() {
    let files = Arc::new(Files::default());
    let lookup = Arc::new(IpLookup::new());
    let path = PathBuf::from("s");
    let good = |version: u8| Content::Good {
        version,
        country: true,
        asn: true,
    };
    files.set(&path, good(0));
    let service = IpInfoService::new(
        Some(path.clone()),
        Some(path.clone()),
        Arc::clone(&files) as Arc<dyn IpDbFileGateway>,
        Arc::clone(&lookup),
        Arc::new(Ticks::default()),
        Arc::new(Log::default()),
    );
    service.load_startup();
    let done = AtomicBool::new(false);
    let lookups = AtomicUsize::new(0);
    let rounds = if crate::fv::extended() { 40_000 } else { 5_000 };
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let address = "198.51.100.7".parse().expect("address");
            while !done.load(Ordering::SeqCst) {
                let (country, asn) = lookup.find(address);
                let version = asn.map(|asn| (asn.get() - 64_496) as u8);
                assert_eq!(country, version.map(country_of), "mixed database versions");
                lookups.fetch_add(1, Ordering::SeqCst);
            }
        });
        // The reader is running before the first replacement.
        while lookups.load(Ordering::SeqCst) == 0 {
            std::thread::yield_now();
        }
        for round in 0..rounds {
            files.set(&path, good((round % 7) as u8 + 1));
            service.refresh(std::slice::from_ref(&path));
        }
        done.store(true, Ordering::SeqCst);
    });
    crate::fv::hit("154");
}
