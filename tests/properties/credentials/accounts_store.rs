// attach: crates/adapters/src/accounts_file/store.rs
//! FV-214: only a temporary file whose re-read accounts equal the intended
//! list becomes the account file (cli-v1 §1.6 steps 4 and 5).

use super::*;
use vnc_relay_domain::account::{Name, PasswordHash};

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
            "vnc-relay-fv-publish-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn entries(&self) -> usize {
        std::fs::read_dir(&self.0).unwrap().count()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const NAMES: [&str; 5] = ["alice", "bob", "carol", "dave", "erin"];

fn account(name: usize, params: &str, tag: usize) -> Account {
    let letter = char::from(b'A' + (tag % 26) as u8);
    Account {
        name: Name::parse(NAMES[name]).unwrap(),
        password_hash: PasswordHash::parse(&format!(
            "$argon2id$v=19${params}$AAAAAAAAAAAAAAAAAAAAAA${letter}AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
        ))
        .unwrap(),
    }
}

/// Distinct names in a random order.
fn accounts(rng: &mut Rng) -> Vec<Account> {
    let first = rng.below(5);
    let step = 1 + rng.below(4);
    (0..1 + rng.below(4))
        .map(|i| account((first + i * step) % 5, "m=19456,t=2,p=1", rng.below(26)))
        .collect()
}

#[test]
fn fv_accounts_publish_only_a_verified_temporary_file() {
    let mut rng = Rng(0x0214_0001);
    let rounds = if crate::fv::extended() { 600 } else { 80 };
    let scratch = Scratch::new("replace");
    let path = scratch.0.join("accounts.toml");
    let file = AccountsFile::new(path.clone());
    std::fs::write(&path, render(&[account(0, "m=19456,t=2,p=1", 0)])).unwrap();
    for round in 0..rounds {
        let mut next = accounts(&mut rng);
        // A list whose file would fail the check of step 4.
        let fault = rng.below(5);
        match fault {
            1 => {
                let mut again = next[rng.below(next.len())].clone();
                again.password_hash = account(0, "m=19456,t=2,p=1", 25).password_hash;
                next.push(again);
            }
            2..=4 => {
                let params =
                    ["m=1048577,t=2,p=1", "m=19456,t=11,p=1", "m=19456,t=2,p=17"][fault - 2];
                let at = rng.below(next.len());
                next[at] = account(
                    NAMES
                        .iter()
                        .position(|n| *n == next[at].name.as_str())
                        .unwrap(),
                    params,
                    3,
                );
            }
            _ => {}
        }
        let before = std::fs::read(&path).unwrap();
        let result = file.update(&mut |_| Ok(next.clone()), &mut |w| panic!("{w:?}"));
        if fault == 0 {
            assert_eq!(result, Ok(()), "round {round}");
            let mut expected = next;
            expected.sort_by(|a, b| a.name.as_str().cmp(b.name.as_str()));
            let saved = super::super::read(&path, HashFloor::Accept)
                .unwrap()
                .unwrap()
                .accounts;
            assert_eq!(saved, expected, "round {round}");
            crate::fv::hit("214");
        } else {
            assert!(result.is_err(), "round {round} fault {fault}");
            assert_eq!(std::fs::read(&path).unwrap(), before, "round {round}");
            crate::fv::hit("214 214/B1");
        }
        assert_eq!(scratch.entries(), 1, "round {round}");
    }
}

/// A lost final newline changes the bytes, not the account list. Deleting
/// the closing quote or changing a field must still prevent publication.
#[test]
fn fv_accounts_temporary_file_that_reads_back_differently_fails() {
    let mut rng = Rng(0x0214_00b1);
    let rounds = if crate::fv::extended() { 400 } else { 60 };
    let scratch = Scratch::new("readback");
    for round in 0..rounds {
        let temp = scratch.0.join("accounts.toml.tmp");
        let elsewhere = scratch.0.join("written");
        let mut intended = accounts(&mut rng);
        intended.sort_by(|a, b| a.name.as_str().cmp(b.name.as_str()));
        let mut found = intended.clone();
        let text = match rng.below(5) {
            0 => {
                found.pop();
                render(&found)
            }
            1 => {
                let at = rng.below(found.len());
                let tag =
                    if found[at].password_hash == account(0, "m=19456,t=2,p=1", 1).password_hash {
                        2
                    } else {
                        1
                    };
                found[at].password_hash = account(0, "m=19456,t=2,p=1", tag).password_hash;
                render(&found)
            }
            2 => {
                let unused = NAMES
                    .iter()
                    .position(|n| intended.iter().all(|a| a.name.as_str() != *n))
                    .unwrap();
                found.push(account(unused, "m=19456,t=2,p=1", 0));
                render(&found)
            }
            3 => {
                let whole = render(&found);
                whole[..whole.len() - 1 - rng.below(20)].to_owned()
            }
            _ => String::new(),
        };
        let same_accounts = text.trim_end() == render(&intended).trim_end();
        std::fs::write(&temp, text).unwrap();
        let handle = create_owner_only(&elsewhere).unwrap();
        assert_eq!(
            fill_and_check(handle, &temp, &intended).is_ok(),
            same_accounts,
            "round {round}"
        );
        std::fs::remove_file(&temp).unwrap();
        std::fs::remove_file(&elsewhere).unwrap();
        crate::fv::hit(if same_accounts { "214" } else { "214 214/B1" });
    }
}
