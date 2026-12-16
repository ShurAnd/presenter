use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FleetCertificateDto {
    pub controller_id: String,
    pub fingerprint: String,
    pub not_after: String,
    pub indefinite: bool,
    pub days_left: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FleetInviteDto {
    pub id: String,
    pub name: String,
    pub issued_at: u64,
    pub expires_at: Option<u64>,
    pub max_registrations: u32,
    pub used: u32,
    pub pending: usize,
    pub require_approval: bool,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FleetPendingDeviceDto {
    pub request_id: String,
    pub code: String,
    pub agent_id: String,
    pub name: String,
    pub invite_name: String,
    pub expires_at: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FleetTrustedDeviceDto {
    pub agent_id: String,
    pub name: String,
    pub online: bool,
    pub blocked: bool,
    pub operator_disconnected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FleetSetupSnapshot {
    pub server_running: bool,
    pub server_address: String,
    pub server_error: String,
    pub listen: String,
    pub port: u16,
    pub advertised_address: String,
    pub local_ipv4: Vec<String>,
    pub controller_name: String,
    pub invitation_name: String,
    pub expiry_hours: Option<u64>,
    pub max_registrations: u32,
    pub manual_approval: bool,
    pub connected_agents: usize,
    pub certificate: Option<FleetCertificateDto>,
    pub identity_error: Option<String>,
    pub invites: Vec<FleetInviteDto>,
    pub pending: Vec<FleetPendingDeviceDto>,
    pub trusted: Vec<FleetTrustedDeviceDto>,
    pub message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FleetEnrollmentExportInput {
    pub controller_name: String,
    pub invitation_name: String,
    pub advertised_address: String,
    pub expiry_hours: Option<u64>,
    pub max_registrations: u32,
    pub loopback_ack: bool,
    pub destination: Option<PathBuf>,
    pub copy_to_clipboard: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "params", rename_all = "snake_case")]
pub enum FleetSetupCommand {
    SaveServer {
        listen: String,
        port: u16,
        advertised_address: String,
    },
    SetManualApproval {
        manual: bool,
    },
    ExportEnrollment {
        input: FleetEnrollmentExportInput,
    },
    RevokeInvite {
        invite_id: String,
    },
    RevokeAllInvites {
        confirmed: bool,
    },
    ApprovePending {
        request_id: String,
        name: Option<String>,
    },
    RejectPending {
        request_id: String,
    },
    RenameDevice {
        agent_id: String,
        name: String,
    },
    SetDeviceBlocked {
        agent_id: String,
        blocked: bool,
    },
    RemoveDevice {
        agent_id: String,
        confirmed: bool,
    },
    ReplaceCertificate {
        confirmed: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FleetSetupOutcome {
    pub message: String,
    pub snapshot: FleetSetupSnapshot,
}
