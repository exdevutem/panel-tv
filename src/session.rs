use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use hmac::{Hmac, Mac};
use sha2::Sha256;

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    pub email: String,
}

/// `payload.firma`, ambos en base64url; firma = HMAC-SHA256(secret, payload).
pub fn sign_payload(payload: &str, secret: &str) -> String {
    let p = B64.encode(payload);
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).expect("hmac acepta cualquier largo");
    mac.update(p.as_bytes());
    format!("{p}.{}", B64.encode(mac.finalize().into_bytes()))
}

pub fn verify_payload(token: &str, secret: &str) -> Option<String> {
    let (p, sig) = token.split_once('.')?;
    let sig = B64.decode(sig).ok()?;
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).ok()?;
    mac.update(p.as_bytes());
    mac.verify_slice(&sig).ok()?;
    String::from_utf8(B64.decode(p).ok()?).ok()
}

impl Session {
    /// `expires` en segundos Unix.
    pub fn sign(email: &str, secret: &str, expires: i64) -> String {
        sign_payload(&format!("{email}|{expires}"), secret)
    }

    pub fn verify(token: &str, secret: &str, now: i64) -> Option<Session> {
        let payload = verify_payload(token, secret)?;
        let (email, exp) = payload.rsplit_once('|')?;
        (exp.parse::<i64>().ok()? > now).then(|| Session { email: email.to_string() })
    }
}
