//! Bounded event subscriptions for the versioned Tauri bridge. Frontend polls
//! batches; a slow WebView never blocks Application Runtime. Missing sequences
//! surface as EventGap and the frontend performs a full snapshot resync.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use presentator_api::events::{EventBatch, EventSubscription};
use presentator_api::{ApiError, ApiErrorCode, ApiResult, ApplicationSnapshotDto};
use serde::Serialize;

const MAX_SUBSCRIPTIONS: usize = 16;

#[derive(Clone, Debug, Serialize)]
pub struct SubscriptionStart {
    pub snapshot: ApplicationSnapshotDto,
    pub subscription_id: presentator_api::SubscriptionId,
    pub cursor: presentator_api::EventSeq,
}

#[derive(Default)]
pub struct EventRegistry {
    subscriptions: Mutex<BTreeMap<String, EventSubscription>>,
}

impl EventRegistry {
    pub fn subscribe(
        &self,
        api: &Arc<presentator_api::ApplicationApi>,
        capacity: usize,
    ) -> ApiResult<SubscriptionStart> {
        let mut subscriptions = match self.subscriptions.lock() {
            Ok(subscriptions) => subscriptions,
            Err(error) => error.into_inner(),
        };
        if subscriptions.len() >= MAX_SUBSCRIPTIONS {
            return Err(ApiError::new(
                ApiErrorCode::OperationLimit,
                "слишком много активных event subscriptions",
            ));
        }
        let (snapshot, subscription) = api.snapshot_and_subscribe(capacity)?;
        let id = subscription.id();
        let cursor = subscription.cursor();
        subscriptions.insert(id.to_string(), subscription);
        Ok(SubscriptionStart {
            snapshot,
            subscription_id: id,
            cursor,
        })
    }

    pub fn poll(&self, subscription_id: &str, limit: usize) -> ApiResult<EventBatch> {
        let mut subscriptions = match self.subscriptions.lock() {
            Ok(subscriptions) => subscriptions,
            Err(error) => error.into_inner(),
        };
        let subscription = subscriptions.get_mut(subscription_id).ok_or_else(|| {
            ApiError::new(
                ApiErrorCode::UnknownSubscription,
                "event subscription закрыта или принадлежит другой window",
            )
        })?;
        subscription.poll(limit)
    }

    pub fn unsubscribe(&self, subscription_id: &str) -> bool {
        match self.subscriptions.lock() {
            Ok(mut subscriptions) => subscriptions.remove(subscription_id).is_some(),
            Err(error) => error.into_inner().remove(subscription_id).is_some(),
        }
    }

    pub fn clear(&self) -> usize {
        match self.subscriptions.lock() {
            Ok(mut subscriptions) => {
                let count = subscriptions.len();
                subscriptions.clear();
                count
            }
            Err(error) => {
                let mut subscriptions = error.into_inner();
                let count = subscriptions.len();
                subscriptions.clear();
                count
            }
        }
    }
}
