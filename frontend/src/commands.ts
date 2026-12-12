// UserCommand subset used by the operator. Unit variants omit params.
export type Favorite = { name: string; address: string };
export type Protocol = 'auto' | 'sip' | 'h323';
type Limits = { max_parallel: number; rate_mbit: number };
type Scene = 'clock' | 'timer' | 'background';
export interface Commands {
  add_materials: { files: { path: string }[] };
  remove_material: { material_id: string };
  rename_material: { material_id: string; name: string };
  move_material: { material_id: string; up: boolean };
  set_material_repeat: { material_id: string; repeat: boolean };
  prepare_material: { material_id: string };
  retry_material_preparation: { material_id: string };
  cancel_material_preparation: { material_id: string };
  select_preview_material: { material_id: string | null };
  prepare_raster: { material_id: string };
  cancel_raster_preparation: void;
  new_event: void;
  open_event: { path: string; fallback_path: string | null };
  save_event: void;
  save_event_as: { path: string };
  close_event: void;
  start_show: { material_id: string };
  set_agent_show_enabled: { agent_id: string; enabled: boolean };
  set_all_agents_show_enabled: { enabled: boolean };
  close_show: void;
  force_finish: void;
  next: void;
  previous: void;
  go_to_slide: { slide: number };
  synchronize: void;
  restore_all: void;
  restore_device: { agent_id: string };
  set_chairman: { agent_id: string };
  cancel_chairman: void;
  capture_control: void;
  discard_recovery: void;
  continue_recovery: { finish: boolean };
  set_target_selected: { agent_id: string; selected: boolean };
  select_all_targets: { agent_ids: string[]; selected: boolean };
  set_display_mode: { agent_id: string; mode: 'native' | 'raster'; active: boolean };
  open_standalone: { material_id: string };
  close_standalone: void;
  reopen_standalone: void;
  set_local_playback_enabled: { enabled: boolean };
  video_control: {
    agent_id: string | null;
    control:
      | 'start'
      | 'pause'
      | 'resume'
      | 'stop'
      | 'restart'
      | { set_muted: { muted: boolean } }
      | { seek: { seconds: number } };
  };
  audio_add: { tracks: { path: string }[] };
  audio_remove: { track_id: string };
  audio_move: { track_id: string; up: boolean };
  audio_clear: void;
  audio_play: { track_id: string };
  audio_insert: { track_id: string };
  audio_end_insert: void;
  audio_toggle: void;
  audio_stop: void;
  audio_next: void;
  audio_previous: void;
  audio_seek: { seconds: number };
  audio_set_mode: { list: boolean; repeat: boolean };
  audio_set_volume: { volume: number };
  show_scene: { kind: Scene };
  close_scene: void;
  set_local_scene: { screen: Scene };
  set_timer: { countdown: boolean; seconds: number };
  run_timer: { run: boolean };
  reset_timer: void;
  start_fleet: { input: { sync: Limits } };
  stop_fleet: void;
  forget_agent: { agent_id: string };
  rename_agent: { agent_id: string; name: string };
  start_sync: { limits: Limits };
  stop_sync: void;
  retry_sync: void;
  set_sync_limits: { limits: Limits };
  recheck_raster: {
    agent_id: string;
    material_key: string;
    profile: string;
    export_version: number;
    slide: number;
  };
  offline_export: {
    destination: string;
    material_ids: string[];
    include_original: boolean;
    include_raster: boolean;
  };
  cancel_offline_export: { generation: string | null };
  vinteo_connect: void;
  vinteo_disconnect: void;
  vinteo_check_once: void;
  vinteo_call: { address: string };
  vinteo_hang_up: void;
  vinteo_acknowledge: void;
  vinteo_set_enabled: { enabled: boolean };
  vinteo_set_protocol: { protocol: Protocol };
  vinteo_save_favorite: { original: Favorite | null; favorite: Favorite };
  vinteo_remove_favorite: { favorite: Favorite };
  vinteo_clear_credentials: void;
}
