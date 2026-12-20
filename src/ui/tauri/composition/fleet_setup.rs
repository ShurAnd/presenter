use std::collections::BTreeSet;
use std::net::Ipv4Addr;
use std::sync::{Arc, MutexGuard};

use presentator_api::fleet_setup::*;
use presentator_fleet::config::FleetSection;
use presentator_fleet::tls::ControllerIdentity;
use presentator_fleet::trust::SecurityStore;

use super::*;

#[derive(Clone)]
pub(super) struct FleetSetupState {
    advertised_address: String,
    controller_name: String,
    invitation_name: String,
    expiry_hours: Option<u64>,
    max_registrations: u32,
    identity: Option<ControllerIdentity>,
    security: Option<Arc<SecurityStore>>,
    message: Option<String>,
}

impl Default for FleetSetupState {
    fn default() -> Self {
        Self {
            advertised_address: crate::fleet::default_export_address(crate::storage::profile::is_lab()),
            controller_name: "Presentator Controller".into(),
            invitation_name: "Регистрация устройств".into(),
            expiry_hours: Some(24),
            max_registrations: 100,
            identity: None,
            security: None,
            message: None,
        }
    }
}

impl WorkflowAdapter {
    pub(super) fn setup_state(&self) -> MutexGuard<'_, FleetSetupState> {
        self.setup.lock().unwrap_or_else(|error| error.into_inner())
    }

    fn setup_error(code: ApiErrorCode, message: impl Into<String>) -> ApiError {
        ApiError::new(code, message.into())
    }

    pub(super) fn security_context(&self) -> ApiResult<(ControllerIdentity, Arc<SecurityStore>)> {
        let cached = {
            let state = self.setup_state();
            (state.identity.clone(), state.security.clone())
        };
        if let (Some(identity), Some(security)) = cached {
            return Ok((identity, security));
        }
        let identity = crate::fleet::tls::load(
            &crate::fleet::identity_file(),
            &presentator_platform_windows::DpapiSecretProtector,
        )
        .map_err(|error| Self::setup_error(ApiErrorCode::NotReady, error))?;
        let security = SecurityStore::load(
            &crate::fleet::trust_file(),
            &identity.info.controller_id,
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        )
        .map_err(|error| Self::setup_error(ApiErrorCode::NotReady, error))?;
        let mut state = self.setup_state();
        state.identity = Some(identity.clone());
        state.security = Some(security.clone());
        Ok((identity, security))
    }

    pub(super) fn remember_fleet_security(
        &self,
        identity: &ControllerIdentity,
        security: &Arc<SecurityStore>,
    ) {
        let mut state = self.setup_state();
        state.identity = Some(identity.clone());
        state.security = Some(security.clone());
    }

    pub(super) fn fleet_setup_snapshot(&self) -> ApiResult<FleetSetupSnapshot> {
        let runtime = self.handle.snapshot();
        let cfg = crate::fleet::config::load_from(&crate::fleet::settings_path());
        let state = self.setup_state().clone();
        let mut certificate = None;
        let mut identity_error = None;
        let mut invites = Vec::new();
        let mut pending = Vec::new();
        let mut trusted = Vec::new();
        if state.identity.is_some() || crate::fleet::identity_file().exists() {
            match self.security_context() {
                Ok((identity, security)) => {
                    certificate = Some(FleetCertificateDto {
                        controller_id: identity.info.controller_id.clone(),
                        fingerprint: identity.info.fingerprint.clone(),
                        not_after: identity.info.not_after.clone(),
                        indefinite: identity.info.indefinite,
                        days_left: crate::fleet::tls::certificate_days_left(&identity.info.certificate_der),
                    });
                    invites = security.invites().into_iter().map(|invite| {
                        let state = security.invite_state(&invite).label().to_string();
                        FleetInviteDto {
                            id: invite.id,
                            name: invite.name,
                            issued_at: invite.issued_at,
                            expires_at: invite.expires_at,
                            max_registrations: invite.max_registrations,
                            used: invite.used,
                            pending: invite.pending,
                            require_approval: invite.require_approval,
                            state,
                        }
                    }).collect();
                    pending = security.pending().into_iter().map(|device| FleetPendingDeviceDto {
                        request_id: device.request_id,
                        code: device.code,
                        agent_id: device.agent_id,
                        name: device.name,
                        invite_name: device.invite_name,
                        expires_at: device.expires_at,
                    }).collect();
                    trusted = security.trusted().into_iter().map(|device| {
                        let online = runtime.fleet.registry.get(&device.agent_id).is_some_and(|record| {
                            record.state == presentator_fleet::registry::AgentConnectionState::Online
                        });
                        FleetTrustedDeviceDto {
                            agent_id: device.agent_id,
                            name: device.name,
                            online,
                            blocked: device.blocked,
                            operator_disconnected: device.operator_disconnected,
                        }
                    }).collect();
                }
                Err(error) => identity_error = Some(error.message),
            }
        }
        let connected_agents = runtime.fleet.registry.agents().iter().filter(|agent| {
            agent.state == presentator_fleet::registry::AgentConnectionState::Online
        }).count();
        Ok(FleetSetupSnapshot {
            server_running: runtime.fleet.server_running,
            server_address: runtime.fleet.server_address.clone(),
            server_error: runtime.fleet.server_error.clone(),
            listen: cfg.controller.listen.clone(),
            port: cfg.controller.port,
            advertised_address: state.advertised_address,
            local_ipv4: local_ipv4_candidates(),
            controller_name: state.controller_name,
            invitation_name: state.invitation_name,
            expiry_hours: state.expiry_hours,
            max_registrations: state.max_registrations,
            manual_approval: cfg.controller.manual_approval(),
            connected_agents,
            certificate,
            identity_error,
            invites,
            pending,
            trusted,
            message: state.message,
        })
    }

    pub(super) fn fleet_setup_execute(
        &self,
        command: FleetSetupCommand,
    ) -> ApiResult<FleetSetupOutcome> {
        match command {
            FleetSetupCommand::SaveServer { listen, port, advertised_address } => {
                self.save_server(listen, port, advertised_address)?;
                self.setup_outcome("Настройки сервера сохранены")
            }
            FleetSetupCommand::SetManualApproval { manual } => {
                self.set_manual_approval(manual)?;
                self.setup_outcome(if manual {
                    "Новые устройства будут ожидать ручного подтверждения"
                } else {
                    "Действительные приглашения будут регистрироваться автоматически"
                })
            }
            FleetSetupCommand::ExportEnrollment { input } => self.export_enrollment(input),
            FleetSetupCommand::RevokeInvite { invite_id } => {
                let (_, security) = self.security_context()?;
                security.revoke_invite(&invite_id).map_err(|error| {
                    Self::setup_error(ApiErrorCode::InternalError, error)
                })?;
                self.setup_outcome("Приглашение аннулировано; доверенные устройства сохранены")
            }
            FleetSetupCommand::RevokeAllInvites { confirmed } => {
                if !confirmed {
                    return Err(Self::setup_error(ApiErrorCode::InvalidRequest, "требуется подтверждение аннулирования всех приглашений"));
                }
                let (_, security) = self.security_context()?;
                security.revoke_all_invites().map_err(|error| {
                    Self::setup_error(ApiErrorCode::InternalError, error)
                })?;
                self.setup_outcome("Все приглашения аннулированы; доверенные устройства сохранены")
            }
            FleetSetupCommand::ApprovePending { request_id, name } => {
                let (_, security) = self.security_context()?;
                let device = security.approve(&request_id, name).map_err(|error| {
                    Self::setup_error(ApiErrorCode::InvalidRequest, error)
                })?;
                self.setup_outcome(format!("Устройство подтверждено: {}", device.name))
            }
            FleetSetupCommand::RejectPending { request_id } => {
                let (_, security) = self.security_context()?;
                security.reject(&request_id).map_err(|error| {
                    Self::setup_error(ApiErrorCode::InvalidRequest, error)
                })?;
                self.setup_outcome("Запрос на подключение отклонён")
            }
            FleetSetupCommand::RenameDevice { agent_id, name } => {
                let asynchronous = self.fleet_handle().is_some();
                self.rename_device(&agent_id, &name)?;
                self.setup_outcome(if asynchronous {
                    "Переименование отправлено; ожидается подтверждение Agent"
                } else {
                    "Имя устройства сохранено"
                })
            }
            FleetSetupCommand::SetDeviceBlocked { agent_id, blocked } => {
                let asynchronous = blocked && self.fleet_handle().is_some();
                self.set_device_blocked(&agent_id, blocked)?;
                self.setup_outcome(if asynchronous {
                    "Блокировка подключения отправлена; ожидается подтверждение Agent"
                } else if blocked {
                    "Подключение устройства заблокировано; доверие сохранено"
                } else {
                    "Подключение устройства разрешено"
                })
            }
            FleetSetupCommand::RemoveDevice { agent_id, confirmed } => {
                if !confirmed {
                    return Err(Self::setup_error(ApiErrorCode::InvalidRequest, "требуется подтверждение отзыва доверия"));
                }
                let asynchronous = self.fleet_handle().is_some();
                self.remove_device(&agent_id)?;
                self.setup_outcome(if asynchronous {
                    "Отзыв доверия отправлен; ожидается подтверждение Agent"
                } else {
                    "Доверие отозвано; для повторного подключения нужна новая регистрация"
                })
            }
            FleetSetupCommand::ReplaceCertificate { confirmed } => {
                if !confirmed {
                    return Err(Self::setup_error(ApiErrorCode::InvalidRequest, "требуется подтверждение замены сертификата"));
                }
                self.replace_certificate()?;
                self.setup_outcome("Сертификат заменён; обновите файл подключения на ранее настроенных Agent")
            }
        }
    }

    fn setup_outcome(&self, message: impl Into<String>) -> ApiResult<FleetSetupOutcome> {
        let message = message.into();
        self.setup_state().message = Some(message.clone());
        Ok(FleetSetupOutcome {
            message,
            snapshot: self.fleet_setup_snapshot()?,
        })
    }

    fn save_server(&self, listen: String, port: u16, advertised_address: String) -> ApiResult<()> {
        if port == 0 {
            return Err(Self::setup_error(ApiErrorCode::InvalidRequest, "порт должен быть в диапазоне 1..65535"));
        }
        if !listen.trim().is_empty() && listen.trim().parse::<std::net::IpAddr>().is_err() {
            return Err(Self::setup_error(ApiErrorCode::InvalidRequest, "bind address должен быть IP или пустым для всех интерфейсов"));
        }
        crate::fleet::enrollment::validate_address(advertised_address.trim())
            .map_err(|error| Self::setup_error(ApiErrorCode::InvalidRequest, error))?;
        if self.fleet_handle().is_some() {
            return Err(Self::setup_error(ApiErrorCode::Busy, "остановите сервер перед изменением bind address или порта"));
        }
        let path = crate::fleet::settings_path();
        let mut cfg = crate::fleet::config::load_from(&path);
        cfg.controller.listen = listen.trim().to_string();
        cfg.controller.port = port;
        crate::fleet::config::save_section(
            &path,
            &cfg,
            FleetSection::Controller,
            &presentator_platform_windows::WindowsFileLockProvider,
        )
        .map_err(|error| Self::setup_error(ApiErrorCode::InternalError, error))?;
        self.setup_state().advertised_address = advertised_address.trim().to_string();
        Ok(())
    }

    fn set_manual_approval(&self, manual: bool) -> ApiResult<()> {
        let path = crate::fleet::settings_path();
        let mut cfg = crate::fleet::config::load_from(&path);
        cfg.controller.manual_approval = Some(manual);
        crate::fleet::config::save_section(
            &path,
            &cfg,
            FleetSection::Controller,
            &presentator_platform_windows::WindowsFileLockProvider,
        )
        .map_err(|error| Self::setup_error(ApiErrorCode::InternalError, error))?;
        if let Some(handle) = self.fleet_handle() {
            handle.set_manual_approval(manual);
        }
        Ok(())
    }

    fn rename_device(&self, agent_id: &str, name: &str) -> ApiResult<()> {
        if agent_id.is_empty() || agent_id.len() > 256 || name.trim().is_empty() || name.len() > 128 {
            return Err(Self::setup_error(ApiErrorCode::InvalidRequest, "некорректные AgentId или имя устройства"));
        }
        if let Some(handle) = self.fleet_handle() {
            handle.rename(agent_id.to_string(), name.trim().to_string())
                .map_err(|error| Self::setup_error(ApiErrorCode::InternalError, error))?;
        } else {
            let (_, security) = self.security_context()?;
            let summary = security.rename_device(agent_id, name.trim())
                .map_err(|error| Self::setup_error(ApiErrorCode::InvalidRequest, error))?;
            let _ = self.handle.submit(AppCommand::Fleet(FleetCommand::RenameAgent {
                agent_id: agent_id.to_string(),
                name: summary.name,
            }));
        }
        Ok(())
    }

    fn set_device_blocked(&self, agent_id: &str, blocked: bool) -> ApiResult<()> {
        let (_, security) = self.security_context()?;
        if blocked {
            if let Some(handle) = self.fleet_handle() {
                handle.disconnect(agent_id.to_string())
                    .map_err(|error| Self::setup_error(ApiErrorCode::InternalError, error))?;
            } else {
                security.set_operator_disconnected(agent_id, true)
                    .map_err(|error| Self::setup_error(ApiErrorCode::InvalidRequest, error))?;
            }
        } else {
            security.set_operator_disconnected(agent_id, false)
                .map_err(|error| Self::setup_error(ApiErrorCode::InvalidRequest, error))?;
        }
        Ok(())
    }

    fn remove_device(&self, agent_id: &str) -> ApiResult<()> {
        if let Some(handle) = self.fleet_handle() {
            handle.remove(agent_id.to_string())
                .map_err(|error| Self::setup_error(ApiErrorCode::InternalError, error))?;
        } else {
            let (_, security) = self.security_context()?;
            security.delete_device(agent_id)
                .map_err(|error| Self::setup_error(ApiErrorCode::InvalidRequest, error))?;
        }
        let _ = self.handle.submit(AppCommand::Fleet(FleetCommand::ForgetAgent(agent_id.to_string())));
        Ok(())
    }

    fn export_enrollment(&self, input: FleetEnrollmentExportInput) -> ApiResult<FleetSetupOutcome> {
        if input.destination.is_some() == input.copy_to_clipboard {
            return Err(Self::setup_error(ApiErrorCode::InvalidRequest, "выберите ровно один способ экспорта: файл или clipboard"));
        }
        crate::fleet::enrollment::validate_address(input.advertised_address.trim())
            .map_err(|error| Self::setup_error(ApiErrorCode::InvalidRequest, error))?;
        if crate::fleet::enrollment::is_loopback_address(&input.advertised_address)
            && !crate::storage::profile::is_lab()
            && !input.loopback_ack
        {
            return Err(Self::setup_error(ApiErrorCode::InvalidRequest, "loopback подходит только для локального стенда; подтвердите это явно или укажите сетевой IPv4"));
        }
        let (identity, security) = self.security_context()?;
        let cfg = crate::fleet::config::load_from(&crate::fleet::settings_path());
        let now = crate::fleet::enrollment::now_unix();
        let expires = input.expiry_hours.map(|hours| now + hours.clamp(1, 365 * 24) * 3600);
        let max = input.max_registrations.clamp(1, 1000);
        let manual = cfg.controller.manual_approval();
        let (invite, token) = security.create_invite(
            input.invitation_name.trim(),
            expires,
            max,
            manual,
            Vec::new(),
            false,
        )
        .map_err(|error| Self::setup_error(ApiErrorCode::InternalError, error))?;
        let result = (|| -> Result<String, String> {
            let file = crate::fleet::enrollment::build(
                &identity.info.controller_id,
                input.controller_name.trim(),
                input.advertised_address.trim(),
                cfg.controller.port,
                &identity.info.certificate_der,
                &invite.id,
                &invite.name,
                &token,
                now,
                expires,
                max,
                manual,
            )?;
            let text = serde_json::to_string_pretty(&file).map_err(|error| error.to_string())?;
            crate::fleet::enrollment::parse(text.as_bytes())?;
            if let Some(destination) = input.destination.as_ref() {
                crate::fleet::enrollment::write(destination, &file)?;
                Ok(format!("Файл подключения сохранён: {}", destination.display()))
            } else {
                write_native_clipboard(&text)?;
                Ok("Приглашение скопировано в формате .fleet".into())
            }
        })();
        match result {
            Ok(message) => {
                {
                    let mut state = self.setup_state();
                    state.controller_name = input.controller_name.trim().to_string();
                    state.invitation_name = input.invitation_name.trim().to_string();
                    state.advertised_address = input.advertised_address.trim().to_string();
                    state.expiry_hours = input.expiry_hours;
                    state.max_registrations = max;
                }
                presentator_diagnostics::jlog!("[FleetController] Экспортировано приглашение (токен не записан)");
                self.setup_outcome(message)
            }
            Err(error) => {
                if let Err(cleanup) = security.remove_invite(&invite.id) {
                    presentator_diagnostics::jlog!("[FleetController] Не удалось удалить приглашение после ошибки экспорта: {cleanup}");
                }
                Err(Self::setup_error(ApiErrorCode::InternalError, error))
            }
        }
    }

    fn replace_certificate(&self) -> ApiResult<()> {
        if self.fleet_handle().is_some() || self.handle.snapshot().fleet.server_running {
            return Err(Self::setup_error(ApiErrorCode::Busy, "остановите сервер перед заменой сертификата"));
        }
        let display_name = match crate::storage::profile::name() {
            Some(profile) => format!("Presentator Controller ({profile})"),
            None => "Presentator Controller".into(),
        };
        let cfg = crate::fleet::config::load_from(&crate::fleet::settings_path());
        let old = crate::fleet::tls::load(
            &crate::fleet::identity_file(),
            &presentator_platform_windows::DpapiSecretProtector,
        ).ok();
        let generated = match old.as_ref() {
            Some(identity) => crate::fleet::tls::regenerate(identity, &display_name, cfg.controller.certificate_validity_years),
            None => crate::fleet::tls::generate(&display_name, cfg.controller.certificate_validity_years),
        };
        let identity = generated.map_err(|error| Self::setup_error(ApiErrorCode::InternalError, error))?;
        let identity_path = crate::fleet::identity_file();
        let trust_path = crate::fleet::trust_file();
        let had_identity = crate::fleet::backup_file(&identity_path)
            .map_err(|error| Self::setup_error(ApiErrorCode::InternalError, error))?;
        let had_trust = crate::fleet::backup_file(&trust_path)
            .map_err(|error| Self::setup_error(ApiErrorCode::InternalError, error))?;
        let rollback = || -> Result<(), String> {
            if had_identity {
                crate::fleet::restore_file(&identity_path)?;
            } else {
                crate::fleet::remove_file_if_exists(&identity_path)?;
            }
            if had_trust {
                crate::fleet::restore_file(&trust_path)?;
            } else {
                crate::fleet::remove_file_if_exists(&trust_path)?;
            }
            Ok(())
        };
        if let Err(error) = crate::fleet::tls::save(
            &identity_path,
            &identity,
            &presentator_platform_windows::DpapiSecretProtector,
        ) {
            let rolled = rollback();
            return Err(Self::setup_error(ApiErrorCode::InternalError, match rolled {
                Ok(()) => format!("Сертификат не сохранён; прежняя идентичность восстановлена: {error}"),
                Err(rollback) => format!("Сертификат не сохранён: {error}; откат не удался: {rollback}"),
            }));
        }
        if old.is_none() {
            if let Err(error) = SecurityStore::create_empty(
                &trust_path,
                &identity.info.controller_id,
                &presentator_platform_windows::WindowsFileLockProvider,
            ) {
                let rolled = rollback();
                return Err(Self::setup_error(ApiErrorCode::InternalError, match rolled {
                    Ok(()) => format!("Реестр доверия не создан; прежние файлы восстановлены: {error}"),
                    Err(rollback) => format!("Реестр не создан: {error}; откат не удался: {rollback}"),
                }));
            }
        }
        let security = match SecurityStore::load(
            &trust_path,
            &identity.info.controller_id,
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        ) {
            Ok(security) => security,
            Err(error) => {
                let rolled = rollback();
                return Err(Self::setup_error(ApiErrorCode::InternalError, match rolled {
                    Ok(()) => format!("Реестр доверия не загружен; прежние файлы восстановлены: {error}"),
                    Err(rollback) => format!("Реестр не загружен: {error}; откат не удался: {rollback}"),
                }));
            }
        };
        self.remember_fleet_security(&identity, &security);
        presentator_diagnostics::jlog!("[FleetTLS] Сертификат Controller заменён по явному действию оператора");
        Ok(())
    }
}

fn local_ipv4_candidates() -> Vec<String> {
    let mut addresses = BTreeSet::new();
    let route = crate::fleet::default_export_address(false);
    if !route.is_empty() {
        addresses.insert(route);
    }
    #[cfg(windows)]
    for address in windows_ipv4_addresses() {
        if !address.is_loopback() && !address.is_link_local() && !address.is_unspecified() {
            addresses.insert(address.to_string());
        }
    }
    addresses.insert("127.0.0.1".into());
    addresses.into_iter().collect()
}

#[cfg(windows)]
fn windows_ipv4_addresses() -> Vec<Ipv4Addr> {
    use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_NO_DATA, ERROR_SUCCESS};
    use windows::Win32::NetworkManagement::IpHelper::{
        GetAdaptersAddresses, GAA_FLAG_SKIP_ANYCAST, IP_ADAPTER_ADDRESSES_LH,
    };
    use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};

    let mut addresses = Vec::new();
    unsafe {
        let mut bytes = 0u32;
        let first = GetAdaptersAddresses(AF_INET.0 as u32, GAA_FLAG_SKIP_ANYCAST, None, None, &mut bytes);
        if first != ERROR_BUFFER_OVERFLOW.0 || bytes == 0 {
            return addresses;
        }
        let mut buffer = vec![0u8; bytes as usize];
        let result = GetAdaptersAddresses(
            AF_INET.0 as u32,
            GAA_FLAG_SKIP_ANYCAST,
            None,
            Some(buffer.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
            &mut bytes,
        );
        if result != ERROR_SUCCESS.0 && result != ERROR_NO_DATA.0 {
            return addresses;
        }
        let mut adapter = buffer.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH;
        let mut adapter_count = 0usize;
        while !adapter.is_null() && adapter_count < 128 {
            let current = &*adapter;
            if current.OperStatus == IfOperStatusUp {
                let mut unicast = current.FirstUnicastAddress;
                let mut unicast_count = 0usize;
                while !unicast.is_null() && unicast_count < 128 {
                    let address = &*unicast;
                    if !address.Address.lpSockaddr.is_null()
                        && (*address.Address.lpSockaddr).sa_family == AF_INET
                    {
                        let ipv4 = &*(address.Address.lpSockaddr as *const SOCKADDR_IN);
                        addresses.push(Ipv4Addr::from(ipv4.sin_addr.S_un.S_addr.to_ne_bytes()));
                    }
                    unicast = address.Next;
                    unicast_count += 1;
                }
            }
            adapter = current.Next;
            adapter_count += 1;
        }
    }
    addresses
}

#[cfg(not(windows))]
fn write_native_clipboard(_text: &str) -> Result<(), String> {
    Err("native clipboard поддерживается только в Windows".into())
}

#[cfg(windows)]
fn write_native_clipboard(text: &str) -> Result<(), String> {
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
    use windows::Win32::Foundation::GlobalFree;
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    use windows::Win32::System::Ole::CF_UNICODETEXT;

    if text.len() > crate::fleet::enrollment::MAX_ENROLLMENT_FILE_BYTES {
        return Err("текст приглашения слишком большой".into());
    }
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        OpenClipboard(None).map_err(|error| format!("clipboard недоступен: {error}"))?;
        let result = (|| -> Result<(), String> {
            EmptyClipboard().map_err(|error| format!("clipboard не очищен: {error}"))?;
            let memory = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2)
                .map_err(|error| format!("clipboard memory: {error}"))?;
            let pointer = GlobalLock(memory);
            if pointer.is_null() {
                let _ = GlobalFree(memory);
                return Err("clipboard memory lock failed".into());
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), pointer as *mut u16, wide.len());
            let _ = GlobalUnlock(memory);
            if let Err(error) = SetClipboardData(
                CF_UNICODETEXT.0 as u32,
                windows::Win32::Foundation::HANDLE(memory.0),
            ) {
                let _ = GlobalFree(memory);
                return Err(format!("clipboard write: {error}"));
            }
            Ok(())
        })();
        let _ = CloseClipboard();
        result
    }
}
