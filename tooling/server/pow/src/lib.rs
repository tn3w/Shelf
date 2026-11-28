use hmac::{Hmac, KeyInit, Mac};
use scrypt::Params;
use sha2::Sha256;
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub const SOLUTIONS: usize = 12;
pub const SCRYPT_LOG_COST: u8 = 12;
pub const SCRYPT_BLOCK_SIZE: u32 = 8;
pub const DEFAULT_DIFFICULTY: u32 = 5;
pub const DEFAULT_REQUESTS_PER_MINUTE: u32 = 300;
const CHALLENGE_SECONDS: u32 = 60;
const ATTEMPTS_PER_MINUTE: u32 = 30;
const MAX_DIFFICULTY: u32 = 16;
const SLOTS: usize = 1 << 16;
const MAX_PENDING: usize = 1_000_000;
const CHALLENGE_BYTES: usize = 24;
const TOKEN_BYTES: usize = 32;

#[derive(Debug)]
pub enum Check {
    Valid,
    Invalid,
    Limited,
}

#[derive(Clone, Copy)]
pub enum Kind {
    Work = 0,
    Human = 1,
}

impl Kind {
    pub fn seconds(self) -> u32 {
        match self {
            Kind::Work => 6 * 3600,
            Kind::Human => 7 * 24 * 3600,
        }
    }
}

pub struct Pow {
    secret: Vec<u8>,
    difficulty: u32,
    requests_per_minute: u32,
    spent: Mutex<HashMap<[u8; 8], u32>>,
    usage: Vec<AtomicU64>,
    attempts: Vec<AtomicU64>,
}

fn now() -> u32 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as u32)
}

fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).expect("random bytes");
    bytes
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn unhex<const N: usize>(text: &str) -> Option<[u8; N]> {
    if text.len() != N * 2 || !text.is_ascii() {
        return None;
    }
    let mut bytes = [0u8; N];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(bytes)
}

fn leading_zero_bits(hash: &[u8]) -> u32 {
    let zero_bytes = hash.iter().take_while(|&&byte| byte == 0).count();
    let rest = hash.get(zero_bytes).map_or(0, |byte| byte.leading_zeros());
    zero_bytes as u32 * 8 + rest
}

fn work(challenge: &[u8], counter: u32) -> u32 {
    let params = Params::new(SCRYPT_LOG_COST, SCRYPT_BLOCK_SIZE, 1).expect("params");
    let mut output = [0u8; 32];
    scrypt::scrypt(challenge, &counter.to_be_bytes(), &params, &mut output)
        .expect("scrypt");
    leading_zero_bits(&output)
}

fn expiry(bytes: &[u8]) -> u32 {
    u32::from_be_bytes(bytes[..4].try_into().unwrap_or_default())
}

fn distinct(counters: &[u32]) -> bool {
    let mut sorted = counters.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    sorted.len() == counters.len()
}

fn within(slot: &AtomicU64, minute: u32, limit: u32) -> bool {
    let in_minute =
        |packed: u64| if (packed >> 32) as u32 == minute { packed as u32 } else { 0 };
    let update =
        |packed| Some(u64::from(minute) << 32 | u64::from(in_minute(packed) + 1));
    let previous = slot.try_update(Ordering::Relaxed, Ordering::Relaxed, update);
    in_minute(previous.unwrap_or(0)) < limit
}

pub fn solve(challenge: &str, difficulty: u32) -> Option<Vec<u32>> {
    let bytes: [u8; CHALLENGE_BYTES] = unhex(challenge)?;
    let found = (0u32..).filter(|&counter| work(&bytes, counter) >= difficulty);
    Some(found.take(SOLUTIONS).collect())
}

impl Pow {
    pub fn new(secret: Vec<u8>, difficulty: u32, requests_per_minute: u32) -> Pow {
        let table = || (0..SLOTS).map(|_| AtomicU64::new(0)).collect();
        Pow {
            secret,
            difficulty: difficulty.min(MAX_DIFFICULTY),
            requests_per_minute,
            spent: Mutex::new(HashMap::new()),
            usage: table(),
            attempts: table(),
        }
    }

    pub fn difficulty(&self) -> u32 {
        self.difficulty
    }

    fn hmac(&self, parts: &[&[u8]]) -> Hmac<Sha256> {
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.secret).expect("hmac key");
        parts.iter().for_each(|part| mac.update(part));
        mac
    }

    fn mac(&self, parts: &[&[u8]]) -> [u8; 32] {
        self.hmac(parts).finalize().into_bytes().into()
    }

    fn signed(&self, parts: &[&[u8]], tag: &[u8]) -> bool {
        self.hmac(parts).verify_truncated_left(tag).is_ok()
    }

    fn slot<'a>(table: &'a [AtomicU64], hash: &[u8]) -> &'a AtomicU64 {
        &table[u64::from_be_bytes(hash[..8].try_into().unwrap_or_default()) as usize
            % SLOTS]
    }

    pub fn attempt(&self, network: &[u8]) -> bool {
        let slot = Pow::slot(&self.attempts, &self.mac(&[b"slot", network]));
        within(slot, now() / 60, ATTEMPTS_PER_MINUTE)
    }

    pub fn challenge(&self) -> String {
        self.challenge_at(now())
    }

    fn challenge_at(&self, moment: u32) -> String {
        let nonce: [u8; 8] = random();
        let expires = (moment + CHALLENGE_SECONDS).to_be_bytes();
        let difficulty = [self.difficulty as u8];
        let mac = self.mac(&[b"challenge", &nonce, &expires, &difficulty]);
        hex(&[&nonce[..], &expires, &difficulty, &mac[..11]].concat())
    }

    pub fn redeem(
        &self,
        challenge: &str,
        counters: &[u32],
        client: &[u8],
    ) -> Option<String> {
        self.redeem_at(now(), challenge, counters, client)
    }

    fn redeem_at(
        &self,
        moment: u32,
        challenge: &str,
        counters: &[u32],
        client: &[u8],
    ) -> Option<String> {
        let bytes: [u8; CHALLENGE_BYTES] = unhex(challenge)?;
        let (nonce, expires, difficulty) = (&bytes[..8], &bytes[8..12], bytes[12]);
        let signed =
            self.signed(&[b"challenge", nonce, expires, &[difficulty]], &bytes[13..]);
        if !signed || expiry(expires) < moment {
            return None;
        }
        if counters.len() != SOLUTIONS || !distinct(counters) {
            return None;
        }
        self.spend(nonce.try_into().ok()?, expiry(expires), moment)?;
        let difficulty = u32::from(difficulty);
        if counters.iter().any(|&counter| work(&bytes, counter) < difficulty) {
            return None;
        }
        Some(self.issue_at(moment, Kind::Work, client))
    }

    fn spend(&self, nonce: [u8; 8], expires: u32, moment: u32) -> Option<()> {
        let mut spent = self.spent.lock().ok()?;
        if spent.len() >= MAX_PENDING {
            spent.retain(|_, expiry| *expiry >= moment);
        }
        if spent.len() >= MAX_PENDING {
            return None;
        }
        spent.insert(nonce, expires).is_none().then_some(())
    }

    pub fn issue(&self, kind: Kind, client: &[u8]) -> String {
        self.issue_at(now(), kind, client)
    }

    fn issue_at(&self, moment: u32, kind: Kind, client: &[u8]) -> String {
        let id: [u8; 8] = random();
        let expires = (moment + kind.seconds()).to_be_bytes();
        let mac = self.mac(&[b"token", &id, &expires, &[kind as u8], client]);
        hex(&[&id[..], &expires, &[kind as u8], &mac[..19]].concat())
    }

    pub fn check(&self, token: &str, client: &[u8]) -> Check {
        let Some(bytes) = unhex::<TOKEN_BYTES>(token) else {
            return Check::Invalid;
        };
        let (id, expires, kind) = (&bytes[..8], &bytes[8..12], bytes[12]);
        let signed = self.signed(&[b"token", id, expires, &[kind], client], &bytes[13..]);
        if !signed || expiry(expires) < now() {
            return Check::Invalid;
        }
        match within(Pow::slot(&self.usage, id), now() / 60, self.requests_per_minute) {
            true => Check::Valid,
            false => Check::Limited,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLIENT: &[u8] = b"203.0.113\0Firefox";

    fn pow(difficulty: u32) -> Pow {
        Pow::new(b"secret".to_vec(), difficulty, DEFAULT_REQUESTS_PER_MINUTE)
    }

    #[test]
    fn solved_challenge_yields_bound_token_once() {
        let pow = pow(2);
        let challenge = pow.challenge();
        let counters = solve(&challenge, pow.difficulty()).expect("solution");
        let token = pow.redeem(&challenge, &counters, CLIENT).expect("token");
        assert!(matches!(pow.check(&token, CLIENT), Check::Valid));
        assert!(matches!(pow.check(&token, b"198.51.100\0Firefox"), Check::Invalid));
        assert!(pow.redeem(&challenge, &counters, CLIENT).is_none());
        assert!(matches!(pow.check("00", CLIENT), Check::Invalid));
    }

    #[test]
    fn wrong_or_tampered_solutions_fail_and_burn_the_challenge() {
        let pow = pow(4);
        let challenge = pow.challenge();
        let counters = solve(&challenge, 4).expect("solution");
        let lowered = format!("{}{:02x}{}", &challenge[..24], 1, &challenge[26..]);
        let easy = solve(&lowered, 1).expect("solution");
        assert!(pow.redeem(&lowered, &easy, CLIENT).is_none());
        assert!(pow.redeem(&challenge, &[counters[0]; SOLUTIONS], CLIENT).is_none());
        assert!(pow.redeem(&challenge, &counters[1..], CLIENT).is_none());
        let other = Pow::new(b"other".to_vec(), 4, DEFAULT_REQUESTS_PER_MINUTE);
        assert!(other.redeem(&challenge, &counters, CLIENT).is_none());
        let bytes: [u8; CHALLENGE_BYTES] = unhex(&challenge).expect("challenge");
        let failing = (0..).find(|n| !counters.contains(n) && work(&bytes, *n) < 4);
        let mut wrong = counters.clone();
        wrong[0] = failing.expect("failing counter");
        assert!(pow.redeem(&challenge, &wrong, CLIENT).is_none());
        assert!(pow.redeem(&challenge, &counters, CLIENT).is_none());
    }

    #[test]
    fn expired_challenge_is_rejected() {
        let pow = pow(1);
        let challenge = pow.challenge_at(1_000);
        let counters = solve(&challenge, 1).expect("solution");
        let late = 1_000 + CHALLENGE_SECONDS + 1;
        assert!(pow.redeem_at(late, &challenge, &counters, CLIENT).is_none());
        let in_time = 1_000 + CHALLENGE_SECONDS;
        assert!(pow.redeem_at(in_time, &challenge, &counters, CLIENT).is_some());
    }

    #[test]
    fn issued_human_tokens_last_longer_and_expire() {
        let pow = pow(1);
        assert!(Kind::Human.seconds() > Kind::Work.seconds());
        assert!(matches!(
            pow.check(&pow.issue(Kind::Human, CLIENT), CLIENT),
            Check::Valid
        ));
        let expired =
            pow.issue_at(now() - Kind::Human.seconds() - 1, Kind::Human, CLIENT);
        assert!(matches!(pow.check(&expired, CLIENT), Check::Invalid));
    }

    #[test]
    fn rates_are_limited_per_minute() {
        let slot = AtomicU64::new(0);
        assert_eq!((0..40).filter(|_| within(&slot, 100, 30)).count(), 30);
        assert!(within(&slot, 101, 30));
        let pow = pow(1);
        assert_eq!((0..40).filter(|_| pow.attempt(b"203.0.113.9")).count(), 30);
        assert!(pow.attempt(b"198.51.100.1"));
    }
}
