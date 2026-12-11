//! Универсальный файл подключения `.fleet`: параметры Controller, публичный
//! сертификат и временное приглашение на первичную регистрацию.
//!
//! Файл не содержит AgentId конкретного планшета, приватного ключа Controller,
//! индивидуальных секретов агентов или исполняемых команд. Токен приглашения —
//! временный bearer-credential, поэтому файл считается чувствительным.

use crate::fleet::tls;
use crate::fleet::protocol::FLEET_PROTOCOL_VERSION;
use presentator_core::SecretProtector;
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine as _;
use serde::{Deserialize, Serialize};

pub const ENROLLMENT_FORMAT: &str = "presentator-fleet-enrollment";
/// 2 — `expires_at` может быть null (бессрочное приглашение). Файлы версии 1
/// с числовым сроком продолжают читаться.
pub const ENROLLMENT_FORMAT_VERSION: u32 = 2;
pub const MAX_ENROLLMENT_FILE_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct EnrollmentFile {
    pub format: String,
    pub format_version: u32,
    pub fleet_protocol_version: u32,
    pub controller: EnrollmentController,
    pub enrollment: EnrollmentInvite,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct EnrollmentController {
    pub id: String,
    pub name: String,
    pub address: String,
    pub port: u16,
    pub transport: String,
    pub certificate_der_base64: String,
    pub certificate_sha256: String,
    pub certificate_not_after: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct EnrollmentInvite {
    pub id: String,
    pub name: String,
    pub token: String,
    pub issued_at: u64,
    /// `None` — бессрочное приглашение.
    #[serde(default)]
    pub expires_at: Option<u64>,
    pub max_registrations: u32,
    pub require_approval: bool,
}

pub fn now_unix() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn token_hash(token: &str) -> String {
    use sha2::{Digest, Sha256};
    crate::fleet::auth::hex(&Sha256::digest(token.as_bytes()))
}

#[allow(clippy::too_many_arguments)]
pub fn build(
    controller_id: &str,
    controller_name: &str,
    address: &str,
    port: u16,
    certificate_der: &[u8],
    invite_id: &str,
    invite_name: &str,
    token: &str,
    issued_at: u64,
    expires_at: Option<u64>,
    max_registrations: u32,
    require_approval: bool,
) -> Result<EnrollmentFile, String> {
    let file = EnrollmentFile {
        format: ENROLLMENT_FORMAT.into(),
        format_version: ENROLLMENT_FORMAT_VERSION,
        fleet_protocol_version: FLEET_PROTOCOL_VERSION,
        controller: EnrollmentController {
            id: controller_id.into(),
            name: controller_name.into(),
            address: address.into(),
            port,
            transport: "wss".into(),
            certificate_der_base64: B64.encode(certificate_der),
            certificate_sha256: tls::fingerprint_hex(certificate_der),
            certificate_not_after: tls::certificate_not_after(certificate_der)?,
        },
        enrollment: EnrollmentInvite {
            id: invite_id.into(),
            name: invite_name.into(),
            token: token.into(),
            issued_at,
            expires_at,
            max_registrations,
            require_approval,
        },
    };
    validate(&file)?;
    Ok(file)
}

pub fn read(path: &std::path::Path) -> Result<EnrollmentFile, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("файл подключения недоступен: {e}"))?;
    if meta.len() as usize > MAX_ENROLLMENT_FILE_BYTES {
        return Err("файл подключения слишком большой (максимум 64 КБ)".into());
    }
    let bytes = std::fs::read(path).map_err(|e| format!("не удалось прочитать файл подключения: {e}"))?;
    parse(&bytes)
}

pub fn parse(bytes: &[u8]) -> Result<EnrollmentFile, String> {
    if bytes.len() > MAX_ENROLLMENT_FILE_BYTES {
        return Err("файл подключения слишком большой (максимум 64 КБ)".into());
    }
    let file: EnrollmentFile =
        serde_json::from_slice(bytes).map_err(|e| format!("повреждённый файл подключения: {e}"))?;
    validate(&file)?;
    Ok(file)
}

pub fn write(path: &std::path::Path, file: &EnrollmentFile) -> Result<(), String> {
    validate(file)?;
    let text = serde_json::to_string_pretty(file).map_err(|e| e.to_string())?;
    if text.len() > MAX_ENROLLMENT_FILE_BYTES {
        return Err("файл подключения слишком большой".into());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    crate::storage::config::write_atomic(path, &text).map_err(|e| e.to_string())
}

pub fn validate(file: &EnrollmentFile) -> Result<(), String> {
    if file.format != ENROLLMENT_FORMAT {
        return Err("это не файл подключения Presentator".into());
    }
    if !(1..=ENROLLMENT_FORMAT_VERSION).contains(&file.format_version) {
        return Err(format!("несовместимая версия формата файла: {}", file.format_version));
    }
    // Версия формата и версия сетевого протокола независимы. Файл этапа 2
    // (формат 1, протокол 3) содержит те же параметры подключения и допустим;
    // Agent всё равно установит текущий сетевой протокол. Неизвестные будущие
    // сочетания не принимаются.
    let compatible = matches!(
        (file.format_version, file.fleet_protocol_version),
        (1, 3) | (2, FLEET_PROTOCOL_VERSION)
    );
    if !compatible {
        return Err(format!(
            "несовместимая версия Fleet-протокола: {} для формата {} (поддерживаются 3/1 и {}/2)",
            file.fleet_protocol_version, file.format_version, FLEET_PROTOCOL_VERSION
        ));
    }
    if file.controller.id.trim().is_empty() || file.controller.id.len() > 128 {
        return Err("некорректный ControllerId".into());
    }
    if file.controller.name.trim().is_empty() || file.controller.name.len() > 128 {
        return Err("некорректное имя Controller".into());
    }
    if file.controller.transport != "wss" {
        return Err("поддерживается только защищённый транспорт wss".into());
    }
    validate_address(&file.controller.address)?;
    if file.controller.port == 0 {
        return Err("некорректный порт Controller".into());
    }
    let cert = B64
        .decode(file.controller.certificate_der_base64.as_bytes())
        .map_err(|_| "повреждён публичный сертификат Controller".to_string())?;
    if cert.len() < 64 || cert.len() > 16 * 1024 {
        return Err("некорректный размер сертификата Controller".into());
    }
    if file.controller.certificate_sha256.len() != 64
        || !file.controller.certificate_sha256.chars().all(|c| c.is_ascii_hexdigit())
    {
        return Err("некорректный SHA-256 fingerprint".into());
    }
    let actual = tls::fingerprint_hex(&cert);
    if !actual.eq_ignore_ascii_case(&file.controller.certificate_sha256) {
        return Err("fingerprint не совпадает с сертификатом Controller".into());
    }
    if !tls::certificate_is_current(&cert)? {
        return Err("сертификат Controller просрочен или ещё не вступил в силу".into());
    }
    if file.enrollment.id.trim().is_empty() || file.enrollment.id.len() > 128 {
        return Err("некорректный EnrollmentId".into());
    }
    if file.enrollment.name.trim().is_empty() || file.enrollment.name.len() > 128 {
        return Err("некорректное название приглашения".into());
    }
    if file.enrollment.token.len() < 32 || file.enrollment.token.len() > 256 {
        return Err("некорректный ключ регистрации".into());
    }
    if !file.enrollment.token.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err("ключ регистрации содержит недопустимые символы".into());
    }
    if file.enrollment.max_registrations == 0 || file.enrollment.max_registrations > 10_000 {
        return Err("некорректный лимит регистраций".into());
    }
    if let Some(expires_at) = file.enrollment.expires_at {
        if expires_at <= file.enrollment.issued_at {
            return Err("некорректный срок действия приглашения".into());
        }
        if expires_at.saturating_sub(file.enrollment.issued_at) > 365 * 24 * 3600 {
            return Err("срок действия приглашения слишком велик".into());
        }
    }
    Ok(())
}

pub fn validate_address(address: &str) -> Result<(), String> {
    let a = address.trim();
    if a.is_empty() || a.len() > 253 {
        return Err("некорректный адрес Controller".into());
    }
    if a == "0.0.0.0" || a == "::" || a == "[::]" {
        return Err("адрес 0.0.0.0/:: не является адресом для подключения планшетов".into());
    }
    if a.contains("://") || a.contains('/') || a.contains('\\') || a.chars().any(|c| c.is_whitespace()) {
        return Err("адрес должен быть IP или именем хоста без схемы и пути".into());
    }
    if !a.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']' | '_')) {
        return Err("адрес содержит недопустимые символы".into());
    }
    Ok(())
}

pub fn is_loopback_address(address: &str) -> bool {
    let a = address.trim().trim_matches(['[', ']']);
    a == "localhost" || a.starts_with("127.") || a == "::1"
}

/// Применить проверенный файл к настройкам Agent. Функция не выполняет
/// сетевых операций и не меняет AgentId. Временный токен сохраняется только
/// как DPAPI-blob; при смене Controller старое индивидуальное доверие стирается.
pub fn apply_to_agent_settings(
    settings: &mut super::config::AgentSettings,
    file: &EnrollmentFile,
    secrets: &dyn SecretProtector,
) -> Result<(), String> {
    validate(file)?;
    // Все изменения готовятся в копии: ошибка DPAPI/импорта не должна менять
    // рабочую конфигурацию Agent.
    let mut next = settings.clone();
    if !next.controller_id.is_empty() && next.controller_id != file.controller.id {
        next.agent_secret_blob = None;
        next.enrollment_token_blob = None;
        next.enrollment_id.clear();
        next.enrollment_expires_at = None;
        next.trusted = false;
    }
    next.server = file.controller.address.clone();
    next.port = file.controller.port;
    next.controller_id = file.controller.id.clone();
    next.controller_name = file.controller.name.clone();
    next.certificate_der_base64 = Some(file.controller.certificate_der_base64.clone());
    next.certificate_sha256 = file.controller.certificate_sha256.clone();
    next.certificate_not_after = file.controller.certificate_not_after.clone();
    next.enrollment_id = file.enrollment.id.clone();
    next.enrollment_expires_at = file.enrollment.expires_at;
    next.enrollment_require_approval = file.enrollment.require_approval;
    next.enrollment_token_blob = Some(secrets.protect(&file.enrollment.token)?);
    next.secret_blob = None;
    if next.agent_secret_blob.is_none() {
        let secret = crate::fleet::auth::generate_secret();
        next.agent_secret_blob = Some(secrets.protect(&secret)?);
    }
    if next.name.trim().is_empty() {
        next.name = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Агент".into());
    }
    *settings = next;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fleet::tls;

    fn sample() -> EnrollmentFile {
        let id = tls::generate("Test Controller", 0).unwrap();
        build(
            &id.info.controller_id,
            "Test Controller",
            "192.0.2.10",
            15900,
            &id.info.certificate_der,
            "invite-1",
            "Приглашение",
            &"a".repeat(64),
            now_unix(),
            Some(now_unix() + 3600),
            10,
            true,
        )
        .unwrap()
    }

    #[test]
    fn roundtrip_and_no_private_material() {
        let f = sample();
        let text = serde_json::to_string(&f).unwrap();
        let back = parse(text.as_bytes()).unwrap();
        assert_eq!(f, back);
        assert!(!text.contains("private_key"));
        assert!(!text.contains("agent_id"));
        assert!(!text.contains("secret_blob"));
    }

    #[test]
    fn bad_format_version_and_fingerprint_are_rejected() {
        let mut f = sample();
        f.format_version = 99;
        assert!(validate(&f).is_err());
        let mut f = sample();
        f.controller.certificate_sha256 = "0".repeat(64);
        assert!(validate(&f).is_err());
        let mut f = sample();
        f.controller.transport = "ws".into();
        assert!(validate(&f).is_err());
    }

    #[test]
    fn bad_address_port_and_token_are_rejected() {
        for bad in ["", "0.0.0.0", "https://host", "host/path", "host name"] {
            assert!(validate_address(bad).is_err(), "{bad}");
        }
        let mut f = sample();
        f.controller.port = 0;
        assert!(validate(&f).is_err());
        let mut f = sample();
        f.enrollment.token = "short".into();
        assert!(validate(&f).is_err());
    }

    #[test]
    fn applying_file_preserves_agent_id_and_stores_only_dpapi_token() {
        let f = sample();
        let mut settings = crate::fleet::config::AgentSettings {
            agent_id: "own-agent-id".into(),
            name: "Планшет".into(),
            ..Default::default()
        };
        apply_to_agent_settings(&mut settings, &f, &presentator_platform_windows::DpapiSecretProtector).unwrap();
        assert_eq!(settings.agent_id, "own-agent-id");
        assert_eq!(settings.controller_id, f.controller.id);
        assert_eq!(settings.server, "192.0.2.10");
        assert!(settings.enrollment_token(&presentator_platform_windows::DpapiSecretProtector).is_some());
        assert!(settings.agent_secret(&presentator_platform_windows::DpapiSecretProtector).is_some());
        assert!(settings.enrollment_token_blob.as_deref().is_some_and(|b| !b.contains(&f.enrollment.token)));
        let secret_before = settings.agent_secret_blob.clone();
        let mut other = f.clone();
        other.controller.id = "other-controller".into();
        apply_to_agent_settings(&mut settings, &other, &presentator_platform_windows::DpapiSecretProtector).unwrap();
        assert_ne!(settings.agent_secret_blob, secret_before, "доверие старого Controller не переносится");
        assert_eq!(settings.agent_id, "own-agent-id");
    }

    #[test]
    fn same_controller_new_certificate_preserves_individual_trust() {
        let f = sample();
        let mut settings = crate::fleet::config::AgentSettings::default();
        apply_to_agent_settings(&mut settings, &f, &presentator_platform_windows::DpapiSecretProtector).unwrap();
        settings.trusted = true;
        let secret = settings.agent_secret_blob.clone();
        let other = tls::generate("Same Controller New Cert", 0).unwrap();
        let mut updated = f.clone();
        updated.controller.certificate_der_base64 = {
            use base64::Engine as _;
            base64::engine::general_purpose::STANDARD.encode(&other.info.certificate_der)
        };
        updated.controller.certificate_sha256 = other.info.fingerprint.clone();
        updated.controller.certificate_not_after = other.info.not_after.clone();
        // ControllerId прежний: это замена сертификата, а не другой Controller.
        apply_to_agent_settings(&mut settings, &updated, &presentator_platform_windows::DpapiSecretProtector).unwrap();
        assert_eq!(settings.agent_secret_blob, secret, "индивидуальный секрет сохранён");
        assert!(settings.trusted, "доверие не уничтожено");
        assert_eq!(settings.certificate_sha256, other.info.fingerprint);
    }

    #[test]
    fn indefinite_invite_uses_null_and_reads_v1_numeric_expiry() {
        let mut f = sample();
        f.enrollment.expires_at = None;
        let text = serde_json::to_string(&f).unwrap();
        assert!(text.contains("\"expires_at\":null"));
        assert_eq!(parse(text.as_bytes()).unwrap(), f);
        let mut old = f.clone();
        old.format_version = 1;
        old.fleet_protocol_version = 3;
        old.enrollment.expires_at = Some(now_unix() + 3600);
        let text = serde_json::to_string(&old).unwrap();
        assert_eq!(parse(text.as_bytes()).unwrap().enrollment.expires_at, old.enrollment.expires_at);
        // Формат 1 с текущим протоколом не является известной совместимой парой.
        let mut mixed = old.clone();
        mixed.fleet_protocol_version = 4;
        assert!(parse(serde_json::to_string(&mixed).unwrap().as_bytes()).is_err());
        // Некорректный срок всё ещё отклоняется.
        let mut bad = f.clone();
        bad.enrollment.issued_at = 100;
        bad.enrollment.expires_at = Some(100);
        assert!(validate(&bad).is_err());
    }

    #[test]
    fn failed_apply_does_not_change_working_settings() {
        let mut settings = crate::fleet::config::AgentSettings {
            server: "old.example".into(),
            port: 15000,
            agent_id: "stable-agent".into(),
            controller_id: "old-controller".into(),
            ..Default::default()
        };
        let mut bad = sample();
        bad.controller.transport = "ws".into();
        assert!(apply_to_agent_settings(&mut settings, &bad, &presentator_platform_windows::DpapiSecretProtector).is_err());
        assert_eq!(settings.server, "old.example");
        assert_eq!(settings.port, 15000);
        assert_eq!(settings.controller_id, "old-controller");
        assert_eq!(settings.agent_id, "stable-agent");
        assert!(settings.enrollment_token_blob.is_none());
    }

    #[test]
    fn oversized_file_is_rejected() {
        assert!(parse(&vec![b'x'; MAX_ENROLLMENT_FILE_BYTES + 1]).is_err());
    }
}
