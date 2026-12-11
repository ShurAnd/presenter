//! TLS-идентичность Controller и certificate pinning для Agent.
//!
//! Controller хранит постоянный самоподписанный сертификат и приватный ключ
//! (ключ — только DPAPI-blob). Agent доверяет конкретному публичному сертификату
//! из файла подключения: проверяются точный DER, SHA-256 fingerprint, срок
//! действия и подписи TLS handshake. Незашифрованный WS не поддерживается.

use crate::auth;
use presentator_diagnostics::jlog;
use presentator_core::SecretProtector;
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine as _;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, Error as TlsError, ServerConfig, SignatureScheme};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;
#[cfg(test)]
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

pub const IDENTITY_FORMAT: &str = "presentator-fleet-controller-identity";
pub const IDENTITY_FORMAT_VERSION: u32 = 1;
/// «Бессрочный» сертификат: максимально отдалённая дата, которую корректно
/// разбирают rcgen, rustls и x509-parser. Проверка notAfter не отключается.
const INDEFINITE_NOT_AFTER: (i32, u8, u8) = (9999, 12, 31);

fn install_provider() {
    static ONCE: OnceLock<()> = OnceLock::new();
    ONCE.get_or_init(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

/// Публичная часть идентичности Controller. Без приватного ключа.
#[derive(Clone, Debug)]
pub struct IdentityInfo {
    pub controller_id: String,
    pub certificate_der: Vec<u8>,
    pub fingerprint: String,
    pub not_after: String,
    /// Сертификат создан как «бессрочный» (notAfter = 9999-12-31).
    pub indefinite: bool,
}

impl IdentityInfo {
    /// Для основного интерфейса: не показывать техническую дату 9999 года.
    pub fn validity_label(&self) -> String {
        if self.indefinite {
            "Сертификат: бессрочный".into()
        } else {
            format!("Сертификат действителен до: {}", format_not_after(&self.not_after))
        }
    }
}

/// RFC 2822 (`Jan  1 00:00:00 2036 +0000`) → `01.01.2036` для обычного UI.
pub fn format_not_after(value: &str) -> String {
    let parts: Vec<&str> = value.split_whitespace().collect();
    if parts.len() < 4 {
        return value.to_string();
    }
    let month = match parts[0].to_ascii_lowercase().as_str() {
        "jan" => "01",
        "feb" => "02",
        "mar" => "03",
        "apr" => "04",
        "may" => "05",
        "jun" => "06",
        "jul" => "07",
        "aug" => "08",
        "sep" => "09",
        "oct" => "10",
        "nov" => "11",
        "dec" => "12",
        _ => return value.to_string(),
    };
    let day = parts[1].parse::<u8>().unwrap_or(0);
    format!("{day:02}.{month}.{}", parts[3])
}

/// Постоянная идентичность Controller. Приватный ключ живёт только в памяти
/// после расшифровки DPAPI и никогда не попадает в файл подключения.
#[derive(Clone)]
pub struct ControllerIdentity {
    pub info: IdentityInfo,
    key_der: Vec<u8>,
}

impl std::fmt::Debug for ControllerIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ControllerIdentity")
            .field("controller_id", &self.info.controller_id)
            .field("fingerprint", &self.info.fingerprint)
            .field("not_after", &self.info.not_after)
            .field("indefinite", &self.info.indefinite)
            .finish_non_exhaustive()
    }
}

#[derive(Serialize, Deserialize)]
struct IdentityFile {
    format: String,
    format_version: u32,
    controller_id: String,
    certificate_der_base64: String,
    private_key_blob: String,
    not_after: String,
    #[serde(default)]
    indefinite: bool,
}

pub fn fingerprint_hex(der: &[u8]) -> String {
    auth::hex(&Sha256::digest(der))
}

pub fn certificate_not_after(der: &[u8]) -> Result<String, String> {
    let (_, cert) = x509_parser::parse_x509_certificate(der).map_err(|_| "некорректный сертификат".to_string())?;
    Ok(cert.validity().not_after.to_rfc2822().unwrap_or_else(|_| "неизвестно".into()))
}

/// Проверить, что текущее время внутри срока действия сертификата.
pub fn certificate_is_current(der: &[u8]) -> Result<bool, String> {
    let (_, cert) = x509_parser::parse_x509_certificate(der).map_err(|_| "некорректный сертификат".to_string())?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    Ok(cert.validity().is_valid_at(x509_parser::time::ASN1Time::from_timestamp(now).map_err(|e| e.to_string())?))
}

/// Сколько дней осталось до notAfter (отрицательное значение — просрочен).
pub fn certificate_days_left(der: &[u8]) -> Option<i64> {
    let (_, cert) = x509_parser::parse_x509_certificate(der).ok()?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
    Some((cert.validity().not_after.timestamp() - now) / 86_400)
}

/// Загрузить идентичность или создать её один раз. Повреждённая идентичность —
/// ошибка: скрытая замена ключа запрещена.
pub fn load_or_create(
    path: &Path,
    display_name: &str,
    validity_years: u32,
    secrets: &dyn SecretProtector,
) -> Result<ControllerIdentity, String> {
    if path.exists() {
        return load(path, secrets);
    }
    let identity = generate(display_name, validity_years)?;
    save(path, &identity, secrets)?;
    jlog!("[FleetTLS] Создана постоянная идентичность Controller {}", identity.info.controller_id);
    Ok(identity)
}

pub fn load(path: &Path, secrets: &dyn SecretProtector) -> Result<ControllerIdentity, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("идентичность Controller недоступна: {e}. Восстановление только явным действием"))?;
    let file: IdentityFile = serde_json::from_str(&text)
        .map_err(|e| format!("идентичность Controller повреждена: {e}. Новый сертификат не создаётся автоматически"))?;
    if file.format != IDENTITY_FORMAT || file.format_version != IDENTITY_FORMAT_VERSION {
        return Err("неизвестный формат идентичности Controller".into());
    }
    let cert_der = B64
        .decode(file.certificate_der_base64.as_bytes())
        .map_err(|_| "сертификат идентичности повреждён".to_string())?;
    let key_b64 = secrets.unprotect(&file.private_key_blob)
        .map_err(|e| format!("приватный ключ Controller не расшифрован: {e}"))?;
    let key_der = B64.decode(key_b64.as_bytes()).map_err(|_| "приватный ключ повреждён".to_string())?;
    let not_after = certificate_not_after(&cert_der)?;
    let info = IdentityInfo {
        controller_id: file.controller_id,
        fingerprint: fingerprint_hex(&cert_der),
        certificate_der: cert_der,
        not_after,
        indefinite: file.indefinite,
    };
    let identity = ControllerIdentity { info, key_der };
    // Проверка соответствия ключа и сертификата штатным rustls.
    identity.server_config().map_err(|e| format!("идентичность Controller не согласована: {e}"))?;
    Ok(identity)
}

pub fn generate(display_name: &str, validity_years: u32) -> Result<ControllerIdentity, String> {
    generate_inner(display_name, validity_years, None)
}

/// Новый сертификат с тем же ControllerId: реестр доверия остаётся
/// согласованным, но агентам всё равно нужен новый файл с новым сертификатом.
pub fn regenerate(identity: &ControllerIdentity, display_name: &str, validity_years: u32) -> Result<ControllerIdentity, String> {
    generate_inner(display_name, validity_years, Some(identity.info.controller_id.clone()))
}

fn generate_inner(
    display_name: &str,
    validity_years: u32,
    controller_id: Option<String>,
) -> Result<ControllerIdentity, String> {
    install_provider();
    let key = rcgen::KeyPair::generate().map_err(|e| e.to_string())?;
    let mut params = rcgen::CertificateParams::new(vec!["presentator-controller".into()]).map_err(|e| e.to_string())?;
    params.distinguished_name.push(rcgen::DnType::CommonName, display_name);
    params.is_ca = rcgen::IsCa::NoCa;
    params.key_usages = vec![rcgen::KeyUsagePurpose::DigitalSignature, rcgen::KeyUsagePurpose::KeyEncipherment];
    params.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];
    let now = time::OffsetDateTime::now_utc();
    params.not_before = now - time::Duration::days(1);
    let indefinite = validity_years == 0;
    params.not_after = if indefinite {
        rcgen::date_time_ymd(INDEFINITE_NOT_AFTER.0, INDEFINITE_NOT_AFTER.1, INDEFINITE_NOT_AFTER.2)
    } else {
        // Срок отсчитывается от фактической даты генерации, а не от
        // фиксированного календарного года.
        now + time::Duration::days(365 * i64::from(validity_years.clamp(1, 10)))
    };
    let cert = params.self_signed(&key).map_err(|e| e.to_string())?;
    let cert_der = cert.der().to_vec();
    let key_der = key.serialize_der();
    let info = IdentityInfo {
        controller_id: controller_id.unwrap_or_else(auth::generate_agent_id),
        fingerprint: fingerprint_hex(&cert_der),
        not_after: certificate_not_after(&cert_der)?,
        certificate_der: cert_der,
        indefinite,
    };
    Ok(ControllerIdentity { info, key_der })
}

pub fn save(
    path: &Path,
    identity: &ControllerIdentity,
    secrets: &dyn SecretProtector,
) -> Result<(), String> {
    let key_blob = secrets.protect(&B64.encode(&identity.key_der))?;
    let file = IdentityFile {
        format: IDENTITY_FORMAT.into(),
        format_version: IDENTITY_FORMAT_VERSION,
        controller_id: identity.info.controller_id.clone(),
        certificate_der_base64: B64.encode(&identity.info.certificate_der),
        private_key_blob: key_blob,
        not_after: identity.info.not_after.clone(),
        indefinite: identity.info.indefinite,
    };
    let text = serde_json::to_string_pretty(&file).map_err(|e| e.to_string())?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    presentator_storage::config::write_atomic(path, &text).map_err(|e| e.to_string())
}

impl ControllerIdentity {
    pub fn server_config(&self) -> Result<Arc<ServerConfig>, String> {
        install_provider();
        let certs = vec![CertificateDer::from(self.info.certificate_der.clone())];
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(self.key_der.clone()));
        let config = ServerConfig::builder()
            .with_no_client_auth()
            .with_single_cert(certs, key)
            .map_err(|e| e.to_string())?;
        Ok(Arc::new(config))
    }
}

pub fn client_config(certificate_der: &[u8], expected_fingerprint: &str) -> Result<Arc<ClientConfig>, String> {
    install_provider();
    let actual = fingerprint_hex(certificate_der);
    if !actual.eq_ignore_ascii_case(expected_fingerprint) {
        return Err("fingerprint не совпадает с сертификатом".into());
    }
    let verifier = Arc::new(PinnedVerifier {
        cert: CertificateDer::from(certificate_der.to_vec()),
        fingerprint: actual,
    });
    let config = ClientConfig::builder()
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    Ok(Arc::new(config))
}

pub fn server_name() -> ServerName<'static> {
    ServerName::try_from("presentator-controller").expect("статическое TLS-имя")
}

#[derive(Debug)]
struct PinnedVerifier {
    cert: CertificateDer<'static>,
    fingerprint: String,
}

impl ServerCertVerifier for PinnedVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, TlsError> {
        if end_entity.as_ref() != self.cert.as_ref() {
            return Err(TlsError::InvalidCertificate(rustls::CertificateError::ApplicationVerificationFailure));
        }
        if fingerprint_hex(end_entity.as_ref()) != self.fingerprint {
            return Err(TlsError::InvalidCertificate(rustls::CertificateError::ApplicationVerificationFailure));
        }
        let (_, cert) = x509_parser::parse_x509_certificate(end_entity.as_ref())
            .map_err(|_| TlsError::InvalidCertificate(rustls::CertificateError::BadEncoding))?;
        let now = now.as_secs() as i64;
        if now < cert.validity().not_before.timestamp() || now > cert.validity().not_after.timestamp() {
            return Err(TlsError::InvalidCertificate(rustls::CertificateError::Expired));
        }
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &rustls::crypto::ring::default_provider().signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &rustls::crypto::ring::default_provider().signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("presentator_tls_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn identity_is_persistent_and_cert_is_valid() {
        let dir = temp("persist");
        let path = dir.join("identity.json");
        let a = load_or_create(&path, "Controller", 0, &presentator_platform_windows::DpapiSecretProtector).unwrap();
        let b = load_or_create(&path, "Controller", 0, &presentator_platform_windows::DpapiSecretProtector).unwrap();
        assert_eq!(a.info.controller_id, b.info.controller_id);
        assert_eq!(a.info.fingerprint, b.info.fingerprint);
        assert_eq!(a.info.certificate_der, b.info.certificate_der);
        assert!(certificate_is_current(&a.info.certificate_der).unwrap());
        assert!(a.server_config().is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn damaged_identity_is_not_silently_recreated() {
        let dir = temp("damaged");
        let path = dir.join("identity.json");
        std::fs::write(&path, r#"{"format":"bad"}"#).unwrap();
        assert!(load_or_create(&path, "Controller", 0, &presentator_platform_windows::DpapiSecretProtector).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), r#"{"format":"bad"}"#);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn profiles_get_independent_identities() {
        let dir = temp("independent");
        let a = load_or_create(&dir.join("a.json"), "A", 0, &presentator_platform_windows::DpapiSecretProtector).unwrap();
        let b = load_or_create(&dir.join("b.json"), "B", 0, &presentator_platform_windows::DpapiSecretProtector).unwrap();
        assert_ne!(a.info.controller_id, b.info.controller_id);
        assert_ne!(a.info.fingerprint, b.info.fingerprint);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn client_config_rejects_wrong_fingerprint() {
        let id = generate("Test", 0).unwrap();
        assert!(client_config(&id.info.certificate_der, &"0".repeat(64)).is_err());
        assert!(client_config(&id.info.certificate_der, &id.info.fingerprint).is_ok());
    }

    #[test]
    fn certificate_display_date_is_human_readable() {
        assert_eq!(format_not_after("Jan  1 00:00:00 2036 +0000"), "01.01.2036");
        assert_eq!(format_not_after("Dec 31 00:00:00 9999 +0000"), "31.12.9999");
    }

    #[test]
    fn default_identity_is_indefinite_and_limited_periods_are_relative() {
        let id = generate("Default", 0).unwrap();
        assert!(id.info.indefinite);
        assert!(id.info.not_after.contains("9999"));
        assert!(certificate_is_current(&id.info.certificate_der).unwrap());
        assert!(id.server_config().is_ok());
        for years in [1u32, 5, 10] {
            let limited = generate("Limited", years).unwrap();
            assert!(!limited.info.indefinite);
            let days = certificate_days_left(&limited.info.certificate_der).unwrap();
            assert!(days >= 364 * i64::from(years), "срок {years} лет: {days} дней");
            assert!(days <= 367 * i64::from(years));
        }
        let again = regenerate(&id, "Default", 0).unwrap();
        assert_eq!(again.info.controller_id, id.info.controller_id);
        assert!(again.info.indefinite);
        assert_ne!(again.info.fingerprint, id.info.fingerprint);
    }

    #[test]
    fn failed_identity_save_keeps_existing_file() {
        let dir = temp("savefail");
        let path = dir.join("identity.json");
        let good = generate("Good", 0).unwrap();
        save(&path, &good, &presentator_platform_windows::DpapiSecretProtector).unwrap();
        let before = std::fs::read(&path).unwrap();
        let blocker = dir.join("blocked");
        std::fs::write(&blocker, b"not a directory").unwrap();
        let other = generate("Other", 1).unwrap();
        assert!(save(&blocker.join("identity.json"), &other, &presentator_platform_windows::DpapiSecretProtector).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert!(load(&path, &presentator_platform_windows::DpapiSecretProtector).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pinning_verifier_rejects_expired_and_not_yet_valid_certificates() {
        let now = UnixTime::since_unix_epoch(std::time::Duration::from_secs(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs(),
        ));
        for (nb, na, label) in [
            ((2020, 1, 1), (2021, 1, 1), "expired"),
            ((2030, 1, 1), (2031, 1, 1), "not yet valid"),
        ] {
            let key = rcgen::KeyPair::generate().unwrap();
            let mut params = rcgen::CertificateParams::new(vec![format!("{label}.test")]).unwrap();
            params.not_before = rcgen::date_time_ymd(nb.0, nb.1, nb.2);
            params.not_after = rcgen::date_time_ymd(na.0, na.1, na.2);
            let cert = params.self_signed(&key).unwrap();
            let der = cert.der().to_vec();
            assert!(!certificate_is_current(&der).unwrap(), "{label}");
            let verifier = PinnedVerifier {
                cert: CertificateDer::from(der.clone()),
                fingerprint: fingerprint_hex(&der),
            };
            let res = verifier.verify_server_cert(
                &CertificateDer::from(der),
                &[],
                &server_name(),
                &[],
                now,
            );
            assert!(res.is_err(), "pinned verifier должен отклонить {label} сертификат");
        }
    }
}
