// attach: tests/reload.rs
//! FV-231 at process start: generated key files of both roles. A file that
//! breaks config-v4 §1.11, or a point shared by the roles (§1.6), stops the
//! real binary with exit code 3 before any listener is bound.

use std::net::TcpListener;

use aws_lc_rs::signature::{EcdsaKeyPair, KeyPair};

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

fn base64url(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut text = String::new();
    for chunk in bytes.chunks(3) {
        let mut block = [0u8; 3];
        block[..chunk.len()].copy_from_slice(chunk);
        let value = u32::from_be_bytes([0, block[0], block[1], block[2]]);
        for index in 0..=chunk.len() {
            text.push(char::from(
                ALPHABET[((value >> (18 - index * 6)) & 63) as usize],
            ));
        }
    }
    text
}

/// The public JWK of a fresh P-256 key.
fn fresh_key(kid: &str) -> serde_json::Value {
    let rng = aws_lc_rs::rand::SystemRandom::new();
    let algorithm = &aws_lc_rs::signature::ECDSA_P256_SHA256_FIXED_SIGNING;
    let document = EcdsaKeyPair::generate_pkcs8(algorithm, &rng).unwrap();
    let pair = EcdsaKeyPair::from_pkcs8(algorithm, document.as_ref()).unwrap();
    let point = pair.public_key().as_ref();
    serde_json::json!({
        "kty": "EC", "crv": "P-256", "kid": kid,
        "x": base64url(&point[1..33]), "y": base64url(&point[33..65])
    })
}

#[test]
fn fv_startup_refuses_invalid_or_shared_role_keys() {
    let _lock = lock_ports();
    let ports = Ports::free();
    let base = config_text(ports, VIEWER_ONLY, CERT, KEY)
        + &ticket_config("viewer", true, "viewer.jwks")
        + &ticket_config("server", true, "server.jwks");
    let file = |keys: &[serde_json::Value]| serde_json::json!({ "keys": keys }).to_string();
    let mut rng = Rng(0x0231_57a7);
    let rounds = if crate::fv::extended() { 120 } else { 18 };
    for round in 0..rounds {
        let shared = round % 3 == 0;
        // Each role gets its own keys, then a sharing round copies one viewer
        // point into the server file under another kid.
        let mut viewer = vec![fresh_key("viewer-a")];
        if rng.below(2) == 0 {
            viewer.push(fresh_key("viewer-b"));
        }
        let mut server = vec![fresh_key("server-a")];
        if shared {
            let mut copy = viewer[rng.below(viewer.len())].clone();
            copy["kid"] = "server-b".into();
            if rng.below(2) == 0 {
                server = vec![copy];
            } else {
                server.insert(rng.below(2), copy);
            }
        }
        let mut texts = [file(&viewer), file(&server)];
        let broken = if shared { None } else { Some(rng.below(2)) };
        if let Some(role) = broken {
            let good = if role == 0 { &viewer[0] } else { &server[0] };
            let mut changed = good.clone();
            texts[role] = match rng.below(6) {
                0 => "not json".to_owned(),
                1 => file(&[]),
                2 => {
                    changed["d"] = "PRIVATE".into();
                    file(&[changed])
                }
                3 => file(&[good.clone(), good.clone()]),
                4 => {
                    changed["crv"] = "P-384".into();
                    file(&[changed])
                }
                _ => " ".repeat(65_537),
            };
        }
        let config = setup(&format!("fv-startup-keys-{round}"), &base);
        write(&config.with_file_name("viewer.jwks"), &texts[0]);
        write(&config.with_file_name("server.jwks"), &texts[1]);
        // Holding a port shows that the check comes before binding.
        let held = TcpListener::bind(("127.0.0.1", ports.status)).unwrap();
        let output = ticket_startup_output(&config);
        drop(held);
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.code(), Some(3), "round {round}: {stderr}");
        let role = match broken {
            Some(0) => "viewer",
            _ => "server",
        };
        assert!(
            stderr.contains(&format!(
                "error[ticket_keys_invalid] key=relay.ticket.{role}.public_keys_file:"
            )),
            "round {round}: {stderr}"
        );
        for other in ports.all() {
            assert!(TcpListener::bind(("127.0.0.1", other)).is_ok());
        }
        std::fs::remove_dir_all(config.parent().unwrap()).unwrap();
        crate::fv::hit(if shared { "231 231/B1" } else { "231" });
    }
}
