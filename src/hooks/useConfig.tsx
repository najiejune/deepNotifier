import { useState, useEffect, useCallback, useMemo, createContext, useContext } from "react";
import { api } from "@/lib/tauri";
import type { AppConfig } from "@/types";

const defaultConfig: AppConfig = {
  general: { language: "en", run_on_startup: false, minimize_to_tray: true, close_to_tray: true },
  webhook: { enabled: true, port: 3927, secret: "", github_events: [], gitlab_events: [], bitbucket_events: ["repo:push", "pullrequest:created", "pullrequest:updated", "pullrequest:approved", "pullrequest:merged", "repo:refs_changed", "pr:opened", "pr:modified", "pr:reviewer_approved", "pr:merged", "pr:declined"], custom_enabled: false, custom_title_path: "title", custom_body_path: "body", custom_severity: "Info" },
  poll: { enabled: false, endpoints: [] },
  notification: { sound_enabled: false, sound_file: "ping", sound_volume: 0.7, tts_enabled: false, tts_engine: "system", marquee_enabled: false, tray_enabled: true, max_history: 2000, toast_info_secs: 10, toast_warning_secs: 10, toast_critical_secs: 0 },
  notification_handling: {
    enabled: true,
    default_rule_initialized: true,
    terminal: "system",
    rules: [{
      id: "default-deepreivew",
      name: "deepReview",
      enabled: true,
      tags: ["deepReview", "cli_handle"],
      cli_id: "",
      prompt_template: "",
    }],
    project_mappings: [],
  },
  dnd: { enabled: false, schedules: [] },
  timer: { pomodoro_work_mins: 25, pomodoro_short_break_mins: 1, pomodoro_long_break_mins: 0, pomodoro_rounds: 4, pomodoro_sound_file: "chime", auto_start_break: false, auto_start_work: false },
  marquee: { style: "minimal", position: "Top", speed: 100, height: 52, font_size: 16, font_family: "'Noto Sans SC', sans-serif", bg_color: "#090a0d", text_color: "#f5f5f2", opacity: 0.76, duration_secs: 30, tracks: 2 },
  hook: { enabled: false, cli_tools: [], approval_timeout_secs: 120, show_project_name: false, show_prompt: true, on_stop_popup: true, on_stop_sound: false, stop_sound_file: "klaudio-minimal-zen-stop", on_stop_marquee: false, on_notification_popup: true, on_notification_sound: false, notification_sound_file: "klaudio-sci-fi-terminal-notification", on_notification_marquee: false, approval_timeout_enabled: false, approval_timeout_popup_enabled: true, approval_timeout_sound_enabled: false, approval_timeout_sound_file: "klaudio-retro-8bit-notification", approval_timeout_marquee_enabled: false, reminder_states: {} },
  todo: { auto_add: true, pull_enabled: false, pull_endpoints: [], push_enabled: false, push_port: 3928 },
  server: { endpoints: [], auto_connect: true, push_provider: "firebase", push_token: "" },
};

interface ConfigCtx {
  config: AppConfig;
  loading: boolean;
  save: (c: AppConfig) => Promise<void>;
  update: <K extends keyof AppConfig>(section: K, value: AppConfig[K]) => void;
  reset: () => Promise<void>;
  reload: () => Promise<void>;
}

const ConfigContext = createContext<ConfigCtx>({
  config: defaultConfig,
  loading: true,
  save: async () => {},
  update: () => {},
  reset: async () => {},
  reload: async () => {},
});

export function ConfigProvider({ children }: { children: React.ReactNode }) {
  const [config, setConfig] = useState<AppConfig>(defaultConfig);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    let cancelled = false;
    // Retry on failure: in dev mode the webview can reload while the Rust
    // side is still restarting, and a single failed get_config would
    // otherwise silently stick the UI on the default (English) config.
    const load = (attempt: number) => {
      api
        .getConfig()
        .then((c) => {
          if (!cancelled) {
            setConfig(c);
            setLoading(false);
          }
        })
        .catch((e) => {
          console.warn("get_config failed, retrying:", e);
          if (cancelled) return;
          if (attempt < 6) {
            setTimeout(() => load(attempt + 1), 400);
          } else {
            setLoading(false);
          }
        });
    };
    load(0);
    return () => {
      cancelled = true;
    };
  }, []);

  const save = useCallback(async (c: AppConfig) => {
    await api.saveConfig(c);
    setConfig(c);
  }, []);

  const update = useCallback(
    <K extends keyof AppConfig>(section: K, value: AppConfig[K]) => {
      setConfig((prev) => {
        const next = { ...prev, [section]: value };
        api.saveConfig(next).catch((e) => {
          // Surface persistence failures instead of letting frontend state
          // and disk silently diverge.
          console.error("save_config failed", e);
        });
        return next;
      });
    },
    [],
  );

  const reset = useCallback(async () => {
    const c = await api.resetConfig();
    setConfig(c);
  }, []);

  // Background refresh — keeps the frontend copy in sync with values the
  // backend changes on its own (e.g. the server section's device_id).
  const reload = useCallback(async () => {
    try {
      const c = await api.getConfig();
      setConfig(c);
    } catch {
      // keep the current config on failure
    }
  }, []);

  const ctx = useMemo<ConfigCtx>(
    () => ({ config, loading, save, update, reset, reload }),
    [config, loading, save, update, reset, reload],
  );

  return (
    <ConfigContext.Provider value={ctx}>
      {children}
    </ConfigContext.Provider>
  );
}

export function useConfig() {
  return useContext(ConfigContext);
}
