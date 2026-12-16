export interface FleetCertificate {
  controller_id: string;
  fingerprint: string;
  not_after: string;
  indefinite: boolean;
  days_left?: number;
}

export interface FleetInvite {
  id: string;
  name: string;
  issued_at: number;
  expires_at?: number;
  max_registrations: number;
  used: number;
  pending: number;
  require_approval: boolean;
  state: string;
}

export interface FleetPendingDevice {
  request_id: string;
  code: string;
  agent_id: string;
  name: string;
  invite_name: string;
  expires_at: number;
}

export interface FleetTrustedDevice {
  agent_id: string;
  name: string;
  online: boolean;
  blocked: boolean;
  operator_disconnected: boolean;
}

export interface FleetSetupSnapshot {
  server_running: boolean;
  server_address: string;
  server_error: string;
  listen: string;
  port: number;
  advertised_address: string;
  local_ipv4: string[];
  controller_name: string;
  invitation_name: string;
  expiry_hours?: number;
  max_registrations: number;
  manual_approval: boolean;
  connected_agents: number;
  certificate?: FleetCertificate;
  identity_error?: string;
  invites: FleetInvite[];
  pending: FleetPendingDevice[];
  trusted: FleetTrustedDevice[];
  message?: string;
}

export interface FleetEnrollmentExportInput {
  controller_name: string;
  invitation_name: string;
  advertised_address: string;
  expiry_hours?: number;
  max_registrations: number;
  loopback_ack: boolean;
  destination?: string;
  copy_to_clipboard: boolean;
}

export type FleetSetupCommand =
  | { type: 'save_server'; params: { listen: string; port: number; advertised_address: string } }
  | { type: 'set_manual_approval'; params: { manual: boolean } }
  | { type: 'export_enrollment'; params: { input: FleetEnrollmentExportInput } }
  | { type: 'revoke_invite'; params: { invite_id: string } }
  | { type: 'revoke_all_invites'; params: { confirmed: boolean } }
  | { type: 'approve_pending'; params: { request_id: string; name?: string } }
  | { type: 'reject_pending'; params: { request_id: string } }
  | { type: 'rename_device'; params: { agent_id: string; name: string } }
  | { type: 'set_device_blocked'; params: { agent_id: string; blocked: boolean } }
  | { type: 'remove_device'; params: { agent_id: string; confirmed: boolean } }
  | { type: 'replace_certificate'; params: { confirmed: boolean } };

export interface FleetSetupOutcome {
  message: string;
  snapshot: FleetSetupSnapshot;
}
