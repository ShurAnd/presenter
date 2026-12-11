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
    CommandId, OperationId, RuntimeInstanceId, SnapshotRevision,
};
use crate::secrets::SecretCommandRequest;
use crate::version::APPLICATION_API_VERSION;

const REQUEST_HISTORY_CAPACITY: usize = 256;
const EXPIRED_REQUEST_CAPACITY: usize = 256;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandRequest {
    pub api_version: u32,
    pub runtime_instance_id: RuntimeInstanceId,
    pub request_id: String,
    pub command: UserCommand,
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
    command_id: InternalCommandId,
    fingerprint: String,
}

#[derive(Default)]
struct RequestHistory {
    order: VecDeque<String>,
    entries: BTreeMap<String, RequestEntry>,
    expired_order: VecDeque<String>,
    expired: BTreeMap<String, InternalCommandId>,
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
                !matches!(handle.command_lookup(entry.command_id), CommandLookup::Pending)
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
            self.expired.insert(request_id.clone(), entry.command_id);
            self.expired_order.push_back(request_id);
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
        let fingerprint = serde_json::to_string(&request.command)
            .map_err(|error| ApiError::new(ApiErrorCode::InternalError, error.to_string()))?;
        let mut history = self.try_requests()?;
        if let Some(entry) = history.entries.get(&request.request_id) {
            if entry.fingerprint != fingerprint {
                return Err(ApiError::invalid(
                    "request_id уже использован для другой команды",
                ));
            }
            let command_id = entry.command_id;
            let request_id = request.request_id.clone();
            return Ok(self.receipt_for(&request_id, command_id));
        }
        if let Some(command_id) = history.expired.get(&request.request_id).copied() {
            return Ok(self.unavailable_receipt(&request.request_id, command_id));
        }
        let command = map_user_command(request.command, self.adapter.as_ref())?;
        self.submit_mapped(&mut history, request.request_id, fingerprint, command)
    }

    pub fn submit_secret(&self, request: SecretCommandRequest) -> ApiResult<CommandReceipt> {
        self.validate(request.api_version, &request.runtime_instance_id)?;
        validate_request_id(&request.request_id)?;
        let fingerprint = request.command.fingerprint();
        let mut history = self.try_requests()?;
        if let Some(entry) = history.entries.get(&request.request_id) {
            if entry.fingerprint != fingerprint {
                return Err(ApiError::invalid(
                    "request_id уже использован для другой команды",
                ));
            }
            let command_id = entry.command_id;
            let request_id = request.request_id.clone();
            return Ok(self.receipt_for(&request_id, command_id));
        }
        if let Some(command_id) = history.expired.get(&request.request_id).copied() {
            return Ok(self.unavailable_receipt(&request.request_id, command_id));
        }
        let command = request.command.into_internal();
        self.submit_mapped(&mut history, request.request_id, fingerprint, command)
    }

    fn submit_mapped(
        &self,
        history: &mut RequestHistory,
        request_id: String,
        fingerprint: String,
        command: AppCommand,
    ) -> ApiResult<CommandReceipt> {
        history.ensure_capacity(&self.handle)?;
        let command_id = match self.handle.try_submit(command) {
            Ok(id) => id,
            Err(error) => {
                let error = from_internal(error);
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
        let receipt = CommandReceipt {
            api_version: APPLICATION_API_VERSION,
            runtime_instance_id: self.runtime_instance_id(),
            request_id: request_id.clone(),
            command_id: Some(CommandId::from_u64(command_id.0)),
            status: CommandStatus::Queued,
            operation: None,
            dispatch: None,
            snapshot_revision: None,
            error: None,
        };
        history.insert(
            request_id,
            RequestEntry {
                command_id,
                fingerprint,
            },
        );
        Ok(receipt)
    }

    pub fn command_result(
        &self,
        request: CommandResultRequest,
    ) -> ApiResult<CommandReceipt> {
        self.validate(request.api_version, &request.runtime_instance_id)?;
        validate_request_id(&request.request_id)?;
        let history = self.try_requests()?;
        if let Some(entry) = history.entries.get(&request.request_id) {
            return Ok(self.receipt_for(&request.request_id, entry.command_id));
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

