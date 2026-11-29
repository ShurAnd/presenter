//! Авторизация агентов: одноразовый challenge и HMAC-SHA256 от секрета.
//!
//! Важно: challenge-response подтверждает знание секрета, но не шифрует
//! последующий трафик и не защищает от активного посредника. Первый этап —
//! лабораторный режим для доверенной локальной сети. Секрет на диске хранится
//! только в виде DPAPI-blob (см. `config.rs`).

use sha2::{Digest, Sha256};

/// Случайные байты из системного криптографического источника.
pub fn random_bytes(len: usize) -> Vec<u8> {
    let mut buf = vec![0u8; len];
    #[cfg(windows)]
    {
        use windows::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
        // Системный генератор Windows; при ошибке — отказ, а не предсказуемый fallback.
        if unsafe { BCryptGenRandom(None, &mut buf, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.is_err() {
            panic!("системный генератор случайных чисел недоступен");
        }
    }
    #[cfg(not(windows))]
    {
        // На не-Windows (CI) используем std-энтропию времени/адресов; сборка целевая Windows.
        use std::hash::{Hash, Hasher};
        use std::time::{SystemTime, UNIX_EPOCH};
        let mut seed = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        for b in &mut buf {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            seed.hash(&mut h);
            (&*buf as *const _ as usize).hash(&mut h);
            seed = h.finish() as u128;
            *b = (seed & 0xFF) as u8;
        }
    }
    buf
}

pub fn hex(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len() * 2);
    for b in data {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

pub fn from_hex(s: &str) -> Result<Vec<u8>, String> {
    if !s.len().is_multiple_of(2) {
        return Err("некорректный hex".into());
    }
    let mut out = Vec::with_capacity(s.len() / 2);
    let bytes = s.as_bytes();
    for chunk in bytes.chunks(2) {
        let part = std::str::from_utf8(chunk).map_err(|_| "некорректный hex")?;
        out.push(u8::from_str_radix(part, 16).map_err(|_| "некорректный hex")?);
    }
    Ok(out)
}

/// Секрет подключения/временный токен: 32 случайных байта в hex (256 бит).
pub fn generate_secret() -> String {
    hex(&random_bytes(32))
}

/// Постоянный AgentId: UUID v4 из системного генератора.
pub fn generate_agent_id() -> String {
    let mut b = random_bytes(16);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    format!(
        "{}-{}-{}-{}-{}",
        hex(&b[0..4]),
        hex(&b[4..6]),
        hex(&b[6..8]),
        hex(&b[8..10]),
        hex(&b[10..16])
    )
}

pub fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    const BLOCK: usize = 64;
    let mut k = [0u8; BLOCK];
    if key.len() > BLOCK {
        let d = Sha256::digest(key);
        k[..32].copy_from_slice(&d);
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; BLOCK];
    let mut opad = [0x5cu8; BLOCK];
    for i in 0..BLOCK {
        ipad[i] ^= k[i];
        opad[i] ^= k[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(message);
    let inner = inner.finalize();
    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner);
    let out = outer.finalize();
    let mut result = [0u8; 32];
    result.copy_from_slice(&out);
    result
}

/// Подтверждение привязано к протоколу, AgentId и одноразовому challenge.
pub fn proof(secret: &str, challenge_hex: &str, agent_id: &str, protocol_version: u32) -> String {
    let msg = format!("fleet|{protocol_version}|{agent_id}|{challenge_hex}");
    hex(&hmac_sha256(secret.as_bytes(), msg.as_bytes()))
}

/// Доказательство владения секретом для отмены конкретного pending-запроса.
pub fn cancel_proof(secret: &str, request_id: &str, agent_id: &str, protocol_version: u32) -> String {
    let msg = format!("fleet-cancel|{protocol_version}|{agent_id}|{request_id}");
    hex(&hmac_sha256(secret.as_bytes(), msg.as_bytes()))
}

/// Сравнение без утечки длины/позиции первого отличия.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn verify_proof(secret: &str, challenge_hex: &str, agent_id: &str, protocol_version: u32, got_hex: &str) -> bool {
    let Ok(got) = from_hex(got_hex) else { return false };
    let expect = proof(secret, challenge_hex, agent_id, protocol_version);
    let Ok(expect) = from_hex(&expect) else { return false };
    constant_time_eq(&expect, &got)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_matches_rfc4231_vector() {
        // RFC 4231, test case 2.
        let mac = hmac_sha256(b"Jefe", b"what do ya want for nothing?");
        assert_eq!(hex(&mac), "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843");
    }

    #[test]
    fn proof_verifies_and_rejects_changes() {
        let secret = "00112233445566778899aabbccddeeff";
        let p = proof(secret, "challenge", "agent-1", 1);
        assert!(verify_proof(secret, "challenge", "agent-1", 1, &p));
        assert!(!verify_proof(secret, "challenge2", "agent-1", 1, &p));
        assert!(!verify_proof(secret, "challenge", "agent-2", 1, &p));
        assert!(!verify_proof(secret, "challenge", "agent-1", 2, &p));
    }

    #[test]
    fn generated_ids_are_unique_and_uuid_like() {
        let a = generate_agent_id();
        let b = generate_agent_id();
        assert_ne!(a, b);
        assert_eq!(a.len(), 36);
        assert_eq!(a.as_bytes()[14], b'4');
    }
}
