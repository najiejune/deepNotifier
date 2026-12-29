import type { NotificationEvent, NotificationHandlingRule, NotificationTerminal } from "@/types";

export const HANDLING_CLI_IDS: Record<string, string> = {
  "Claude Code": "claude",
  OpenCode: "opencode",
  Codex: "codex",
  Kiro: "kiro",
  CodeBuddy: "codebuddy",
  WorkBuddy: "workbuddy",
  Qoder: "qoder",
  "Gemini CLI": "gemini",
  Antigravity: "antigravity",
  "Kimi Code": "kimi",
  DeepSeek: "deepseek",
};

export const isWindowsPlatform = () => navigator.platform.toLowerCase().includes("win");

export function terminalOptions(
  systemLabel: string,
  cmdLabel: string,
  unavailableLabel: string,
  terminals?: NotificationTerminal[],
) {
  if (!isWindowsPlatform()) return [{ value: "system", label: systemLabel }];
  const availability = new Map(terminals?.map((terminal) => [terminal.id, terminal.available]));
  return [
    { value: "system", label: systemLabel },
    { value: "windows-terminal", label: "Windows Terminal" },
    { value: "cmd", label: cmdLabel },
    { value: "powershell", label: "PowerShell" },
  ].map((option) => {
    const disabled = availability.get(option.value) === false;
    return {
      ...option,
      disabled,
      label: disabled ? `${option.label} (${unavailableLabel})` : option.label,
    };
  });
}

const normalize = (value?: string) => value?.trim().toLowerCase() || "";

export function notificationSourceKey(event: NotificationEvent): string {
  const source = event.source;
  if (typeof source !== "object") return source.toLowerCase();
  if ("Hook" in source) {
    return `hook:${HANDLING_CLI_IDS[source.Hook.cli_name] || normalize(source.Hook.cli_name)}`;
  }
  return `poll:${normalize(source.Poll.endpoint_name)}`;
}

export function matchedHandlingRule(
  rules: NotificationHandlingRule[],
  event: NotificationEvent,
): NotificationHandlingRule | undefined {
  const source = notificationSourceKey(event);
  const tags = [...(event.tag ? [event.tag] : []), ...(event.tags || [])].map(normalize);
  return rules.find((rule) => {
    if (!rule.enabled) return false;
    const expectedSource = normalize(rule.source);
    if (expectedSource && expectedSource !== source) {
      const categoryMatch =
        (expectedSource === "hook" && source.startsWith("hook:")) ||
        (expectedSource === "poll" && source.startsWith("poll:"));
      if (!categoryMatch) return false;
    }
    if (normalize(rule.event_type) && normalize(rule.event_type) !== normalize(event.event_type)) return false;
    if (normalize(rule.project)) {
      const expected = normalize(rule.project);
      if (normalize(event.project?.source_id) !== expected && normalize(event.project?.name) !== expected) return false;
    }
    if (rule.tags.length > 0 && !rule.tags.some((tag) => tags.includes(normalize(tag)))) return false;
    return true;
  });
}
