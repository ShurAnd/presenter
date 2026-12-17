use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};

use presentator_application::commands::{
    AppCommand, CommandReply, CommandId as InternalCommandId,
};
use presentator_application::runtime::{ApplicationHandle, CommandLookup};
use serde::{Deserialize, Serialize};

use crate::commands::{map_user_command, UserCommand, UserWorkflowAdapter};
use crate::error::{from_internal, ApiError, ApiErrorCode, ApiResult};
use crate::identity::{
    CommandId, JsId, OperationId, RuntimeInstanceId, SnapshotRevision,
};
use crate::secrets::SecretCommandRequest;
use crate::version::APPLICATION_API_VERSION;

const REQUEST_HISTORY_CAPACITY: usize = 256;
const EXPIRED_REQUEST_CAPACITY: usize = 256;
/// Идентифицированные frontend sessions не вытесняются: иначе старый session
/// id мог бы снова начать sequence с нуля и повторить уже исполненную команду.
const FRONTEND_SESSION_CAPACITY: usize = 64;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandRequest {
    pub api_version: u32,
    pub runtime_instance_id: RuntimeInstanceId,
    pub request_id: String,
    /// Стабильный идентификатор окна/сессии frontend. Вместе с монотонным
    /// client_sequence защищает от повторного исполнения request_id после
    /// вытеснения bounded request history. Оба поля optional для совместимости
    /// с legacy API-клиентами; production Tauri shell передаёт их всегда.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frontend_session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_sequence: Option<JsId>,
    pub command: UserCommand,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandRequestSequence {
    pub frontend_session_id: String,
    pub client_sequence: JsId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandResultRequest {
    pub api_version: u32,
    pub runtime_instance_id: RuntimeInstanceId,
    pub request_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CancelCommandRequest {
    pub api_version: u32,
    pub runtime_instance_id: RuntimeInstanceId,
    pub command_id: CommandId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandStatus {
    Queued,
    Pending,
    Accepted,
    Rejected,
    Cancelled,
    RuntimeStopped,
    Busy,
    ResultUnavailable,
    UnknownCommand,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShowDispatchDto {
    pub sent: usize,
    pub failed: usize,
    pub open_sent: usize,
    pub open_failed: usize,
    pub close_sent: usize,
    pub close_failed: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandReceipt {
    pub api_version: u32,
    pub runtime_instance_id: RuntimeInstanceId,
    pub request_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_id: Option<CommandId>,
    pub status: CommandStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<OperationId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dispatch: Option<ShowDispatchDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_revision: Option<SnapshotRevision>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ApiError>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CancellationStatus {
    Requested,
    Cancelled,
    AlreadyApplied,
    UnknownCommand,
    ResultUnavailable,
    RuntimeStopped,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CancellationReceipt {
    pub api_version: u32,
    pub runtime_instance_id: RuntimeInstanceId,
    pub command_id: CommandId,
    pub status: CancellationStatus,
}

struct RequestEntry {
    /// `None` — request identity зарезервирована, но mapping команды ещё
    /// выполняется вне mutex. Повторный submit не запускает mapping параллельно.
    command_id: Option<InternalCommandId>,
    fingerprint: String,
    sequence: Option<(String, u64)>,
}

#[derive(Default)]
struct FrontendSessionEntry {
    highest_sequence: u64,
}

#[derive(Default)]
struct RequestHistory {
    order: VecDeque<String>,
    entries: BTreeMap<String, RequestEntry>,
    expired_order: VecDeque<String>,
    expired: BTreeMap<String, InternalCommandId>,
    sessions: BTreeMap<String, FrontendSessionEntry>,
}

impl RequestHistory {
    fn ensure_capacity(&mut self, handle: &ApplicationHandle) -> ApiResult<()> {
        if self.entries.len() < REQUEST_HISTORY_CAPACITY {
            return Ok(());
        }
        let mut evicted = None;
        let mut retained = VecDeque::with_capacity(self.order.len());
        while let Some(request_id) = self.order.pop_front() {
            let can_evict = self.entries.get(&request_id).is_some_and(|entry| {
                entry.command_id.is_some_and(|command_id| {
                    !matches!(handle.command_lookup(command_id), CommandLookup::Pending)
                })
            });
            if evicted.is_none() && can_evict {
                evicted = Some(request_id);
            } else {
                retained.push_back(request_id);
            }
        }
        self.order = retained;
        let Some(request_id) = evicted else {
            return Err(ApiError::new(
                ApiErrorCode::OperationLimit,
                "слишком много незавершённых request identities",
            )
            .retryable(true));
        };
        if let Some(entry) = self.entries.remove(&request_id) {
            if let Some(command_id) = entry.command_id {
                self.expired.insert(request_id.clone(), command_id);
                self.expired_order.push_back(request_id);
            }
        }
        while self.expired_order.len() > EXPIRED_REQUEST_CAPACITY {
            if let Some(oldest) = self.expired_order.pop_front() {
                self.expired.remove(&oldest);
            }
        }
        Ok(())
    }

    fn insert(&mut self, request_id: String, entry: RequestEntry) {
        self.order.push_back(request_id.clone());
        self.entries.insert(request_id, entry);
    }

    /// Проверка идентифицированной frontend session. Вызывается до любого
    /// mapping/исполнения; sequence не сбрасывается при reconnect окна.
    fn check_sequence(&self, sequence: Option<&(String, u64)>) -> ApiResult<()> {
        if let Some((session_id, sequence)) = sequence {
            validate_frontend_session_id(session_id)?;
            if let Some(entry) = self.sessions.get(session_id) {
                if *sequence < entry.highest_sequence {
                    return Err(ApiError::new(
                        ApiErrorCode::ResultUnavailable,
                        format!(
                            "устаревшая client_sequence: уже принята {}",
                            entry.highest_sequence
                        ),
                    ));
                }
            }
        }
        Ok(())
    }

    fn commit_sequence(&mut self, sequence: Option<&(String, u64)>) {
        if let Some((session_id, sequence)) = sequence {
            if let Some(entry) = self.sessions.get_mut(session_id) {
                if *sequence > entry.highest_sequence {
                    entry.highest_sequence = *sequence;
                }
            } else {
                // Capacity checked in reserve_request before inserting the
                // reservation; never silently forget an identified session.
                self.sessions.insert(
                    session_id.clone(),
                    FrontendSessionEntry {
                        highest_sequence: *sequence,
                    },
                );
            }
        }
    }
}

pub struct ApplicationApi {
    pub(crate) handle: Arc<ApplicationHandle>,
    pub(crate) adapter: Arc<dyn UserWorkflowAdapter>,
    requests: Mutex<RequestHistory>,
}

impl ApplicationApi {
    pub fn new(
        handle: Arc<ApplicationHandle>,
        adapter: Arc<dyn UserWorkflowAdapter>,
    ) -> Self {
        Self {
            handle,
            adapter,
            requests: Mutex::new(RequestHistory::default()),
        }
    }

    pub fn runtime_instance_id(&self) -> RuntimeInstanceId {
        RuntimeInstanceId::from_u64(self.handle.instance_id())
    }

    pub fn submit(&self, request: CommandRequest) -> ApiResult<CommandReceipt> {
        self.validate(request.api_version, &request.runtime_instance_id)?;
        validate_request_id(&request.request_id)?;
        let sequence = request_sequence(
            request.frontend_session_id.as_deref(),
            request.client_sequence.as_ref(),
        )?;
        let fingerprint = serde_json::to_string(&request.command)
            .map_err(|error| ApiError::new(ApiErrorCode::InternalError, error.to_string()))?;
        let command_type = serde_json::from_str::<serde_json::Value>(&fingerprint)
            .ok()
            .and_then(|value| value.get("type")?.as_str().map(str::to_owned))
            .unwrap_or_else(|| "unknown".into());
        let request_id = request.request_id;
        if let Some(receipt) =
            self.reserve_request(&request_id, &fingerprint, sequence.as_ref())?
        {
            return Ok(receipt);
        }
        // Mapping может выполнять trusted adapter (file/transport/recovery).
        // Request history mutex здесь не удерживается.
        let mapped = map_user_command(request.command, self.adapter.as_ref());
        self.complete_submission(request_id, fingerprint, sequence, mapped, &command_type)
    }

    pub fn submit_secret(&self, request: SecretCommandRequest) -> ApiResult<CommandReceipt> {
        self.validate(request.api_version, &request.runtime_instance_id)?;
        validate_request_id(&request.request_id)?;
        let sequence = request_sequence(
            request.frontend_session_id.as_deref(),
            request.client_sequence.as_ref(),
        )?;
        let fingerprint = request.command.fingerprint();
        let request_id = request.request_id;
        if let Some(receipt) =
            self.reserve_request(&request_id, &fingerprint, sequence.as_ref())?
        {
            return Ok(receipt);
        }
        let command = request.command.into_internal();
        self.complete_submission(request_id, fingerprint, sequence, Ok(command), "secret_command")
    }

    /// Короткая критическая секция: duplicate/sequence/capacity проверяются и
    /// request identity резервируется до тяжёлого mapping.
    fn reserve_request(
        &self,
        request_id: &str,
        fingerprint: &str,
        sequence: Option<&(String, u64)>,
    ) -> ApiResult<Option<CommandReceipt>> {
        let mut history = self.try_requests()?;
        history.check_sequence(sequence)?;
        if let Some(entry) = history.entries.get(request_id) {
            if entry.fingerprint != fingerprint {
                return Err(ApiError::invalid(
                    "request_id уже использован для другой команды",
                ));
            }
            let stored_sequence = entry
                .sequence
                .as_ref()
                .map(|(id, value)| (id.as_str(), *value));
            let incoming_sequence = sequence
                .as_ref()
                .map(|(id, value)| (id.as_str(), *value));
            if stored_sequence != incoming_sequence {
                return Err(ApiError::invalid(
                    "request_id уже использован с другой client_sequence",
                ));
            }
            let Some(command_id) = entry.command_id else {
                return Err(ApiError::busy(
                    "тот же request_id уже обрабатывается; команда не отправлена повторно",
                ));
            };
            return Ok(Some(self.receipt_for(request_id, command_id)));
        }
        if let Some(command_id) = history.expired.get(request_id).copied() {
            return Ok(Some(self.unavailable_receipt(request_id, command_id)));
        }
        if let Some((session_id, _)) = sequence {
            if !history.sessions.contains_key(session_id)
                && history.sessions.len() >= FRONTEND_SESSION_CAPACITY
            {
                return Err(ApiError::new(
                    ApiErrorCode::OperationLimit,
                    "исчерпан bounded лимит идентифицированных frontend sessions",
                )
                .retryable(true));
            }
        }
        history.ensure_capacity(&self.handle)?;
        history.insert(
            request_id.to_string(),
            RequestEntry {
                command_id: None,
                fingerprint: fingerprint.to_string(),
                sequence: sequence.cloned(),
            },
        );
        history.commit_sequence(sequence);
        Ok(None)
    }

    fn complete_submission(
        &self,
        request_id: String,
        fingerprint: String,
        sequence: Option<(String, u64)>,
        mapped: ApiResult<AppCommand>,
        command_type: &str,
    ) -> ApiResult<CommandReceipt> {
        let command = match mapped {
            Ok(command) => command,
            Err(error) => {
                presentator_diagnostics::jlog!(
                    "[ApplicationApi] COMMAND_REJECTED runtime={} request={} type={} code={:?} message={}",
                    self.handle.instance_id(),
                    request_id,
                    command_type,
                    error.code,
                    error.message
                );
                self.release_reservation(&request_id);
                return Err(error);
            }
        };
        let command_id = match self.handle.try_submit(command) {
            Ok(id) => id,
            Err(error) => {
                self.release_reservation(&request_id);
                let error = from_internal(error);
                presentator_diagnostics::jlog!(
                    "[ApplicationApi] COMMAND_SUBMIT_FAILED runtime={} request={} type={} code={:?} message={}",
                    self.handle.instance_id(),
                    request_id,
                    command_type,
                    error.code,
                    error.message
                );
                let status = if error.code == ApiErrorCode::Busy {
                    CommandStatus::Busy
                } else {
                    CommandStatus::RuntimeStopped
                };
                return Ok(CommandReceipt {
                    api_version: APPLICATION_API_VERSION,
                    runtime_instance_id: self.runtime_instance_id(),
                    request_id,
                    command_id: None,
                    status,
                    operation: None,
                    dispatch: None,
                    snapshot_revision: None,
                    error: Some(error),
                });
            }
        };
        let mut history = match self.requests.lock() {
            Ok(history) => history,
            Err(error) => error.into_inner(),
        };
        let entry = history.entries.entry(request_id.clone()).or_insert(RequestEntry {
            command_id: None,
            fingerprint: fingerprint.clone(),
            sequence: sequence.clone(),
        });
        if entry.fingerprint != fingerprint {
            // Практически недостижимо: identity зарезервирована этим вызовом.
            return Err(ApiError::invalid(
                "request identity изменилась во время submission",
            ));
        }
        entry.command_id = Some(command_id);
        Ok(CommandReceipt {
            api_version: APPLICATION_API_VERSION,
            runtime_instance_id: self.runtime_instance_id(),
            request_id,
            command_id: Some(CommandId::from_u64(command_id.0)),
            status: CommandStatus::Queued,
            operation: None,
            dispatch: None,
            snapshot_revision: None,
            error: None,
        })
    }

    fn release_reservation(&self, request_id: &str) {
        let mut history = match self.requests.lock() {
            Ok(history) => history,
            Err(error) => error.into_inner(),
        };
        if history
            .entries
            .get(request_id)
            .is_some_and(|entry| entry.command_id.is_none())
        {
            if let Some(index) = history.order.iter().position(|id| id == request_id) {
                history.order.remove(index);
            }
            history.entries.remove(request_id);
        }
    }

    pub fn command_result(
        &self,
        request: CommandResultRequest,
    ) -> ApiResult<CommandReceipt> {
        self.validate(request.api_version, &request.runtime_instance_id)?;
        validate_request_id(&request.request_id)?;
        let history = self.try_requests()?;
        if let Some(entry) = history.entries.get(&request.request_id) {
            let Some(command_id) = entry.command_id else {
                return Err(ApiError::busy(
                    "команда по этому request_id ещё принимается runtime",
                ));
            };
            return Ok(self.receipt_for(&request.request_id, command_id));
        }
        if let Some(command_id) = history.expired.get(&request.request_id).copied() {
            return Ok(self.unavailable_receipt(&request.request_id, command_id));
        }
        Err(ApiError::new(
            ApiErrorCode::UnknownCommand,
            "request identity не найдена",
        ))
    }

    pub fn cancel(&self, request: CancelCommandRequest) -> ApiResult<CancellationReceipt> {
        self.validate(request.api_version, &request.runtime_instance_id)?;
        let command = InternalCommandId(request.command_id.to_u64());
        let status = match self.handle.command_lookup(command) {
            CommandLookup::Pending => {
                if self.handle.cancel_command(command) {
                    CancellationStatus::Requested
                } else {
                    CancellationStatus::AlreadyApplied
                }
            }
            CommandLookup::Ready(CommandReply::Cancelled { .. }) => CancellationStatus::Cancelled,
            CommandLookup::Ready(_) => CancellationStatus::AlreadyApplied,
            CommandLookup::Expired => CancellationStatus::ResultUnavailable,
            CommandLookup::Unknown => {
                if self.handle.done_flag().load(Ordering::SeqCst) {
                    CancellationStatus::RuntimeStopped
                } else {
                    CancellationStatus::UnknownCommand
                }
            }
        };
        Ok(CancellationReceipt {
            api_version: APPLICATION_API_VERSION,
            runtime_instance_id: self.runtime_instance_id(),
            command_id: request.command_id,
            status,
        })
    }

    pub(crate) fn validate(&self, api_version: u32, instance: &RuntimeInstanceId) -> ApiResult<()> {
        if api_version != APPLICATION_API_VERSION {
            return Err(ApiError::new(
                ApiErrorCode::InvalidVersion,
                format!(
                    "Application API {api_version} не поддерживается; поддерживается {APPLICATION_API_VERSION}"
                ),
            ));
        }
        if instance.to_u64() != self.handle.instance_id() {
            return Err(ApiError::stale(
                "запрос относится к другому экземпляру Application Runtime",
            ));
        }
        Ok(())
    }

    fn try_requests(&self) -> ApiResult<MutexGuard<'_, RequestHistory>> {
        match self.requests.try_lock() {
            Ok(guard) => Ok(guard),
            Err(TryLockError::WouldBlock) => Err(ApiError::busy(
                "другой request identity сейчас обрабатывается; команда не отправлена",
            )),
            Err(TryLockError::Poisoned(error)) => Ok(error.into_inner()),
        }
    }

    fn receipt_for(&self, request_id: &str, command_id: InternalCommandId) -> CommandReceipt {
        let mut receipt = CommandReceipt {
            api_version: APPLICATION_API_VERSION,
            runtime_instance_id: self.runtime_instance_id(),
            request_id: request_id.to_string(),
            command_id: Some(CommandId::from_u64(command_id.0)),
            status: CommandStatus::Pending,
            operation: None,
            dispatch: None,
            snapshot_revision: None,
            error: None,
        };
        match self.handle.command_lookup(command_id) {
            CommandLookup::Pending => {}
            CommandLookup::Expired => {
                receipt.status = CommandStatus::ResultUnavailable;
                receipt.error = Some(ApiError::new(
                    ApiErrorCode::ResultUnavailable,
                    "результат вытеснен из bounded history; сверьте snapshot, не повторяйте команду",
                ));
            }
            CommandLookup::Unknown => {
                if self.handle.done_flag().load(Ordering::SeqCst) {
                    receipt.status = CommandStatus::RuntimeStopped;
                    receipt.error = Some(ApiError::stopped());
                } else {
                    receipt.status = CommandStatus::UnknownCommand;
                    receipt.error = Some(ApiError::new(
                        ApiErrorCode::UnknownCommand,
                        "CommandId не зарегистрирован этим Application Runtime",
                    ));
                }
            }
            CommandLookup::Ready(reply) => apply_reply(&mut receipt, reply),
        }
        receipt
    }

    fn unavailable_receipt(
        &self,
        request_id: &str,
        command_id: InternalCommandId,
    ) -> CommandReceipt {
        CommandReceipt {
            api_version: APPLICATION_API_VERSION,
            runtime_instance_id: self.runtime_instance_id(),
            request_id: request_id.to_string(),
            command_id: Some(CommandId::from_u64(command_id.0)),
            status: CommandStatus::ResultUnavailable,
            operation: None,
            dispatch: None,
            snapshot_revision: None,
            error: Some(ApiError::new(
                ApiErrorCode::ResultUnavailable,
                "request identity вытеснена; повторное исполнение не разрешено автоматически",
            )),
        }
    }
}

fn apply_reply(receipt: &mut CommandReceipt, reply: CommandReply) {
    match reply {
        CommandReply::Accepted { operation } => {
            receipt.status = CommandStatus::Accepted;
            receipt.operation = operation.map(OperationId::from_internal);
        }
        CommandReply::ShowAccepted {
            operation,
            dispatch,
            revision,
        } => {
            receipt.status = CommandStatus::Accepted;
            receipt.operation = operation.map(OperationId::from_internal);
            receipt.dispatch = Some(ShowDispatchDto {
                sent: dispatch.sent,
                failed: dispatch.failed,
                open_sent: dispatch.open_sent,
                open_failed: dispatch.open_failed,
                close_sent: dispatch.close_sent,
                close_failed: dispatch.close_failed,
            });
            receipt.snapshot_revision = Some(SnapshotRevision::from_u64(revision));
        }
        CommandReply::Pending { .. } => {
            receipt.status = CommandStatus::Pending;
        }
        CommandReply::Cancelled { .. } => {
            receipt.status = CommandStatus::Cancelled;
        }
        CommandReply::Rejected(error) => {
            receipt.status = CommandStatus::Rejected;
            receipt.error = Some(from_internal(error));
        }
        CommandReply::Prompt { .. } | CommandReply::Saved(Ok(())) | CommandReply::Discarded(Ok(())) => {
            receipt.status = CommandStatus::Accepted;
        }
        CommandReply::Saved(Err(error)) | CommandReply::Discarded(Err(error)) => {
            receipt.status = CommandStatus::Rejected;
            receipt.error = Some(ApiError::new(ApiErrorCode::Unconfirmed, error));
        }
    }
}

fn validate_request_id(request_id: &str) -> ApiResult<()> {
    if request_id.is_empty()
        || request_id.len() > 128
        || !request_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
    {
        return Err(ApiError::invalid(
            "request_id должен содержать 1..128 ASCII символов A-Z/a-z/0-9/-/_/./:",
        ));
    }
    Ok(())
}

fn validate_frontend_session_id(session_id: &str) -> ApiResult<()> {
    if session_id.is_empty()
        || session_id.len() > 128
        || !session_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
    {
        return Err(ApiError::invalid(
            "frontend_session_id должен содержать 1..128 ASCII символов A-Z/a-z/0-9/-/_/./:",
        ));
    }
    Ok(())
}

fn request_sequence(
    session_id: Option<&str>,
    sequence: Option<&JsId>,
) -> ApiResult<Option<(String, u64)>> {
    match (session_id, sequence) {
        (Some(session_id), Some(sequence)) => {
            validate_frontend_session_id(session_id)?;
            let value = sequence.to_u64();
            if value == 0 {
                return Err(ApiError::invalid(
                    "client_sequence должен начинаться с 1",
                ));
            }
            Ok(Some((session_id.to_string(), value)))
        }
        (None, None) => Ok(None),
        _ => Err(ApiError::invalid(
            "frontend_session_id и client_sequence должны передаваться вместе",
        )),
    }
}

