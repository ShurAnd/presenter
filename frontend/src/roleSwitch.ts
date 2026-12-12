import { invoke } from '@tauri-apps/api/core';

export const ROLE_SWITCH_API_VERSION = 1;
export const ROLE_SWITCH_START_EVENT = 'presentator-role-switch-start';
export const ROLE_SWITCH_RESET_EVENT = 'presentator-role-switch-reset';

export type AppRole = 'controller' | 'agent';
export type RoleSwitchPhase = 'running' | 'stopping' | 'starting' | 'failed' | 'unconfirmed' | 'stopped';

export interface FrontendRole {
  role: AppRole;
  lifecycle: RoleSwitchPhase;
  runtime_instance_id: string | null;
  frontend_session_id: string;
  controller_api_version: number;
  agent_api_version: number;
}

export interface RoleSwitchStatus {
  api_version: number;
  operation_id: string;
  phase: RoleSwitchPhase;
  current_role: AppRole;
  target_role: AppRole | null;
  runtime_instance_id: string | null;
  previous_runtime_instance_id: string | null;
  frontend_session_id: string;
  error: string | null;
  unconfirmed: string[];
  cancellable: boolean;
}

export async function roleSwitchState(): Promise<RoleSwitchStatus> {
  return invoke<RoleSwitchStatus>('role_switch_state');
}

export async function requestRoleSwitch(targetRole: AppRole): Promise<RoleSwitchStatus> {
  const role = await invoke<FrontendRole>('frontend_role');
  if (!role.runtime_instance_id) throw new Error('Текущий Runtime ещё не готов');
  window.dispatchEvent(new CustomEvent(ROLE_SWITCH_START_EVENT));
  try {
    return await invoke<RoleSwitchStatus>('request_role_switch', {
      request: {
        api_version: ROLE_SWITCH_API_VERSION,
        frontend_session_id: role.frontend_session_id,
        runtime_instance_id: role.runtime_instance_id,
        target_role: targetRole,
      },
    });
  } catch (error) {
    const status = await roleSwitchState().catch(() => null);
    if (!status || status.phase === 'running') {
      window.dispatchEvent(new CustomEvent(ROLE_SWITCH_RESET_EVENT));
    }
    throw error;
  }
}

export async function exitAfterRoleSwitchFailure(): Promise<void> {
  await invoke('role_switch_exit');
}
