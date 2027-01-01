// attach: crates/adapters/src/file_watch.rs::tests
//! FV-154..157: the real watcher poll, `refresh_ip_db`, `IpInfoService` and
//! `MmdbFileGateway` over generated MMDB files whose content changes between
//! the watcher's probe, the loader's read, and the next poll.

use super::*;
use vnc_relay_application::ip_info::{IpDbRead, IpDbState, IpLookup};
use vnc_relay_application::ports::IpDbFileGateway;
use vnc_relay_testkit::mmdb::{self, MmdbWriter};

/// Content of the database file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Disk {
    Missing,
    TooLarge,
    Broken(u8),
    /// Country and ASN records of version A or B.
    Good(u8),
    /// ASN records only.
    AsnOnly(u8),
}

const DISKS: [Disk; 8] = [
    Disk::Missing,
    Disk::TooLarge,
    Disk::Broken(0),
    Disk::Broken(1),
    Disk::Good(0),
    Disk::Good(1),
    Disk::AsnOnly(0),
    Disk::AsnOnly(1),
];

const COUNTRIES: [&str; 2] = ["KR", "DE"];
const ASNS: [u32; 2] = [64496, 64511];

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

    fn disk(&mut self) -> Disk {
        match self.below(12) {
            // Rare: it allocates a file over 256 MiB.
            0 if self.below(3) == 0 => Disk::TooLarge,
            0 => Disk::Missing,
            1 => Disk::Missing,
            2 | 3 => Disk::Broken(0),
            4 => Disk::Broken(1),
            5 | 6 => Disk::Good(0),
            7 | 8 => Disk::Good(1),
            9 => Disk::AsnOnly(0),
            _ => Disk::AsnOnly(1),
        }
    }
}

fn put(path: &Path, disk: Disk) {
    let version = |v: u8| if v == 0 { "A" } else { "B" };
    let bytes = match disk {
        Disk::Missing => match std::fs::remove_file(path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                panic!("remove database: {error}")
            }
            _ => return,
        },
        Disk::TooLarge => {
            let file = std::fs::File::create(path).expect("create database");
            file.set_len(256 * 1024 * 1024 + 1).expect("grow database");
            return;
        }
        Disk::Broken(kind) => vec![b'x', kind],
        Disk::Good(v) => MmdbWriter::new(&format!("DBIP-{}", version(v)), 1_761_955_200)
            .insert(
                "198.51.100.0/24",
                mmdb::ipinfo(
                    COUNTRIES[usize::from(v)],
                    &format!("AS{}", ASNS[usize::from(v)]),
                    "Example",
                ),
            )
            .to_bytes(),
        Disk::AsnOnly(v) => MmdbWriter::new(&format!("ASN-{}", version(v)), 1_761_955_200)
            .insert(
                "198.51.100.0/24",
                mmdb::maxmind_asn(ASNS[usize::from(v)], "Example"),
            )
            .to_bytes(),
    };
    std::fs::write(path, bytes).expect("write database");
}

/// The real loader, with the file replaced just before it opens the file and
/// again after it has read it.
#[derive(Default)]
struct SwappingGateway(Mutex<Option<(Disk, Disk)>>);

impl IpDbFileGateway for SwappingGateway {
    fn read(&self, path: &Path) -> IpDbRead {
        let swap = self.0.lock().expect("swap lock").take();
        if let Some((seen, _)) = swap {
            put(path, seen);
        }
        let read = crate::ip_db::MmdbFileGateway.read(path);
        if let Some((_, after)) = swap {
            put(path, after);
        }
        read
    }
}

/// Country and ASN keys on the same file (config-v4 §1.12).
#[derive(Clone, Copy, Default)]
struct KeyModel {
    version: Option<u8>,
    /// The content the version in use came from.
    loaded: Option<Disk>,
    failure: Option<(&'static str, Disk)>,
}

impl KeyModel {
    fn read(&mut self, country: bool, disk: Disk) -> Option<(&'static str, String)> {
        let database = match disk {
            Disk::Good(v) => Ok((v, format!("DBIP-{}", ["A", "B"][usize::from(v)]))),
            Disk::AsnOnly(v) if !country => Ok((v, format!("ASN-{}", ["A", "B"][usize::from(v)]))),
            Disk::AsnOnly(_) => Err("unsupported_data"),
            Disk::Broken(_) => Err("invalid_format"),
            Disk::Missing => Err("file_unreadable"),
            Disk::TooLarge => Err("file_too_large"),
        };
        match database {
            Ok((version, kind)) => {
                if self.loaded == Some(disk) && self.failure.is_none() {
                    return None;
                }
                self.version = Some(version);
                self.loaded = Some(disk);
                self.failure = None;
                Some(("ip_db_loaded", kind))
            }
            Err(reason) => {
                if self.failure == Some((reason, disk)) {
                    return None;
                }
                self.failure = Some((reason, disk));
                Some(("ip_db_unavailable", reason.to_owned()))
            }
        }
    }
}

/// Applies one read of `disk` for both keys and returns the events it owes.
fn read_both(
    models: &mut [KeyModel; 2],
    disk: Disk,
    phase: &'static str,
) -> Vec<(&'static str, String, &'static str)> {
    [true, false]
        .into_iter()
        .zip(models.iter_mut())
        .filter_map(|(country, model)| model.read(country, disk))
        .map(|(name, value)| (name, value, phase))
        .collect()
}

#[tokio::test]
async fn fv_ipdb_watcher_processed_content_matches_what_was_applied() {
    let cases: u64 = if crate::fv::extended() { 250 } else { 40 };
    let root = db_dir("fv-processed");
    let fingerprints: Vec<Fingerprint> = DISKS
        .iter()
        .map(|&disk| {
            let scratch = root.join("scratch.mmdb");
            put(&scratch, disk);
            let fingerprint = crate::ip_db::fingerprint(&scratch);
            put(&scratch, Disk::Missing);
            fingerprint
        })
        .collect();
    for (index, one) in fingerprints.iter().enumerate() {
        assert!(!fingerprints[..index].contains(one), "{:?}", DISKS[index]);
    }
    let fingerprint_of = |disk: Disk| {
        let index = DISKS.iter().position(|&d| d == disk).expect("known disk");
        fingerprints[index]
    };

    for seed in 0..cases {
        let mut rng = Rng::new(seed + 1);
        let Fixture {
            mut watcher,
            mut sleeps,
            sink,
            mut stop,
            _stop_sender,
            ..
        } = fixture();
        let path = root.join(format!("shared-{seed}.mmdb"));
        let mut disk = rng.disk();
        put(&path, disk);
        let loader = Arc::new(SwappingGateway::default());
        let lookup = Arc::new(IpLookup::new());
        let service = Arc::new(IpInfoService::new(
            Some(path.clone()),
            Some(path.clone()),
            Arc::clone(&loader) as Arc<dyn IpDbFileGateway>,
            Arc::clone(&lookup),
            Arc::new(crate::clock::SystemClock::new()),
            sink.clone(),
        ));
        let read = service.load_startup();
        watcher.attach_ip_info(Arc::clone(&service), read);
        let mut models = [KeyModel::default(); 2];
        let mut expected = read_both(&mut models, disk, "startup");
        let mut processed = disk;
        assert_eq!(db_events(&sink), expected, "seed {seed} start");
        // The last read saw other content and the file went back.
        let mut reverted = false;
        let mut broke = [false; 2];
        for step in 0..25 {
            let redetect = reverted;
            if !redetect && rng.below(5) != 0 {
                disk = rng.disk();
                put(&path, disk);
            }
            let probe = disk;
            let label = format!("seed {seed} step {step}: processed {processed:?} probe {probe:?}");
            reverted = false;
            let before = models;
            if probe == processed {
                assert_eq!(watcher.on_tick(&mut stop).await, Flow::Continue, "{label}");
                assert!(sleeps.try_recv().is_err(), "{label}: no episode");
                assert_eq!(db_events(&sink), expected, "{label}");
                continue;
            }
            let seen = if rng.below(2) == 0 { probe } else { rng.disk() };
            let after = match rng.below(3) {
                0 => probe,
                1 => seen,
                _ => rng.disk(),
            };
            *loader.0.lock().expect("swap lock") = Some((seen, after));
            tick_through_episode(&mut watcher, &mut sleeps, &mut stop).await;
            assert!(
                loader.0.lock().expect("swap lock").is_none(),
                "{label}: the changed file was read"
            );
            disk = after;
            processed = seen;
            expected.extend(read_both(&mut models, seen, "reload"));
            let label = format!("{label} read {seen:?} then {after:?}");

            assert_eq!(
                watcher.ip_db.as_ref().expect("databases").processed[&path],
                fingerprint_of(seen),
                "{label}: processed content"
            );
            assert_eq!(db_events(&sink), expected, "{label}");
            let status = service.status();
            for (model, status) in models.iter().zip(&status) {
                let state = match (model.version, model.failure) {
                    (Some(_), None) => IpDbState::Loaded,
                    (Some(_), Some(_)) => IpDbState::Stale,
                    (None, _) => IpDbState::Unavailable,
                };
                assert_eq!(status.state, state, "{label}");
                assert_eq!(
                    status.error.map(|error| error.as_str()),
                    model.failure.map(|failure| failure.0),
                    "{label}"
                );
            }
            let (country, asn) = lookup.find("198.51.100.7".parse().expect("address"));
            assert_eq!(
                country.map(|code| code.to_string()),
                models[0]
                    .version
                    .map(|v| COUNTRIES[usize::from(v)].to_owned()),
                "{label}: country"
            );
            assert_eq!(
                asn.map(|asn| asn.get()),
                models[1].version.map(|v| ASNS[usize::from(v)]),
                "{label}: ASN"
            );
            crate::fv::hit(if redetect { "156 156/B1" } else { "156" });
            reverted = seen != probe && after == probe;

            if let Disk::Good(v) = seen {
                assert_eq!(models[0].version, Some(v), "{label}");
                assert_eq!(models[1].version, Some(v), "{label}");
                crate::fv::hit(if after == seen && seen == probe {
                    "154"
                } else {
                    "154 154/B1"
                });
            }
            for (key, model) in models.iter().enumerate() {
                if before[key].version.is_some() && model.failure.is_some() {
                    broke[key] = true;
                    crate::fv::hit("155");
                } else if broke[key] && model.failure.is_none() {
                    broke[key] = false;
                    crate::fv::hit("155 155/B1");
                }
                if let (Some(old), Some(new)) = (before[key].failure, model.failure) {
                    crate::fv::hit(if old == new { "157 157/B1" } else { "157" });
                }
            }
        }
        put(&path, Disk::Missing);
    }
    std::fs::remove_dir_all(&root).expect("remove database directory");
}
