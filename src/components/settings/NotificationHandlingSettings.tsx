import { useEffect, useState } from "react";
import { ArrowDown, ArrowUp, Pencil, Plus, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/Button";
import { Dialog } from "@/components/ui/Dialog";
import { Input } from "@/components/ui/Input";
import { Select } from "@/components/ui/Select";
import { Toggle } from "@/components/ui/Toggle";
import { api } from "@/lib/tauri";
import { terminalOptions as buildTerminalOptions } from "@/lib/notificationHandling";
import { useI18n } from "@/i18n";
import type { CliStatus, NotificationHandlingConfig, NotificationHandlingRule, NotificationTerminal } from "@/types";

interface Props {
  config: NotificationHandlingConfig;
  onChange: (config: NotificationHandlingConfig) => void;
}

function blankRule(): NotificationHandlingRule {
  return {
    id: crypto.randomUUID(),
    name: "",
    enabled: true,
    source: "",
    project: "",
    event_type: "",
    tags: [],
    cli_id: "",
    prompt_template: "",
  };
}

export function NotificationHandlingSettings({ config, onChange }: Props) {
  const t = useI18n().settings.handling;
  const [installed, setInstalled] = useState<Record<string, boolean>>({});
  const [names, setNames] = useState<Record<string, string>>({});
  const [editing, setEditing] = useState<NotificationHandlingRule | null>(null);
  const [editorError, setEditorError] = useState("");
  const [terminals, setTerminals] = useState<NotificationTerminal[]>();

  useEffect(() => {
    api.notificationTerminals().then(setTerminals).catch(() => {});
  }, []);

  useEffect(() => {
    api.checkCliStatus().then((statuses: CliStatus[]) => {
      setInstalled(Object.fromEntries(statuses.map((status) => [status.cli_id, status.cli_installed])));
      setNames(Object.fromEntries(statuses.map((status) => [status.cli_id, status.cli_id])));
    }).catch(() => {});
  }, []);

  const cliOptions = Object.entries(installed)
    .filter(([, value]) => value)
    .map(([id]) => ({ value: id, label: names[id] || id }));
  const knownNames: Record<string, string> = {
    claude: "Claude Code",
    opencode: "OpenCode",
    codex: "Codex",
    kiro: "Kiro",
    codebuddy: "CodeBuddy",
    workbuddy: "WorkBuddy",
    qoder: "Qoder",
    gemini: "Gemini CLI",
    antigravity: "Antigravity",
    kimi: "Kimi Code",
    deepseek: "DeepSeek",
  };
  const options = cliOptions.map((option) => ({ ...option, label: knownNames[option.value] || option.label }));

  const saveRule = () => {
    if (!editing) return;
    if (!editing.name.trim()) {
      setEditorError(t.ruleNameRequired);
      return;
    }
    if (editing.cli_id && !installed[editing.cli_id]) {
      setEditorError(t.ruleCliRequired);
      return;
    }
    const normalized = {
      ...editing,
      name: editing.name.trim(),
      source: editing.source?.trim() || undefined,
      project: editing.project?.trim() || undefined,
      event_type: editing.event_type?.trim() || undefined,
      tags: editing.tags.map((tag) => tag.trim()).filter(Boolean),
      prompt_template: editing.prompt_template.trim(),
    };
    const exists = config.rules.some((rule) => rule.id === normalized.id);
    onChange({
      ...config,
      rules: exists
        ? config.rules.map((rule) => rule.id === normalized.id ? normalized : rule)
        : [...config.rules, normalized],
    });
    setEditing(null);
  };

  const moveRule = (index: number, offset: number) => {
    const next = [...config.rules];
    const target = index + offset;
    if (target < 0 || target >= next.length) return;
    [next[index], next[target]] = [next[target], next[index]];
    onChange({ ...config, rules: next });
  };

  const terminalOptions = buildTerminalOptions(t.terminalSystem, t.terminalCmd, t.terminalUnavailable, terminals);

  return (
    <div className="divide-y divide-border-subtle">
      <section className="pb-5">
        <div className="flex items-start justify-between gap-4">
          <div>
            <h3 className="text-sm font-medium">{t.enable}</h3>
            <p className="mt-1 text-xs leading-5 text-text-muted">{t.enableDesc}</p>
          </div>
          <Toggle
            checked={config.enabled}
            ariaLabel={t.enable}
            onChange={(enabled) => onChange({ ...config, enabled })}
          />
        </div>
        <div className="mt-4 grid gap-3 rounded-md bg-bg-layer/70 p-3 sm:grid-cols-2">
          <label className="space-y-1.5 text-[11px] font-medium text-text-secondary">
            <span>{t.defaultCli}</span>
            <Select
              className="w-full"
              value={config.default_cli_id || ""}
              options={[{ value: "", label: t.defaultCliNone }, ...options]}
              onChange={(event) => onChange({ ...config, default_cli_id: event.target.value || undefined })}
            />
          </label>
          <label className="space-y-1.5 text-[11px] font-medium text-text-secondary">
            <span>{t.defaultTerminal}</span>
            <Select
              className="w-full"
              value={config.terminal}
              options={terminalOptions}
              onChange={(event) => onChange({ ...config, terminal: event.target.value })}
            />
          </label>
        </div>
        {config.default_cli_id && !installed[config.default_cli_id] && (
          <p className="mt-2 text-xs text-amber-700">{t.defaultCliUnavailable}</p>
        )}
      </section>

      <section className="py-5">
        <div className="flex items-start justify-between gap-3">
          <div>
            <h3 className="text-sm font-medium">{t.rules}</h3>
            <p className="mt-1 max-w-lg text-xs leading-5 text-text-muted">{t.rulesDesc}</p>
          </div>
          <Button size="sm" className="shrink-0" onClick={() => { setEditorError(""); setEditing(blankRule()); }}>
            <Plus size={13} /> {t.addRule}
          </Button>
        </div>
        {config.rules.length === 0 ? (
          <p className="mt-4 rounded-md border border-dashed border-border-default px-3 py-6 text-center text-xs text-text-muted">
            {t.noRules}
          </p>
        ) : (
          <div className="mt-4 space-y-2.5">
            {config.rules.map((rule, index) => (
              <div key={rule.id} className="rounded-md border border-border-subtle bg-white p-3 shadow-sm">
                <div className="flex items-start gap-3">
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="flex h-5 min-w-5 items-center justify-center rounded-sm bg-bg-layer px-1 font-mono text-[10px] text-text-muted">
                        {index + 1}
                      </span>
                      <span className="min-w-0 break-words text-sm font-medium">{rule.name}</span>
                      <span className="rounded-sm bg-accent-dim px-1.5 py-0.5 text-[10px] font-medium text-accent">
                        {rule.cli_id ? knownNames[rule.cli_id] || rule.cli_id : t.defaultCliNone}
                      </span>
                    </div>
                    <dl className="mt-2.5 grid gap-x-4 gap-y-1.5 text-[11px] sm:grid-cols-2">
                      {[
                        [t.ruleSource, rule.source],
                        [t.ruleProject, rule.project],
                        [t.ruleEvent, rule.event_type],
                        [t.ruleTags, rule.tags.join(", ")],
                      ].map(([label, value]) => (
                        <div key={label} className="flex min-w-0 gap-1.5">
                          <dt className="shrink-0 text-text-muted">{label}</dt>
                          <dd className="min-w-0 break-words text-text-secondary">{value || "*"}</dd>
                        </div>
                      ))}
                    </dl>
                  </div>
                  <Toggle
                    checked={rule.enabled}
                    ariaLabel={rule.name}
                    onChange={(enabled) => onChange({
                      ...config,
                      rules: config.rules.map((item) => item.id === rule.id ? { ...item, enabled } : item),
                    })}
                  />
                </div>
                <div className="mt-3 flex items-center justify-between gap-2 border-t border-border-subtle pt-2">
                  <span className="text-[10px] text-amber-700">
                    {rule.cli_id && !installed[rule.cli_id] ? t.cliUnavailable : ""}
                  </span>
                  <div className="flex shrink-0 items-center gap-0.5">
                    <div className="mr-1 flex rounded-sm border border-border-subtle">
                      <Button size="sm" variant="ghost" className="rounded-r-none px-1.5" onClick={() => moveRule(index, -1)} disabled={index === 0} title={t.moveUp}>
                        <ArrowUp size={13} />
                      </Button>
                      <Button size="sm" variant="ghost" className="rounded-l-none border-l border-border-subtle px-1.5" onClick={() => moveRule(index, 1)} disabled={index === config.rules.length - 1} title={t.moveDown}>
                        <ArrowDown size={13} />
                      </Button>
                    </div>
                    <Button size="sm" variant="ghost" className="px-1.5" onClick={() => { setEditorError(""); setEditing({ ...rule }); }} title={t.editRule}>
                      <Pencil size={13} />
                    </Button>
                    <Button size="sm" variant="ghost" className="px-1.5 text-red" onClick={() => onChange({ ...config, rules: config.rules.filter((item) => item.id !== rule.id) })} title={t.deleteRule}>
                      <Trash2 size={13} />
                    </Button>
                  </div>
                </div>
              </div>
            ))}
          </div>
        )}
      </section>

      <section className="pt-5">
        <div>
          <h3 className="text-sm font-medium">{t.mappings}</h3>
          <p className="mt-1 text-xs leading-5 text-text-muted">{t.mappingsDesc}</p>
        </div>
        {config.project_mappings.length === 0 ? (
          <p className="mt-3 text-xs text-text-muted">{t.noMappings}</p>
        ) : (
          <div className="mt-3 divide-y divide-border-subtle rounded-md border border-border-subtle">
            {[...config.project_mappings].sort((a, b) => b.last_used_at.localeCompare(a.last_used_at)).map((mapping) => (
              <div key={`${mapping.source}:${mapping.project}`} className="flex items-center gap-3 px-3 py-2.5">
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-2">
                    <p className="truncate text-xs font-medium">{mapping.project}</p>
                    <span className="shrink-0 rounded-sm bg-bg-layer px-1.5 py-0.5 font-mono text-[9px] text-text-muted">{mapping.source}</span>
                  </div>
                  <p className="mt-1 truncate font-mono text-[10px] text-text-muted" title={mapping.path}>{mapping.path}</p>
                </div>
                <Button
                  size="sm"
                  variant="ghost"
                  className="px-1.5 text-red"
                  title={t.clearMapping}
                  onClick={async () => onChange(await api.clearNotificationProjectMapping(mapping.source, mapping.project))}
                >
                  <Trash2 size={13} />
                </Button>
              </div>
            ))}
          </div>
        )}
        <p className="mt-3 rounded-md bg-bg-layer/70 px-3 py-2.5 text-[11px] leading-5 text-text-muted">
          {t.discoveryHint}
        </p>
      </section>

      {editing && (
        <Dialog title={config.rules.some((rule) => rule.id === editing.id) ? t.editRule : t.addRule} onClose={() => setEditing(null)} wide>
          <div className="space-y-5">
            <label className="block space-y-1.5 text-xs font-medium text-text-secondary">
              <span>{t.ruleName}</span>
              <Input value={editing.name} onChange={(event) => setEditing({ ...editing, name: event.target.value })} autoFocus />
            </label>

            <section>
              <h3 className="mb-3 text-xs font-semibold text-text">{t.ruleConditions}</h3>
              <div className="grid gap-3 rounded-md bg-bg-layer/70 p-3 sm:grid-cols-2">
                <label className="block space-y-1.5 text-[11px] font-medium text-text-secondary">
                  <span>{t.ruleSource}</span>
                  <Input value={editing.source || ""} placeholder={t.ruleSourceHint} onChange={(event) => setEditing({ ...editing, source: event.target.value })} />
                </label>
                <label className="block space-y-1.5 text-[11px] font-medium text-text-secondary">
                  <span>{t.ruleProject}</span>
                  <Input value={editing.project || ""} placeholder={t.ruleProjectHint} onChange={(event) => setEditing({ ...editing, project: event.target.value })} />
                </label>
                <label className="block space-y-1.5 text-[11px] font-medium text-text-secondary">
                  <span>{t.ruleEvent}</span>
                  <Input value={editing.event_type || ""} placeholder={t.ruleEventHint} onChange={(event) => setEditing({ ...editing, event_type: event.target.value })} />
                </label>
                <label className="block space-y-1.5 text-[11px] font-medium text-text-secondary">
                  <span>{t.ruleTags}</span>
                  <Input
                    value={editing.tags.join(", ")}
                    placeholder={t.ruleTagsHint}
                    onChange={(event) => setEditing({ ...editing, tags: event.target.value.split(",") })}
                  />
                </label>
              </div>
            </section>

            <section>
              <h3 className="mb-3 text-xs font-semibold text-text">{t.ruleAction}</h3>
              <div className="space-y-3">
                <label className="block space-y-1.5 text-xs font-medium text-text-secondary">
                  <span>{t.ruleCli}</span>
                  <Select
                    className="w-full"
                    value={editing.cli_id}
                    options={[{ value: "", label: t.defaultCliNone }, ...options]}
                    onChange={(event) => setEditing({ ...editing, cli_id: event.target.value })}
                  />
                </label>
                <label className="block space-y-1.5 text-xs font-medium text-text-secondary">
                  <span>{t.rulePrompt}</span>
                  <textarea
                    className="min-h-28 w-full resize-y rounded-md border border-border-subtle bg-white p-3 text-xs leading-5 text-text outline-none focus:border-accent focus:ring-1 focus:ring-accent/20"
                    value={editing.prompt_template}
                    placeholder={t.rulePromptHint}
                    onChange={(event) => setEditing({ ...editing, prompt_template: event.target.value })}
                  />
                  <span className="block text-[10px] font-normal leading-4 text-text-muted">{t.rulePromptVariables}</span>
                </label>
              </div>
            </section>

            {editorError && <p role="alert" className="text-xs text-red">{editorError}</p>}
            <div className="flex justify-end gap-2 border-t border-border-subtle pt-4">
              <Button size="sm" variant="ghost" onClick={() => setEditing(null)}>{t.cancel}</Button>
              <Button size="sm" variant="primary" onClick={saveRule}>{t.saveRule}</Button>
            </div>
          </div>
        </Dialog>
      )}
    </div>
  );
}
