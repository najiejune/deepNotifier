export type HttpMethod = "GET" | "POST";
export type WeekDay = "Mon" | "Tue" | "Wed" | "Thu" | "Fri" | "Sat" | "Sun";
export type Severity = "Info" | "Warning" | "Critical";
export type TimerMode = "countdown" | "pomodoro";
export type TimerStatus = "idle" | "running" | "paused" | "completed";
export type TtsEngine = "system" | "kokoro";

export interface AppInfo {
  version: string;
}

export interface KokoroPackageStatus {
  installed: boolean;
  downloading: boolean;
  installing: boolean;
  downloaded_bytes: number;
  total_bytes: number;
  error: string | null;
}
export type PomodoroPhase = "work" | "short_break" | "long_break";
export type MarqueePosition = "Top" | "Bottom";
export type MarqueeStyle =
  | "neon"
  | "cream"
  | "minimal"
  | "game"
  | "chinese"
  | "playful"
  | "pixel"
  | "glass"
  | "newspaper"
  | "botanical"
  | "industrial"
  | "starry"
  | "ink"
  | "azure"
  | "moonwindow";

export type NotificationSource =
  | "GitHub"
  | "GitLab"
  | "Bitbucket"
  | "Custom"
  | { Poll: { endpoint_name: string } }
  | "Timer"
  | "Pomodoro"
  | "System"
  | { Hook: { cli_name: string } };

export interface PollEndpoint {
  id: string;
  name: string;
  url: string;
  interval_secs: number;
  timeout_secs: number;
  method: HttpMethod;
  headers: Record<string, string>;
  body?: string;
  enabled: boolean;
}

export interface DndSchedule {
  id: string;
  name: string;
  start_time: string;
  end_time: string;
  days: WeekDay[];
  enabled: boolean;
}

export interface GeneralConfig {
  language: string;
  run_on_startup: boolean;
  minimize_to_tray: boolean;
  close_to_tray: boolean;
}

export interface WebhookConfig {
  enabled: boolean;
  port: number;
  secret: string;
  github_events: string[];
  gitlab_events: string[];
  bitbucket_events: string[];
  custom_enabled: boolean;
  custom_title_path: string;
  custom_body_path: string;
  custom_severity: string;
}

export interface PollConfig {
  enabled: boolean;
  endpoints: PollEndpoint[];
}

export interface NotificationConfig {
  sound_enabled: boolean;
  sound_file: string;
  sound_volume: number;
  tts_enabled: boolean;
  tts_engine: TtsEngine;
  marquee_enabled: boolean;
  tray_enabled: boolean;
  max_history: number;
  /** Toast card on-screen seconds per severity. 0 = sticky (manual close). */
  toast_info_secs: number;
  toast_warning_secs: number;
  toast_critical_secs: number;
}

export interface DndConfig {
  enabled: boolean;
  schedules: DndSchedule[];
}

export interface TimerConfig {
  pomodoro_work_mins: number;
  pomodoro_short_break_mins: number;
  pomodoro_long_break_mins: number;
  pomodoro_rounds: number;
  pomodoro_sound_file: string;
  auto_start_break: boolean;
  auto_start_work: boolean;
}

export interface MarqueeConfig {
  style: MarqueeStyle;
  position: MarqueePosition;
  speed: number;
  height: number;
  font_size: number;
  font_family: string;
  bg_color: string;
  text_color: string;
  opacity: number;
  duration_secs: number;
  tracks: number;
}

export type TodoSource =
  | "Manual"
  | "Pull"
  | { Push: { remote_addr: string } };

export interface TodoItem {
  id: string;
  text: string;
  completed: boolean;
  due_date: string;
  created_at: string;
  source: TodoSource;
  pomodoro_count: number;
}

export interface TodoTimerConfig {
  workMins: number;
  shortBreakMins: number;
  longBreakMins: number;
  rounds: number;
}

export interface TodoPullEndpoint {
  id: string;
  name: string;
  enabled: boolean;
  url: string;
  interval_secs: number;
  method: HttpMethod;
  headers: Record<string, string>;
  body?: string;
}

export interface TodoConfig {
  auto_add: boolean;
  pull_enabled: boolean;
  pull_endpoints: TodoPullEndpoint[];
  push_enabled: boolean;
  push_port: number;
}

export type HookStatus = "NotInstalled" | "Installed" | { Error: string };

export interface CliToolConfig {
  id: string;
  name: string;
  enabled: boolean;
  install_status: HookStatus;
  config_path?: string;
}

export interface CliReminderState {
  notified: boolean;
  never_remind: boolean;
  snoozed_until: string | null;
}

export interface HookConfig {
  enabled: boolean;
  cli_tools: CliToolConfig[];
  approval_timeout_secs: number;
  show_project_name: boolean;
  show_prompt: boolean;
  // Shared hook notification settings
  on_stop_popup: boolean;
  on_stop_sound: boolean;
  stop_sound_file: string;
  on_stop_marquee: boolean;
  on_notification_popup: boolean;
  on_notification_sound: boolean;
  notification_sound_file: string;
  on_notification_marquee: boolean;
  approval_timeout_enabled: boolean;
  approval_timeout_popup_enabled: boolean;
  approval_timeout_sound_enabled: boolean;
  approval_timeout_sound_file: string;
  approval_timeout_marquee_enabled: boolean;
  reminder_states: Record<string, CliReminderState>;
}

export interface CliStatus {
  cli_id: string;
  cli_installed: boolean;
  hook_installed: HookStatus;
}

export interface HookInstallResult {
  cli_id: string;
  success: boolean;
  message: string;
  config_path: string;
  events_injected: string[];
}

export type ServerConnState = "offline" | "connecting" | "online";

export type ServerAuthMethod = "basic";
export type ServerAuthRequiredReason = "token_expired" | "token_revoked" | "unauthorized";

export interface ServerEndpoint {
  id: string;
  server_url: string;
  auth_method: ServerAuthMethod;
  device_id: string;
  ws_token: string;
  ws_token_expires_at: string;
  username: string;
  display_name: string;
  tls_ca_pem: string;
  tls_ca_name: string;
}

export interface ServerConfig {
  endpoints: ServerEndpoint[];
  auto_connect: boolean;
  push_provider: string;
  push_token: string;
}

export interface GeneratedCertificateBundle {
  ca_certificate: string;
  server_certificate: string;
  server_key: string;
}

export interface ServerAuthChallenge {
  server_id: string;
  auth_method: ServerAuthMethod;
  reason?: ServerAuthRequiredReason | null;
}

export interface ServerStatus {
  server_id: string;
  state: ServerConnState;
  server_url: string;
  device_id: string;
  username: string;
  display_name: string;
  last_error: string | null;
  auth_challenge?: ServerAuthChallenge | null;
}

export interface NotificationHandlingRule {
  id: string;
  name: string;
  enabled: boolean;
  source?: string;
  project?: string;
  event_type?: string;
  tags: string[];
  cli_id: string;
  prompt_template: string;
}

export interface NotificationProjectMapping {
  source: string;
  project: string;
  path: string;
  last_used_at: string;
}

export interface NotificationHandlingConfig {
  enabled: boolean;
  default_rule_initialized: boolean;
  default_cli_id?: string;
  terminal: string;
  rules: NotificationHandlingRule[];
  project_mappings: NotificationProjectMapping[];
}

export interface CliHandlingOption {
  id: string;
  name: string;
}

export interface NotificationHandlingOptions {
  enabled: boolean;
  cli_tools: CliHandlingOption[];
  default_cli_id?: string;
  matched_rule?: NotificationHandlingRule;
  project?: NotificationProject;
  prompt: string;
  rule_error?: string;
}

export interface CliProjectCandidate {
  name: string;
  path: string;
  last_used_at?: string;
  source: string;
}

export interface NotificationTerminal {
  id: string;
  available: boolean;
}

export interface AppConfig {
  general: GeneralConfig;
  webhook: WebhookConfig;
  poll: PollConfig;
  notification: NotificationConfig;
  notification_handling: NotificationHandlingConfig;
  dnd: DndConfig;
  timer: TimerConfig;
  marquee: MarqueeConfig;
  todo: TodoConfig;
  hook: HookConfig;
  server: ServerConfig;
}

export interface TodoEvent {
  id: string;
  text: string;
  due_date: string;
  completed?: boolean;
}

export interface NotificationDeviceState {
  opened_at?: string;
  closed_at?: string;
  popup_shown?: boolean;
}

export interface NotificationFieldStyle {
  color?: string;
  background_color?: string;
}

export interface NotificationDisplayStyles {
  type?: NotificationFieldStyle;
  title?: NotificationFieldStyle;
  tag?: NotificationFieldStyle;
  description?: NotificationFieldStyle;
  body?: NotificationFieldStyle;
}

export interface NotificationProject {
  name?: string;
  source_id?: string;
  path?: string;
}

export interface NotificationHandlingState {
  opened_at: string;
  cli_id: string;
  project_path: string;
}

export interface NotificationEvent {
  id: string;
  source: NotificationSource;
  event_type: string;
  type?: string;
  title: string;
  tag?: string;
  tags?: string[];
  description?: string;
  body: string;
  severity: Severity;
  timestamp: string;
  raw_payload?: unknown;
  url?: string;
  todo?: TodoEvent;
  expires_at?: string;
  project?: NotificationProject;
  handling_prompt?: string;
  handling_state?: NotificationHandlingState;
  device_state?: NotificationDeviceState;
  styles?: NotificationDisplayStyles;
}

export interface TimerState {
  mode: TimerMode;
  status: TimerStatus;
  remaining_secs: number;
  total_secs: number;
  pomodoro_round: number;
  pomodoro_phase?: PomodoroPhase;
  started_at?: string;
  phase_ends_at?: string;
  current_task_id?: string;
}
