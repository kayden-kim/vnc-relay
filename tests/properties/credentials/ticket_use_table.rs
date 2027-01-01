// attach: crates/domain/src/ticket.rs::tests
//! FV-057..059 over long `UseTable` histories with an advancing clock. The
//! oracle is the list of earlier successful records: a `(role, jti)` pair is
//! used until the `exp + 5` of the record that took it (websocket-relay-v2
//! §1.9.4).

use super::*;

struct Rng(u64);

impl Rng {
    fn below(&mut self, bound: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % bound
    }
}

#[test]
fn fv_use_table_histories_allow_one_use_while_valid() {
    let mut rng = Rng(0x0057_0058_0059);
    let histories = if crate::fv::extended() { 2_000 } else { 200 };
    for history in 0..histories {
        let mut table = UseTable::new();
        // (role, jti, end of the record)
        let mut taken: Vec<(Role, u64, u64)> = Vec::new();
        let mut now = 1_000;
        for step in 0..100 {
            now += [0, 0, 1, 4, 5, 6, 20][rng.below(7) as usize];
            let role = [Role::Viewer, Role::Server][rng.below(2) as usize];
            let jti = rng.below(5);
            let exp = now - 8 + rng.below(30);
            let held = |wanted: Role| {
                taken
                    .iter()
                    .any(|&(r, j, end)| r == wanted && j == jti && end > now)
            };
            let other = match role {
                Role::Viewer => Role::Server,
                Role::Server => Role::Viewer,
            };
            let (expected, rules) = if exp + 5 <= now {
                (Err(TicketError::Expired), "058")
            } else if held(role) {
                (Err(TicketError::Reused), "057")
            } else if held(other) {
                (Ok(()), "059 059/B1")
            } else {
                (Ok(()), "057")
            };
            assert_eq!(
                table.try_record(role, &format!("jti-{jti}"), exp, now),
                expected,
                "history {history} step {step}: {role:?} jti {jti} exp {exp} now {now}"
            );
            if expected.is_ok() {
                taken.push((role, jti, exp + 5));
            }
            taken.retain(|&(_, _, end)| end > now);
            assert_eq!(table.len(), taken.len(), "history {history} step {step}");
            crate::fv::hit(rules);
        }
    }
}
