//! Argon2id password hashes (cli-v1 §1.4) with the argon2 crate.
//! Design: docs/architectures/admin-accounts.md.

use argon2::{Algorithm, Argon2, Params, PasswordHasher as _, Version};
use aws_lc_rs::constant_time;
use vnc_relay_application::ports::{HashError, PasswordHashGateway, PasswordVerifyGateway};
use vnc_relay_domain::account::{Argon2Params, Password, PasswordHash};

use crate::crypto;

const SALT_BYTES: usize = 16;
const HASH_BYTES: usize = 32;

/// Argon2id, version 19, 32-byte output, 16-byte salt from the OS random
/// source.
#[derive(Debug, Clone, Copy, Default)]
pub struct Argon2PasswordHashGateway;

impl PasswordHashGateway for Argon2PasswordHashGateway {
    fn hash(&self, password: &Password, params: Argon2Params) -> Result<PasswordHash, HashError> {
        let mut salt = [0u8; SALT_BYTES];
        crypto::random_bytes(&mut salt).map_err(|e| HashError(e.to_string()))?;
        let params = Params::new(
            params.memory_kib,
            params.iterations,
            params.parallelism,
            Some(HASH_BYTES),
        )
        .map_err(|e| HashError(format!("해시 매개변수를 쓸 수 없다: {e}.")))?;
        let encoded = Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
            .hash_password_with_salt(password.as_bytes(), &salt)
            .map_err(|e| HashError(format!("비밀번호 해시를 만들 수 없다: {e}.")))?
            .to_string();
        PasswordHash::parse(&encoded)
            .map_err(|e| HashError(format!("만든 해시 문자열이 계정 파일 형식과 다르다: {e}.")))
    }
}

/// Checks a typed password against a stored Argon2id hash (management-api-v1
/// §1.5). `Ok(false)` is a wrong password; `Err` means the check itself failed.
///
/// It hashes with the values that the account file parser decoded. A second PHC
/// parse would refuse records that the account file allows, such as a salt
/// longer than 48 bytes (cli-v1 §1.4).
#[derive(Debug, Clone, Copy, Default)]
pub struct Argon2PasswordVerifyGateway;

impl PasswordVerifyGateway for Argon2PasswordVerifyGateway {
    fn verify(&self, typed: &str, hash: &PasswordHash) -> Result<bool, HashError> {
        let failed = |e: argon2::Error| HashError(format!("비밀번호 해시를 검증할 수 없다: {e}."));
        let params = hash.params();
        let params = Params::new(
            params.memory_kib,
            params.iterations,
            params.parallelism,
            Some(HASH_BYTES),
        )
        .map_err(failed)?;
        let mut computed = [0u8; HASH_BYTES];
        Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
            .hash_password_into(typed.as_bytes(), hash.salt(), &mut computed)
            .map_err(failed)?;
        Ok(constant_time::verify_slices_are_equal(&computed, hash.digest()).is_ok())
    }
}

#[cfg(test)]
mod tests {
    use argon2::PasswordVerifier as _;

    use super::*;

    /// The lowest approved cost keeps the test fast.
    const PARAMS: Argon2Params = Argon2Params {
        memory_kib: 19_456,
        iterations: 2,
        parallelism: 1,
    };

    /// spec: operations.md:OPS-029 partial
    #[test]
    fn makes_salted_argon2id_hashes_that_verify_the_password() {
        let password =
            Password::parse("correct horse battery".to_owned()).unwrap_or_else(|e| panic!("{e}"));
        let first = Argon2PasswordHashGateway
            .hash(&password, PARAMS)
            .unwrap_or_else(|e| panic!("{e}"));
        let second = Argon2PasswordHashGateway
            .hash(&password, PARAMS)
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(
            first
                .as_str()
                .starts_with("$argon2id$v=19$m=19456,t=2,p=1$")
        );
        assert_eq!(first.params(), PARAMS);
        // A new salt each time.
        assert_ne!(first.as_str(), second.as_str());
        let argon2 = Argon2::default();
        assert!(
            argon2
                .verify_password(b"correct horse battery", first.as_str())
                .is_ok()
        );
        assert!(
            argon2
                .verify_password(b"correct horse batterz", first.as_str())
                .is_err()
        );
    }

    /// Unpadded standard Base64, to build account file records by hand.
    fn base64(bytes: &[u8]) -> String {
        const ALPHABET: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut text = String::new();
        for chunk in bytes.chunks(3) {
            let mut word = [0u8; 4];
            word[1..=chunk.len()].copy_from_slice(chunk);
            let word = u32::from_be_bytes(word);
            for i in 0..=chunk.len() {
                text.push(ALPHABET[(word >> (18 - 6 * i)) as usize & 63] as char);
            }
        }
        text
    }

    /// The account file takes any salt of 16 bytes or more and reads the cost
    /// fields as decimal numbers (cli-v1 §1.4).
    /// spec: operations.md:OPS-029 partial
    #[test]
    fn every_record_the_account_parser_accepts_can_be_verified() {
        let salt = [7u8; 49];
        let params = Params::new(19_456, 2, 1, Some(HASH_BYTES)).unwrap_or_else(|e| panic!("{e}"));
        let mut digest = [0u8; HASH_BYTES];
        Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
            .hash_password_into(b"correct horse battery", &salt, &mut digest)
            .unwrap_or_else(|e| panic!("{e}"));
        for costs in ["m=19456,t=2,p=1", "m=019456,t=02,p=01"] {
            let text = format!(
                "$argon2id$v=19${costs}${}${}",
                base64(&salt),
                base64(&digest)
            );
            let hash = PasswordHash::parse(&text).unwrap_or_else(|e| panic!("{costs}: {e}"));
            for (typed, expected) in [
                ("correct horse battery", true),
                ("correct horse batterz", false),
            ] {
                assert_eq!(
                    Argon2PasswordVerifyGateway
                        .verify(typed, &hash)
                        .map_err(|e| e.0),
                    Ok(expected),
                    "{costs}"
                );
            }
        }
    }

    // Covers the hash check only. The HTTP refusal and the identical answer
    // are tested in the integration tests.
    /// spec: management.md:MGT-018 partial
    #[test]
    fn verifier_accepts_the_right_password_and_refuses_another() {
        let password =
            Password::parse("correct horse battery".to_owned()).unwrap_or_else(|e| panic!("{e}"));
        let hash = Argon2PasswordHashGateway
            .hash(&password, PARAMS)
            .unwrap_or_else(|e| panic!("{e}"));
        let right = Argon2PasswordVerifyGateway
            .verify("correct horse battery", &hash)
            .unwrap_or_else(|e| panic!("{e}"));
        let wrong = Argon2PasswordVerifyGateway
            .verify("correct horse batterz", &hash)
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(right);
        assert!(!wrong);
    }
}
