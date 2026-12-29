import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { AppConfig, AppInfo, CliProjectCandidate, CliStatus, GeneratedCertificateBundle, KokoroPackageStatus, NotificationEvent, NotificationHandlingConfig, NotificationHandlingOptions, NotificationProject, NotificationTerminal, ServerAuthChallenge, ServerAuthMethod, ServerStatus, TimerState, TodoItem, HookInstallResult } from "@/types";

export const api = {
  getConfig: () => invoke<AppConfig>("get_config"),
  saveConfig: (config: AppConfig) => invoke<void>("save_config", { config }),
  resetConfig: () => invoke<AppConfig>("reset_config"),
  getAppInfo: () => invoke<AppInfo>("get_app_info"),
  mainWindowReady: () => invoke<void>("main_window_ready"),
  openUserGuide: (language: string) =>
    invoke<void>("open_user_guide", { language }),
  openProtocolV1: (language: string) =>
    invoke<void>("open_protocol_v1", { language }),

  getNotifications: (limit?: number) =>
    invoke<NotificationEvent[]>("get_notifications", { limit }),
  clearNotifications: () => invoke<number>("clear_notifications"),
  clearNotificationsBefore: (olderThanDays: number) =>
    invoke<number>("clear_notifications_before", { olderThanDays }),
  previewCliAlert: (eventType: "stop" | "notification" | "posttooluse", title: string, body: string) =>
    invoke<void>("cli_alert_preview", { eventType, title, body }),
  notificationHandlingOptions: (event: NotificationEvent) =>
    invoke<NotificationHandlingOptions>("notification_handling_options", { event }),
  notificationCliProjectCandidates: (cliId: string) =>
    invoke<CliProjectCandidate[]>("notification_cli_project_candidates", { cliId }),
  notificationTerminals: () => invoke<NotificationTerminal[]>("notification_terminals"),
  openNotificationCli: (event: NotificationEvent, cliId: string, project: NotificationProject, terminal?: string) =>
    invoke<NotificationEvent>("open_notification_cli", { event, cliId, project, terminal }),
  clearNotificationProjectMapping: (source: string, project: string) =>
    invoke<NotificationHandlingConfig>("clear_notification_project_mapping", { source, project }),

  stopTimer: () => invoke<TimerState>("stop_timer"),
  pauseTimer: () => invoke<TimerState>("pause_timer"),
  resumeTimer: () => invoke<TimerState>("resume_timer"),
  getTimerState: () => invoke<TimerState>("get_timer_state"),
  startPomodoro: (opts?: {
    work_mins?: number;
    short_break_mins?: number;
    long_break_mins?: number;
    rounds?: number;
    todo_id?: string;
  }) =>
    invoke<TimerState>("start_pomodoro", {
      workMins: opts?.work_mins ?? null,
      shortBreakMins: opts?.short_break_mins ?? null,
      longBreakMins: opts?.long_break_mins ?? null,
      rounds: opts?.rounds ?? null,
      todoId: opts?.todo_id ?? null,
    }),

  toggleDnd: () => invoke<boolean>("toggle_dnd"),
  getDndStatus: () => invoke<boolean>("get_dnd_status"),

  showMarquee: (text: string) => invoke<void>("show_marquee", { text }),
  previewMarquee: (text: string) => invoke<void>("preview_marquee", { text }),
  hideMarquee: () => invoke<void>("hide_marquee"),
  refreshMarqueeConfig: () => invoke<void>("refresh_marquee_config"),

  getTodos: () => invoke<TodoItem[]>("get_todos"),
  addTodo: (text: string, dueDate?: string) =>
    invoke<TodoItem>("add_todo", { text, dueDate }),
  updateTodo: (id: string, text: string, dueDate?: string) =>
    invoke<TodoItem>("update_todo", { id, text, dueDate }),
  toggleTodo: (id: string) => invoke<void>("toggle_todo", { id }),
  deleteTodo: (id: string) => invoke<void>("delete_todo", { id }),
  importPomodoroCounts: (counts: Record<string, number>) =>
    invoke<void>("import_pomodoro_counts", { counts }),

  getHostIp: () => invoke<string>("get_host_ip"),
  getWanIp: () => invoke<string>("get_wan_ip"),

  listSounds: () => invoke<string[]>("list_sounds"),
  importSound: (path: string) => invoke<string>("import_sound", { path }),
  previewSound: (soundFile: string) => invoke<void>("preview_sound", { soundFile }),
  previewTts: (text: string) => invoke<void>("preview_tts", { text }),
  getKokoroPackageStatus: () => invoke<KokoroPackageStatus>("get_kokoro_package_status"),
  downloadKokoroPackage: () => invoke<KokoroPackageStatus>("download_kokoro_package"),

  previewToast: () => invoke<void>("toast_preview"),

  installHooks: (cliIds?: string[]) =>
    invoke<HookInstallResult[]>("install_hooks", { cliIds: cliIds ?? null }),
  uninstallHooks: (cliIds?: string[]) =>
    invoke<HookInstallResult[]>("uninstall_hooks", { cliIds: cliIds ?? null }),
  checkCliStatus: () =>
    invoke<CliStatus[]>("check_cli_status"),

  focusPendingPid: () => invoke<void>("focus_pending_pid"),

  getMobileServerStatus: () => invoke<ServerStatus[]>("mobile_server_status"),
  mobileServerAdd: (
    serverUrl: string,
    caPem: string | null,
    caName: string | null,
    certificatePath: string | null,
  ) =>
    invoke<ServerAuthChallenge>("mobile_server_add", { serverUrl, caPem, caName, certificatePath }),
  mobileServerUpdateUrl: (serverId: string, serverUrl: string) =>
    invoke<ServerAuthChallenge>("mobile_server_update_url", { serverId, serverUrl }),
  certificateGenerate: (host: string, caValidityDays: number, serverValidityDays: number) =>
    invoke<GeneratedCertificateBundle>("certificate_generate", { host, caValidityDays, serverValidityDays }),
  certificateExport: (path: string, contents: string, privateFile: boolean) =>
    invoke<void>("certificate_export", { path, contents, private: privateFile }),
  mobileServerSetCertificate: (serverId: string, certificatePath: string) =>
    invoke<void>("mobile_server_set_certificate", { serverId, certificatePath }),
  mobileServerClearCertificate: (serverId: string) =>
    invoke<void>("mobile_server_clear_certificate", { serverId }),
  mobileServerRegister: (serverId: string, username: string, password: string) =>
    invoke<void>("mobile_server_register", { serverId, username, password }),
  mobileServerConnect: (serverId: string, reauthenticate = false) =>
    invoke<ServerAuthMethod | null>("mobile_server_connect", { serverId, reauthenticate }),
  mobileServerDisconnect: (serverId: string) =>
    invoke<void>("mobile_server_disconnect", { serverId }),
  mobileServerUnregister: (serverId: string) =>
    invoke<void>("mobile_server_unregister", { serverId }),
  mobilePushTokenUpdate: (token: string, provider?: string) =>
    invoke<void>("mobile_push_token_update", { token, provider }),
  mobileNotificationFeedback: (
    eventId: string,
    action: "opened" | "closed",
    serverUrl?: string,
    occurredAt?: string,
  ) => invoke<void>("mobile_notification_feedback", { eventId, action, serverUrl, occurredAt }),
  getPendingNotificationFeedback: () =>
    invoke<{
      items: Array<{
        event_id: string;
        action: "opened" | "closed";
        server_url?: string;
        occurred_at?: string;
      }>;
    }>("getPendingNotificationFeedback"),

  // Debug / test
  debugFocusPid: (pid: number) =>
    invoke<{
      pid: number;
      direct_window_found: boolean;
      parent_chain: number[];
      window_found_via_parent: number | null;
      success: boolean;
    }>("debug_focus_pid", { pid }),
  debugGetPendingPid: () => invoke<number | null>("debug_get_pending_pid"),
};

export function onEvent<T>(
  event: string,
  handler: (payload: T) => void,
): Promise<UnlistenFn> {
  return listen<T>(event, (e) => handler(e.payload));
}
