use std::sync::Arc;

use presentator_application::event_dispatch::EventStreamError;
use presentator_application::events::{ApplicationEvent, OperationOutcome};
use serde::{Deserialize, Serialize};

use crate::error::{ApiError, ApiErrorCode, ApiResult};
use crate::identity::{
    CommandId, EventSeq, OperationId, RuntimeInstanceId, SnapshotRevision, SubscriptionId,
};
use crate::submission::ApplicationApi;
use crate::version::APPLICATION_API_VERSION;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OperationOutcomeDto {
    Completed,
    Failed,
    Dispatched,
    Partial,
}

impl From<OperationOutcome> for OperationOutcomeDto {
    fn from(value: OperationOutcome) -> Self {
        match value {
            OperationOutcome::Completed => Self::Completed,
            OperationOutcome::Failed => Self::Failed,
            OperationOutcome::Dispatched => Self::Dispatched,
            OperationOutcome::Partial => Self::Partial,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "params", rename_all = "snake_case")]
pub enum FrontendEvent {
    CommandRejected {
        command_id: CommandId,
        code: String,
        message: String,
    },
    StateChanged {
        revision: SnapshotRevision,
    },
    OperationFinished {
        operation: OperationId,
        outcome: OperationOutcomeDto,
    },
    EventGap,
    RuntimeStopped,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventEnvelope {
    pub api_version: u32,
    pub runtime_instance_id: RuntimeInstanceId,
    pub sequence: EventSeq,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_revision: Option<SnapshotRevision>,
    pub event: FrontendEvent,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventBatch {
    pub subscription_id: SubscriptionId,
    pub cursor: EventSeq,
    pub events: Vec<EventEnvelope>,
    pub resync_required: bool,
}

impl ApplicationApi {
    pub fn subscribe_events(self: &Arc<Self>, capacity: usize) -> ApiResult<EventSubscription> {
        if capacity == 0 || capacity > 1024 {
            return Err(ApiError::invalid(
                "ёмкость подписки должна быть в диапазоне 1..=1024",
            ));
        }
        let cursor = self.handle.subscribe_events(capacity);
        Ok(EventSubscription {
            api: self.clone(),
            id: cursor.subscription_id,
            cursor: cursor.sequence,
        })
    }

    pub fn subscription_from_cursor(
        self: &Arc<Self>,
        cursor: presentator_application::event_dispatch::EventSubscriptionCursor,
    ) -> EventSubscription {
        EventSubscription {
            api: self.clone(),
            id: cursor.subscription_id,
            cursor: cursor.sequence,
        }
    }
}

pub struct EventSubscription {
    api: Arc<ApplicationApi>,
    id: u64,
    cursor: u64,
}

impl EventSubscription {
    pub fn id(&self) -> SubscriptionId {
        SubscriptionId::from_u64(self.id)
    }

    pub fn cursor(&self) -> EventSeq {
        EventSeq::from_u64(self.cursor)
    }

    pub fn poll(&mut self, limit: usize) -> ApiResult<EventBatch> {
        if limit == 0 || limit > 256 {
            return Err(ApiError::invalid("event batch limit должен быть 1..=256"));
        }
        let events = self
            .api
            .handle
            .drain_event_subscription(self.id, limit)
            .map_err(|error| match error {
                EventStreamError::UnknownSubscription => ApiError::new(
                    ApiErrorCode::UnknownSubscription,
                    "подписка закрыта или принадлежит другому Runtime",
                ),
            })?;
        let mut envelopes = Vec::with_capacity(events.len());
        let mut resync_required = false;
        for sequenced in events {
            if sequenced.sequence <= self.cursor {
                continue;
            }
            if sequenced.sequence > self.cursor.saturating_add(1) {
                resync_required = true;
                envelopes.push(EventEnvelope {
                    api_version: APPLICATION_API_VERSION,
                    runtime_instance_id: self.api.runtime_instance_id(),
                    sequence: EventSeq::from_u64(self.cursor.saturating_add(1)),
                    snapshot_revision: None,
                    event: FrontendEvent::EventGap,
                });
            }
            self.cursor = sequenced.sequence;
            let snapshot_revision = match &sequenced.event {
                ApplicationEvent::StateChanged { revision } => {
                    Some(SnapshotRevision::from_u64(*revision))
                }
                _ => None,
            };
            let event = match sequenced.event {
                ApplicationEvent::CommandRejected {
                    command,
                    code,
                    message,
                } => FrontendEvent::CommandRejected {
                    command_id: CommandId::from_u64(command.0),
                    code: code.to_string(),
                    message,
                },
                ApplicationEvent::StateChanged { .. } => {
                    FrontendEvent::StateChanged {
                        revision: snapshot_revision.clone().expect("state revision"),
                    }
                }
                ApplicationEvent::OperationFinished { id, outcome } => {
                    FrontendEvent::OperationFinished {
                        operation: OperationId::from_internal(id),
                        outcome: outcome.into(),
                    }
                }
                ApplicationEvent::EventGap => {
                    resync_required = true;
                    FrontendEvent::EventGap
                }
                ApplicationEvent::RuntimeStopped => FrontendEvent::RuntimeStopped,
            };
            envelopes.push(EventEnvelope {
                api_version: APPLICATION_API_VERSION,
                runtime_instance_id: self.api.runtime_instance_id(),
                sequence: EventSeq::from_u64(sequenced.sequence),
                snapshot_revision,
                event,
            });
        }
        Ok(EventBatch {
            subscription_id: self.id(),
            cursor: self.cursor(),
            events: envelopes,
            resync_required,
        })
    }
}

impl Drop for EventSubscription {
    fn drop(&mut self) {
        self.api.handle.unsubscribe_events(self.id);
    }
}
