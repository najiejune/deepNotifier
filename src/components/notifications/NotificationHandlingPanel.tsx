import { useEffect, useMemo, useState } from "react";
import { open as openDirectoryDialog } from "@tauri-apps/plugin-dialog";
import { Check, Copy, ExternalLink, FolderOpen, Save, SquareTerminal } from "lucide-react";
import { Button } from "@/components/ui/Button";
import { Input } from "@/components/ui/Input";
import { Select } from "@/components/ui/Select";
import { useConfig } from "@/hooks/useConfig";
import { useI18n } from "@/i18n";
import { api } from "@/lib/tauri";
import { isWindowsPlatform, notificationSourceKey, terminalOptions } from "@/lib/notificationHandling";
import type {
  CliProjectCandidate,
  NotificationEvent,
  NotificationHandlingOptions,
  NotificationHandlingRule,
  NotificationProject,
  NotificationTerminal,
} from "@/types";

export function NotificationHandlingPanel({
  event,
  onOpened,
}: {
  event: NotificationEvent;
  onOpened?: (event: NotificationEvent) => void;
}) {
  const t = useI18n().notification.handling;
  const { config, update } = useConfig();
  const [options, setOptions] = useState<NotificationHandlingOptions>();
  const [candidates, setCandidates] = useState<CliProjectCandidate[]>([]);
  const [cliId, setCliId] = useState("");
  const [terminal, setTerminal] = useState(config.notification_handling.terminal || "system");
  const [terminals, setTerminals] = useState<NotificationTerminal[]>();
  const [project, setProject] = useState<NotificationProject>(event.project || {});
  const [prompt, setPrompt] = useState(event.handling_prompt || "");
  const [copied, setCopied] = useState(false);
  const [opening, setOpening] = useState(false);
  const [error, setError] = useState("");
  const [ruleSaved, setRuleSaved] = useState(false);

  useEffect(() => {
    let active = true;
    setError("");
    setCopied(false);
    setRuleSaved(false);
    api.notificationHandlingOptions(event).then((result) => {
      if (!active) return;
      setOptions(result);
      setCliId(result.default_cli_id || "");
      setProject(result.project || event.project || {});
      setPrompt(result.prompt);
      setError(result.rule_error || "");
    }).catch((reason) => setError(String(reason)));
    return () => { active = false; };
  }, [event]);

  useEffect(() => {
    let active = true;
    api.notificationTerminals().then((items) => {
      if (active) setTerminals(items);
    }).catch(() => {});
    return () => { active = false; };
  }, []);

  useEffect(() => {
    if (!cliId || !options?.cli_tools.some((tool) => tool.id === cliId)) {
      setCandidates([]);
      return;
    }
    let active = true;
    api.notificationCliProjectCandidates(cliId).then((items) => {
      if (active) setCandidates(items);
    }).catch(() => {
      if (active) setCandidates([]);
    });
    return () => { active = false; };
  }, [cliId, options?.cli_tools]);

  const projectName = useMemo(() => {
    if (project.name?.trim()) return project.name.trim();
    const path = project.path?.replace(/[\\/]+$/, "");
    return path?.split(/[\\/]/).pop() || "";
  }, [project.name, project.path]);

  const copyPrompt = async () => {
    try {
      await navigator.clipboard.writeText(prompt);
      setCopied(true);
      setError("");
    } catch (reason) {
      setError(String(reason));
    }
  };

  const chooseDirectory = async () => {
    const selected = await openDirectoryDialog({ directory: true, multiple: false });
    if (typeof selected === "string") {
      setProject((current) => ({ ...current, path: selected }));
    }
  };

  const openCli = async () => {
    if (!cliId || !project.path) return;
    setOpening(true);
    setError("");
    try {
      const resolved = { ...project, name: projectName || undefined };
      const updated = await api.openNotificationCli(event, cliId, resolved, terminal);
      onOpened?.(updated);
    } catch (reason) {
      setError(String(reason));
    } finally {
      setOpening(false);
    }
  };

  const saveRule = () => {
    if (!cliId) return;
    const rule: NotificationHandlingRule = {
      id: crypto.randomUUID(),
      name: `${event.title || event.event_type} · ${t.ruleSuffix}`,
      enabled: true,
      source: notificationSourceKey(event),
      project: event.project?.source_id || event.project?.name || projectName || undefined,
      event_type: event.event_type,
      tags: [...(event.tag ? [event.tag] : []), ...(event.tags || [])],
      cli_id: cliId,
      prompt_template: prompt,
    };
    update("notification_handling", {
      ...config.notification_handling,
      rules: [...config.notification_handling.rules, rule],
    });
    setRuleSaved(true);
  };

  if (!options || !options.enabled || !options.matched_rule) return null;

  return (
    <section className="space-y-3">
      <div className="flex items-start justify-between gap-3 rounded-md bg-[#f8fafc] px-3 py-2">
        <div className="min-w-0">
          <p className="text-[11px] text-text-muted">
            {t.matchedRule}: <span className="font-medium text-text-secondary">{options.matched_rule.name}</span>
          </p>
          <p className="mt-1 text-[11px] leading-5 text-text-muted">{t.description}</p>
        </div>
        {event.handling_state && (
          <span className="inline-flex shrink-0 items-center gap-1 rounded-full bg-cyan-dim px-2 py-1 text-[10px] font-medium text-cyan">
            <Check size={11} /> {t.openRequested}
          </span>
        )}
      </div>

      {options && options.cli_tools.length === 0 ? (
        <div className="rounded-md bg-[#f8fafc] p-3">
          <p className="text-xs leading-5 text-text-muted">{t.noInstalled}</p>
          <a href="/settings?section=hook" className="mt-2 inline-flex items-center gap-1 text-xs text-accent hover:underline">
            {t.openCliSettings} <ExternalLink size={11} />
          </a>
        </div>
      ) : (
        <div className="space-y-3">
          <div className="space-y-2.5">
            <div className="grid gap-3 sm:grid-cols-2">
              <label className="block space-y-1.5 text-[11px] font-medium text-text-secondary">
                <span>{t.cli}</span>
                <Select
                  className="w-full"
                  value={cliId}
                  options={[{ value: "", label: t.selectCli }, ...(options?.cli_tools || []).map((tool) => ({ value: tool.id, label: tool.name }))]}
                  onChange={(event) => setCliId(event.target.value)}
                />
              </label>
              <label className="block space-y-1.5 text-[11px] font-medium text-text-secondary">
                <span>{t.projectName}</span>
                <Input
                  value={projectName}
                  placeholder={t.projectNameHint}
                  onChange={(event) => setProject((current) => ({ ...current, name: event.target.value }))}
                />
              </label>
            </div>

            <label className="block space-y-1.5 text-[11px] font-medium text-text-secondary">
              <span>{t.projectPath}</span>
              <div className="flex gap-2">
                <Input
                  value={project.path || ""}
                  placeholder={t.projectPathHint}
                  onChange={(event) => setProject((current) => ({ ...current, path: event.target.value }))}
                  className="min-w-0 flex-1 font-mono text-[11px]"
                />
                <Button type="button" size="sm" variant="secondary" className="shrink-0 px-2.5" onClick={chooseDirectory} title={t.browse}>
                  <FolderOpen size={13} /> <span className="hidden md:inline">{t.browse}</span>
                </Button>
              </div>
            </label>

            {candidates.length > 0 && (
              <label className="block space-y-1.5 text-[11px] font-medium text-text-secondary">
                <span>{t.historyCandidates}</span>
                <Select
                  className="w-full text-xs"
                  value=""
                  options={[
                    { value: "", label: t.historyCandidatesHint },
                    ...candidates.map((candidate) => ({ value: candidate.path, label: `${candidate.name} · ${candidate.path}` })),
                  ]}
                  onChange={(event) => {
                    const candidate = candidates.find((item) => item.path === event.target.value);
                    if (candidate) setProject((current) => ({ ...current, name: candidate.name, path: candidate.path }));
                  }}
                />
              </label>
            )}
          </div>

          <div className="border-t border-border-subtle pt-3">
            <div className="mb-2 flex items-center justify-between gap-3">
              <label htmlFor={`handling-prompt-${event.id}`} className="text-[11px] font-medium text-text-secondary">
                {t.prompt}
              </label>
              <Button type="button" size="sm" variant="secondary" onClick={copyPrompt}>
                {copied ? <Check size={13} /> : <Copy size={13} />}
                {copied ? t.copied : t.copy}
              </Button>
            </div>
            <textarea
              id={`handling-prompt-${event.id}`}
              value={prompt}
              onChange={(event) => { setPrompt(event.target.value); setCopied(false); }}
              className="min-h-20 w-full resize-y rounded-md border border-border-subtle bg-[#f8fafc] p-3 text-xs leading-6 text-text outline-none transition-colors focus:border-accent focus:bg-white focus:ring-1 focus:ring-accent/20"
            />
            <p className="mt-1.5 text-[11px] leading-5 text-text-muted">{t.copyReminder}</p>
          </div>

          {error && <p role="alert" className="whitespace-pre-wrap break-words rounded-md bg-red-dim p-2.5 text-xs leading-5 text-red">{error}</p>}

          <div className="flex flex-col gap-3 border-t border-border-subtle pt-2.5 sm:flex-row sm:items-center sm:justify-between">
            <div className="flex flex-wrap items-center gap-2">
              <p className="text-[10px] leading-4 text-text-muted">{t.onceOnly}</p>
              <Button type="button" size="sm" variant="ghost" className="px-2" onClick={saveRule} disabled={!cliId || ruleSaved}>
                <Save size={13} /> {ruleSaved ? t.ruleSaved : t.saveRule}
              </Button>
            </div>
            <div className="flex shrink-0 items-center gap-2 max-sm:w-full">
              {isWindowsPlatform() && (
                <Select
                  className="w-36 text-xs"
                  value={terminal}
                  options={terminalOptions(t.terminalSystem, t.terminalCmd, t.terminalUnavailable, terminals)}
                  onChange={(event) => setTerminal(event.target.value)}
                  aria-label={t.terminal}
                  title={t.terminal}
                />
              )}
              <Button type="button" size="sm" variant="primary" className="shrink-0 max-sm:flex-1" onClick={openCli} disabled={opening || !cliId || !project.path}>
                <SquareTerminal size={13} /> {opening ? t.opening : event.handling_state ? t.reopenCli : t.openCli}
              </Button>
            </div>
          </div>
        </div>
      )}
    </section>
  );
}
