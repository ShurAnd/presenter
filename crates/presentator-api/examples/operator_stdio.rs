//! Test-only stdio adapter for frontend/scripts/operator-runtime.py.
//! No HTTP listener, WebView, credentials or hardware adapters.
use presentator_api::{ApiResult, ApplicationRuntimeOwner, UserWorkflowAdapter};
use presentator_application::{probe::probe_dependencies, runtime::ApplicationHandle};
use presentator_core::AppMode;
use serde_json::{json, Value};
use std::io::{self, BufRead};
use std::path::PathBuf;
use std::sync::Arc;

struct Adapter(PathBuf);
impl UserWorkflowAdapter for Adapter {
    fn slides_root(&self) -> ApiResult<PathBuf> {
        Ok(self.0.clone())
    }
}

fn main() {
    let dir = std::env::temp_dir().join(format!("operator-gui-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let owner = ApplicationRuntimeOwner::new();
    let api = owner
        .start_with(Arc::new(Adapter(dir.clone())), || {
            ApplicationHandle::start(
                AppMode::Controller,
                None,
                Arc::new(|| {}),
                probe_dependencies(&dir),
            )
        })
        .unwrap();
    let mut subscriptions = std::collections::BTreeMap::new();
    for line in io::stdin().lock().lines() {
        let v: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let args = &v[1];
        let key = args["subscriptionId"].as_str().unwrap_or_default();
        let output = match v[0].as_str().unwrap() {
            "snapshot_and_subscribe" => {
                let (s, sub) = api.snapshot_and_subscribe(256).unwrap();
                let result = json!({"snapshot":s,"subscription_id":sub.id(),"cursor":sub.cursor()});
                subscriptions.insert(result["subscription_id"].as_str().unwrap().to_string(), sub);
                result
            }
            "poll_events" => json!(subscriptions.get_mut(key).unwrap().poll(64).unwrap()),
            "unsubscribe_events" => json!(subscriptions.remove(key).is_some()),
            "snapshot" => json!(api.snapshot()),
            "lifecycle_status" => json!(api.lifecycle_status()),
            "submit_command" => json!(api
                .submit(serde_json::from_value(args["request"].clone()).unwrap())
                .unwrap()),
            "command_result" => json!(api
                .command_result(serde_json::from_value(args["request"].clone()).unwrap())
                .unwrap()),
            _ => panic!("unexpected test request"),
        };
        println!("RESULT {output}");
    }
    api.request_shutdown();
    for _ in 0..100 {
        if api.lifecycle_status().confirmed_stopped {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let status = api.lifecycle_status();
    eprintln!(
        "stopped={} resources_confirmed={}",
        status.confirmed_stopped, status.shutdown_confirmed
    );
    assert!(status.confirmed_stopped);
    std::fs::remove_dir_all(dir).unwrap();
}
