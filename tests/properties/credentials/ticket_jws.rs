// attach: crates/adapters/src/ticket/jws.rs::tests
//! FV-054: member names are unique per JSON object, not per document.
//! The generator decides which objects repeat a decoded name while it writes the
//! text, so the expected verdict never comes from the scanner under test.

use std::collections::HashSet;
use std::fmt::Write as _;

use super::*;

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

/// Decoded names. Parents, siblings, and nested objects draw from the same pool.
const NAMES: [&str; 8] = ["a", "b", "jti", "iat", "q\"{", "back\\slash", "é", ":}]["];

fn space(rng: &mut Rng, out: &mut String) {
    out.push_str(["", "", " ", "\n", "\t ", "\r\n"][rng.below(6)]);
}

/// Writes one JSON string, choosing for each character between its plain
/// spelling and a `\uXXXX` escape.
fn string(rng: &mut Rng, text: &str, out: &mut String) {
    out.push('"');
    let escape_all = rng.below(3) == 0;
    for ch in text.chars() {
        if escape_all || rng.below(8) == 0 {
            let mut units = [0_u16; 2];
            for unit in ch.encode_utf16(&mut units) {
                write!(out, "\\u{unit:04x}").unwrap();
            }
        } else if ch == '"' || ch == '\\' {
            out.push('\\');
            out.push(ch);
        } else {
            out.push(ch);
        }
    }
    out.push('"');
}

fn value(rng: &mut Rng, depth: usize, out: &mut String, repeated: &mut bool) {
    match rng.below(if depth == 0 { 3 } else { 7 }) {
        0 => out.push_str(["1", "true", "null", "-2.5e1"][rng.below(4)]),
        1 => {
            let text = ["{\"a\":1,\"a\":2}", "}", "]:", "\\", "a"][rng.below(5)];
            string(rng, text, out);
        }
        2 => out.push_str("{}"),
        3 | 4 => object_text(rng, depth - 1, out, repeated),
        _ => {
            out.push('[');
            for index in 0..rng.below(4) {
                if index != 0 {
                    out.push(',');
                }
                space(rng, out);
                value(rng, depth - 1, out, repeated);
            }
            out.push(']');
        }
    }
}

/// Writes one object and sets `repeated` when any object holds a name twice.
fn object_text(rng: &mut Rng, depth: usize, out: &mut String, repeated: &mut bool) {
    let mut seen = HashSet::new();
    let may_repeat = rng.below(6) == 0;
    out.push('{');
    let mut written = 0;
    for _ in 0..rng.below(5) {
        let name = NAMES[rng.below(NAMES.len())];
        if seen.contains(name) && !may_repeat {
            continue;
        }
        if !seen.insert(name) {
            *repeated = true;
        }
        if written != 0 {
            out.push(',');
        }
        written += 1;
        space(rng, out);
        string(rng, name, out);
        space(rng, out);
        out.push(':');
        space(rng, out);
        value(rng, depth, out, repeated);
        space(rng, out);
    }
    out.push('}');
}

/// The signed payload of a valid ticket with one more member holding `tree`.
fn with_member(base: &str, tree: &str) -> String {
    format!("{},\"ext\":{tree}}}", base.strip_suffix('}').unwrap())
}

#[test]
fn fv_ticket_member_names_are_scoped_per_object() {
    let signer = signer();
    let keys = keys(&signer);
    let header = r#"{"alg":"ES256","kid":"key"}"#;
    let base = payload().to_string();
    let mut rng = Rng(0x0054_0001);
    let rounds = if crate::fv::extended() { 20_000 } else { 1_500 };
    let (mut accepted, mut refused) = (0, 0);
    for round in 0..rounds {
        let mut tree = String::new();
        let mut repeated = false;
        object_text(&mut rng, 4, &mut tree, &mut repeated);
        serde_json::from_str::<Value>(&tree).unwrap();
        assert_eq!(
            object(tree.as_bytes()).is_some(),
            !repeated,
            "round {round}: {tree}"
        );
        // The same tree in a signed payload and in a signed header.
        let in_payload = sign(&signer, header, &with_member(&base, &tree));
        let in_header = sign(&signer, &with_member(header, &tree), &base);
        for ticket in [in_payload, in_header] {
            match verify(&ticket, &keys, policy(), 100) {
                Ok(claims) => assert!(!repeated && claims.jti == "id", "round {round}: {tree}"),
                Err(error) => {
                    assert!(repeated, "round {round}: {tree}");
                    assert_eq!(error.reason, TicketError::Invalid);
                    assert_eq!(error.jti, None);
                }
            }
        }
        if repeated {
            refused += 1;
        } else {
            accepted += 1;
        }
        crate::fv::hit("054");
    }
    assert!(accepted > rounds / 4 && refused > rounds / 20);
}

#[test]
fn fv_ticket_objects_in_arrays_may_reuse_parent_names() {
    let signer = signer();
    let keys = keys(&signer);
    let header = r#"{"alg":"ES256","kid":"key"}"#;
    let base = payload().to_string();
    let mut rng = Rng(0x0054_00b1);
    for name in NAMES {
        for arrays in 1..=3 {
            for elements in 1..=3 {
                // `name` on the parent, again on objects inside arrays.
                for repeat_inside in [false, true] {
                    let mut element = String::from("{");
                    string(&mut rng, name, &mut element);
                    element.push_str(":1");
                    if repeat_inside {
                        element.push(',');
                        string(&mut rng, name, &mut element);
                        element.push_str(":2");
                    }
                    element.push('}');
                    let mut tree = String::from("{");
                    string(&mut rng, name, &mut tree);
                    tree.push(':');
                    tree.push_str(&"[".repeat(arrays));
                    tree.push_str(&vec![element; elements].join(","));
                    tree.push_str(&"]".repeat(arrays));
                    tree.push('}');
                    let ticket = sign(&signer, header, &with_member(&base, &tree));
                    let result = verify(&ticket, &keys, policy(), 100);
                    assert_eq!(result.is_ok(), !repeat_inside, "{tree}");
                    crate::fv::hit("054 054/B1");
                }
            }
        }
    }
    // A claim repeated at the top level under another spelling is refused.
    for claim in ["iss", "aud", "rh", "rid", "jti", "iat", "exp"] {
        let mut name = String::new();
        for unit in claim.encode_utf16() {
            write!(name, "\\u{unit:04x}").unwrap();
        }
        let again = format!(
            "{},\"{name}\":{}}}",
            base.strip_suffix('}').unwrap(),
            payload()[claim]
        );
        let ticket = sign(&signer, header, &again);
        assert_eq!(
            verify(&ticket, &keys, policy(), 100).unwrap_err().reason,
            TicketError::Invalid,
            "{claim}"
        );
        crate::fv::hit("054");
    }
}
