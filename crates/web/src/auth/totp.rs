//! TOTP (RFC 6238) and recovery codes: the pure parts of the second factor.
//!
//! Codes are the authenticator apps' default: HMAC-SHA1, six digits, a
//! 30-second step. A code is accepted for the current step or the one either
//! side of it, to allow for clock drift and slow typing. Recovery codes are
//! 80 random bits written as 16 base32 characters in groups of four, and
//! stored as their SHA-256.

use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use data_encoding::{BASE32_NOPAD, HEXLOWER};
use hmac::{Hmac, KeyInit, Mac};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use sha1::Sha1;
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

/// The issuer shown in authenticator apps.
const ISSUER: &str = "valycheck";
/// Seconds per time step.
const STEP_SECS: u64 = 30;
/// Codes have this many digits: `10^6`.
const MODULUS: u32 = 1_000_000;
/// Bytes in a new key: 160 bits, RFC 4226's recommendation.
const SECRET_BYTES: usize = 20;
/// Recovery codes made at enrolment.
pub const RECOVERY_CODES: usize = 10;
/// Random bytes per recovery code: 80 bits, 16 base32 characters.
const RECOVERY_BYTES: usize = 10;

/// A TOTP shared key. Its `Debug` never shows the key, it is not
/// `Clone`, and its bytes are wiped when it drops.
#[derive(PartialEq, Eq)]
pub struct Secret(Zeroizing<Vec<u8>>);

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret([redacted])")
    }
}

impl Secret {
    /// A new random key.
    pub fn generate() -> Result<Self, getrandom::Error> {
        let mut key = Zeroizing::new(vec![0_u8; SECRET_BYTES]);
        getrandom::fill(&mut key)?;
        Ok(Self(key))
    }

    /// The key `bytes`, as stored.
    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        Self(Zeroizing::new(bytes))
    }

    /// The key in unpadded base32, as authenticator apps take it.
    pub fn from_base32(text: &str) -> Option<Self> {
        BASE32_NOPAD.decode(text.as_bytes()).ok().map(Self::from_bytes)
    }

    /// The raw key.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// The key in unpadded base32, as authenticator apps take it.
    pub fn to_base32(&self) -> String {
        BASE32_NOPAD.encode(&self.0)
    }

    /// The `otpauth://` URI an authenticator app scans, for `account`.
    pub fn uri(&self, account: &str) -> String {
        let label = utf8_percent_encode(account, NON_ALPHANUMERIC);
        format!(
            "otpauth://totp/{ISSUER}:{label}?secret={}&issuer={ISSUER}&algorithm=SHA1&digits=6&period={STEP_SECS}",
            self.to_base32()
        )
    }

    /// The code for time step `step`; `None` only if HMAC refused the key,
    /// which it never does.
    pub fn code(&self, step: u64) -> Option<u32> {
        let mut mac = <Hmac<Sha1> as KeyInit>::new_from_slice(&self.0).ok()?;
        mac.update(&step.to_be_bytes());
        let digest = mac.finalize().into_bytes();
        // RFC 4226's dynamic truncation.
        let offset = usize::from(digest.last()? & 0x0f);
        let bytes: [u8; 4] = digest.get(offset..offset.checked_add(4)?)?.try_into().ok()?;
        (u32::from_be_bytes(bytes) & 0x7fff_ffff).checked_rem(MODULUS)
    }

    /// The step, among `now` and the one either side, whose code is
    /// `code`, skipping steps up to `after` (already used).
    pub fn matching_step(&self, code: u32, now: u64, after: Option<u64>) -> Option<u64> {
        [Some(now), now.checked_sub(1), now.checked_add(1)]
            .into_iter()
            .flatten()
            .filter(|step| after.is_none_or(|used| *step > used))
            .find(|step| self.code(*step) == Some(code))
    }
}

/// The time step `at` falls in.
pub fn step_at(at: SystemTime) -> u64 {
    at.duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
        .checked_div(STEP_SECS)
        .unwrap_or(0)
}

/// What the admin typed in the code field.
#[derive(Clone, PartialEq, Eq)]
pub enum Input {
    /// Six digits (spaces ignored): a TOTP code.
    Code(u32),
    /// Anything else, as a recovery code: its hash.
    Recovery(String),
}

impl fmt::Debug for Input {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Code(_) => f.write_str("Code([redacted])"),
            Self::Recovery(_) => f.write_str("Recovery([redacted])"),
        }
    }
}

impl Input {
    /// Reads `typed`: six digits are a code, anything else a recovery code.
    pub fn parse(typed: &str) -> Self {
        let digits: String = typed.chars().filter(|c| !c.is_whitespace()).collect();
        if digits.len() == 6
            && digits.bytes().all(|b| b.is_ascii_digit())
            && let Ok(code) = digits.parse()
        {
            return Self::Code(code);
        }
        Self::Recovery(recovery_hash(typed))
    }

    /// Reads `typed` as a TOTP code only.
    pub fn code(typed: &str) -> Option<u32> {
        match Self::parse(typed) {
            Self::Code(code) => Some(code),
            Self::Recovery(_) => None,
        }
    }
}

/// New recovery codes, as shown to the admin once.
pub fn recovery_codes() -> Result<Vec<String>, getrandom::Error> {
    (0..RECOVERY_CODES)
        .map(|_| {
            let mut bytes = [0_u8; RECOVERY_BYTES];
            getrandom::fill(&mut bytes)?;
            let text = BASE32_NOPAD.encode(&bytes).to_ascii_lowercase();
            let groups: Vec<&str> =
                text.as_bytes().chunks(4).filter_map(|g| std::str::from_utf8(g).ok()).collect();
            Ok(groups.join("-"))
        })
        .collect()
}

/// The hash a recovery code is stored as: SHA-256 over its letters and
/// digits, uppercased, so case, dashes and spaces do not matter.
pub fn recovery_hash(code: &str) -> String {
    let normalized: String =
        code.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_uppercase()).collect();
    HEXLOWER.encode(&Sha256::digest(normalized.as_bytes()))
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use super::{Input, RECOVERY_CODES, Secret, recovery_codes, recovery_hash, step_at};

    /// RFC 6238's SHA-1 key.
    fn rfc_secret() -> Secret {
        Secret::from_bytes(b"12345678901234567890".to_vec())
    }

    #[test]
    fn rfc_6238_test_vectors() {
        // Appendix B's SHA-1 rows, cut to six digits.
        for (time, want) in [
            (59, 287_082),
            (1_111_111_109, 81_804),
            (1_111_111_111, 50_471),
            (1_234_567_890, 5_924),
            (2_000_000_000, 279_037),
            (20_000_000_000, 353_130),
        ] {
            let step = step_at(UNIX_EPOCH + Duration::from_secs(time));
            assert_eq!(rfc_secret().code(step), Some(want), "{time}");
        }
    }

    #[test]
    fn a_code_matches_its_step_or_one_either_side_unless_used() {
        let secret = rfc_secret();
        let code = secret.code(100).unwrap();
        assert_eq!(secret.matching_step(code, 100, None), Some(100));
        assert_eq!(secret.matching_step(code, 101, None), Some(100));
        assert_eq!(secret.matching_step(code, 99, None), Some(100));
        assert_eq!(secret.matching_step(code, 102, None), None);
        assert_eq!(secret.matching_step(code, 100, Some(99)), Some(100));
        assert_eq!(secret.matching_step(code, 100, Some(100)), None, "a replay");
    }

    #[test]
    fn keys_round_trip_through_base32_and_the_uri() {
        let secret = Secret::generate().unwrap();
        assert_eq!(secret.as_bytes().len(), 20);
        let decoded = Secret::from_base32(&secret.to_base32()).unwrap();
        assert_eq!(decoded.as_bytes(), secret.as_bytes());
        assert_ne!(Secret::generate().unwrap(), secret);
        assert_eq!(Secret::from_base32("not base32!"), None);

        let uri = rfc_secret().uri("ops admin");
        assert_eq!(
            uri,
            "otpauth://totp/valycheck:ops%20admin?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ\
             &issuer=valycheck&algorithm=SHA1&digits=6&period=30"
        );
    }

    #[test]
    fn input_is_six_digits_or_a_recovery_code() {
        assert_eq!(Input::parse(" 012 345 "), Input::Code(12_345));
        assert_eq!(Input::code("12345"), None);
        assert_eq!(Input::parse("abcd-efgh"), Input::Recovery(recovery_hash("ABCDEFGH")));
        assert_eq!(Input::parse("1234567"), Input::Recovery(recovery_hash("1234567")));
    }

    #[test]
    fn recovery_codes_are_random_and_hash_loosely() {
        let codes = recovery_codes().unwrap();
        assert_eq!(codes.len(), RECOVERY_CODES);
        for code in &codes {
            assert_eq!(code.len(), 19, "{code}");
            assert_eq!(code.matches('-').count(), 3, "{code}");
        }
        assert_ne!(codes.first(), codes.get(1));
        let code = codes.first().unwrap();
        assert_eq!(recovery_hash(code), recovery_hash(&code.to_uppercase().replace('-', " ")));
        assert_eq!(recovery_hash(code).len(), 64);
    }

    #[test]
    fn debug_hides_keys_and_codes() {
        assert!(!format!("{:?}", rfc_secret()).contains("49"));
        assert_eq!(format!("{:?}", Input::Code(123_456)), "Code([redacted])");
    }
}
