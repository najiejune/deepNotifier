import { useState, useEffect, useCallback, useRef } from "react";
import { useSearchParams } from "react-router-dom";
import {
  AlertTriangle,
  Download,
  FileKey2,
  KeyRound,
  LoaderCircle,
  Pencil,
  Plug,
  Plus,
  Server,
  ShieldCheck,
  Trash2,
  Unplug,
  Upload,
  X,
} from "lucide-react";
import { Input } from "@/components/ui/Input";
import { Toggle } from "@/components/ui/Toggle";
import { Button } from "@/components/ui/Button";
import { Dialog } from "@/components/ui/Dialog";
import { ServerCodeSnippet } from "@/components/settings/ServerCodeSnippet";
import { useI18n } from "@/i18n";
import { useConfig } from "@/hooks/useConfig";
import { usePlatform } from "@/hooks/usePlatform";
import { api, onEvent } from "@/lib/tauri";
import { cn } from "@/lib/cn";
import {
  isPermissionGranted,
  requestPermission,
} from "@tauri-apps/plugin-notification";
import { open as openFileDialog, save as saveFileDialog } from "@tauri-apps/plugin-dialog";
import type {
  GeneratedCertificateBundle,
  ServerAuthMethod,
  ServerAuthRequiredReason,
  ServerConfig,
  ServerEndpoint,
  ServerStatus,
} from "@/types";

interface Props {
  config: ServerConfig;
  onChange: (config: ServerConfig) => void;
}

interface AuthTarget {
  serverId: string;
  method: ServerAuthMethod;
  reason?: ServerAuthRequiredReason | null;
}

interface ActionError {
  serverId: string;
  message: string;
}

type CertificateKind = "ca" | "server" | "key";

const MAX_CERTIFICATE_VALIDITY_DAYS = 36_500;

const stateDot: Record<ServerStatus["state"], string> = {
  offline: "bg-border-strong",
  connecting: "bg-amber-400",
  online: "bg-cyan",
};

export function ServerSettings({ config, onChange }: Props) {
  const t = useI18n();
  const { isMobile } = usePlatform();
  const { reload } = useConfig();
  const [searchParams, setSearchParams] = useSearchParams();
  const requestedServerId = searchParams.get("server");
  const [newUrl, setNewUrl] = useState("");
  const [newCertificatePem, setNewCertificatePem] = useState("");
  const [newCertificatePath, setNewCertificatePath] = useState("");
  const [addDialogOpen, setAddDialogOpen] = useState(false);
  const [certificateDialogOpen, setCertificateDialogOpen] = useState(false);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editingUrl, setEditingUrl] = useState("");
  const [statuses, setStatuses] = useState<Record<string, ServerStatus>>({});
  const [busyId, setBusyId] = useState<string | null>(null);
  const [actionError, setActionError] = useState<ActionError | null>(null);
  const [authTarget, setAuthTarget] = useState<AuthTarget | null>(null);
  const authTargetRef = useRef<AuthTarget | null>(null);
  const dismissedAuthRef = useRef<Set<string>>(new Set());
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [confirmRemove, setConfirmRemove] = useState<string | null>(null);
  const [certificateNotice, setCertificateNotice] = useState<ActionError | null>(null);
  const [certificateHost, setCertificateHost] = useState("");
  const [caValidityDays, setCaValidityDays] = useState("3650");
  const [serverValidityDays, setServerValidityDays] = useState("825");
  const [certificateBundle, setCertificateBundle] = useState<GeneratedCertificateBundle | null>(null);
  const [certificateToolError, setCertificateToolError] = useState("");
  const [certificateExports, setCertificateExports] = useState<Partial<Record<CertificateKind, string>>>({});

  const ensureNotifyPermission = useCallback(async () => {
    if (!isMobile) return;
    try {
      if (!(await isPermissionGranted())) {
        await requestPermission();
      }
    } catch {
      return;
    }
  }, [isMobile]);

  const clearAuth = (dismiss = false) => {
    const current = authTargetRef.current;
    if (dismiss && current) dismissedAuthRef.current.add(current.serverId);
    authTargetRef.current = null;
    setAuthTarget(null);
    if (searchParams.has("server")) {
      const next = new URLSearchParams(searchParams);
      next.delete("server");
      setSearchParams(next);
    }
  };

  useEffect(() => {
    const loadStatuses = () => {
      api.getMobileServerStatus().then((items) => {
        setStatuses(Object.fromEntries(items.map((item) => [item.server_id, item])));
        const pending = items.find((item) =>
          item.auth_challenge && (!requestedServerId || item.server_id === requestedServerId)
        );
        if (pending?.auth_challenge) {
          const challenge = pending.auth_challenge;
          openAuth(
            config.endpoints.find((endpoint) => endpoint.id === pending.server_id) ?? null,
            pending.server_id,
            challenge.auth_method,
            challenge.reason,
          );
        }
      }).catch(() => {});
    };
    loadStatuses();
    const statusTimer = requestedServerId ? window.setInterval(loadStatuses, 1000) : null;
    reload();
    const unlisten = onEvent<ServerStatus>("server-status", (status) => {
      setStatuses((current) => ({ ...current, [status.server_id]: status }));
      if (status.state === "online") ensureNotifyPermission();
      if (status.auth_challenge) {
        openAuth(
          config.endpoints.find((endpoint) => endpoint.id === status.server_id) ?? null,
          status.server_id,
          status.auth_challenge.auth_method,
          status.auth_challenge.reason,
        );
      }
    });
    const unlistenRemoved = onEvent<string>("server-removed", (serverId) => {
      setStatuses((current) => {
        const next = { ...current };
        delete next[serverId];
        return next;
      });
    });
    return () => {
      if (statusTimer !== null) window.clearInterval(statusTimer);
      unlisten.then((fn) => fn()).catch(() => {});
      unlistenRemoved.then((fn) => fn()).catch(() => {});
    };
  }, [ensureNotifyPermission, reload, requestedServerId]);

  const openAuth = (
    endpoint: ServerEndpoint | null,
    serverId: string,
    method: ServerAuthMethod,
    reason?: ServerAuthRequiredReason | null,
    force = false,
  ) => {
    if (force) dismissedAuthRef.current.delete(serverId);
    if (!force && dismissedAuthRef.current.has(serverId)) return;
    const current = authTargetRef.current;
    if (current?.serverId === serverId && current.method === method) return;
    const next = { serverId, method, reason };
    authTargetRef.current = next;
    setUsername(endpoint?.username ?? "");
    setPassword("");
    setActionError(null);
    setAuthTarget(next);
  };

  const handleSelectNewCertificate = async () => {
    setBusyId("new-certificate");
    setActionError(null);
    try {
      const selected = await openFileDialog({
        multiple: false,
        filters: [{ name: "PEM CA Certificate", extensions: ["pem", "crt", "cer"] }],
      });
      if (typeof selected !== "string") return;
      setNewCertificatePath(selected);
      setNewCertificatePem("");
    } catch (error) {
      setActionError({ serverId: "new", message: String(error) });
    } finally {
      setBusyId(null);
    }
  };

  const handleAdd = async () => {
    if (!newUrl.trim()) return;
    if (!/^(https|wss):\/\//i.test(newUrl.trim())) {
      setActionError({ serverId: "new", message: t.settings.server.tlsRequired });
      return;
    }
    const certificatePem = newCertificatePem.trim() ? newCertificatePem : null;
    setBusyId("new");
    setActionError(null);
    try {
      const challenge = await api.mobileServerAdd(
        newUrl.trim(),
        certificatePem,
        certificatePem ? t.settings.server.pastedCertificate : null,
        newCertificatePath || null,
      );
      setNewUrl("");
      setNewCertificatePem("");
      setNewCertificatePath("");
      setAddDialogOpen(false);
      await reload();
      openAuth(null, challenge.server_id, challenge.auth_method, undefined, true);
    } catch (error) {
      setActionError({ serverId: "new", message: String(error) });
      await reload();
    } finally {
      setBusyId(null);
    }
  };

  const startEditUrl = (endpoint: ServerEndpoint) => {
    setEditingId(endpoint.id);
    setEditingUrl(endpoint.server_url);
    setActionError(null);
    setCertificateNotice(null);
    if (authTarget?.serverId === endpoint.id) clearAuth(true);
  };

  const handleUpdateUrl = async (endpoint: ServerEndpoint) => {
    const serverUrl = editingUrl.trim();
    if (!serverUrl) return;
    if (!/^(https|wss):\/\//i.test(serverUrl)) {
      setActionError({ serverId: endpoint.id, message: t.settings.server.tlsRequired });
      return;
    }
    if (serverUrl.replace(/\/+$/, "") === endpoint.server_url) {
      setEditingId(null);
      return;
    }

    setBusyId(endpoint.id);
    setActionError(null);
    try {
      const challenge = await api.mobileServerUpdateUrl(endpoint.id, serverUrl);
      setEditingId(null);
      await reload();
      openAuth(null, endpoint.id, challenge.auth_method, undefined, true);
    } catch (error) {
      setActionError({ serverId: endpoint.id, message: String(error) });
      await reload();
    } finally {
      setBusyId(null);
    }
  };

  const handleConnect = async (endpoint: ServerEndpoint, reauthenticate = false) => {
    setBusyId(endpoint.id);
    setActionError(null);
    try {
      const status = statuses[endpoint.id];
      if (!reauthenticate && (status?.state === "online" || status?.state === "connecting")) {
        await api.mobileServerDisconnect(endpoint.id);
      } else {
        const method = await api.mobileServerConnect(endpoint.id, reauthenticate);
        if (method) openAuth(endpoint, endpoint.id, method, undefined, true);
      }
      await reload();
    } catch (error) {
      setActionError({ serverId: endpoint.id, message: String(error) });
    } finally {
      setBusyId(null);
    }
  };

  const handleAuthenticate = async (event: React.FormEvent) => {
    event.preventDefault();
    if (!authTarget) return;
    const target = authTarget;
    setBusyId(target.serverId);
    setActionError(null);
    try {
      await api.mobileServerRegister(target.serverId, username.trim(), password);
      await ensureNotifyPermission();
      await reload();
      setPassword("");
      clearAuth();
    } catch (error) {
      setActionError({ serverId: target.serverId, message: String(error) });
    } finally {
      setBusyId(null);
    }
  };

  const handleRemove = async (serverId: string) => {
    setBusyId(serverId);
    setActionError(null);
    try {
      await api.mobileServerUnregister(serverId);
      setStatuses((current) => {
        const next = { ...current };
        delete next[serverId];
        return next;
      });
      if (authTarget?.serverId === serverId) clearAuth(true);
      if (editingId === serverId) setEditingId(null);
      await reload();
    } catch (error) {
      setActionError({ serverId, message: String(error) });
    } finally {
      setBusyId(null);
      setConfirmRemove(null);
    }
  };

  const handleGenerateCertificate = async () => {
    const host = certificateHost.trim();
    if (!host || !certificateValidityReady) return;
    setBusyId("certificate-generate");
    setCertificateToolError("");
    setCertificateBundle(null);
    setCertificateExports({});
    try {
      setCertificateBundle(await api.certificateGenerate(
        host,
        caValidityDaysValue,
        serverValidityDaysValue,
      ));
    } catch (error) {
      setCertificateToolError(String(error));
    } finally {
      setBusyId(null);
    }
  };

  const handleExportCertificate = async (kind: CertificateKind) => {
    if (!certificateBundle) return;
    const file = {
      ca: { name: "deepnotifier-ca.pem", contents: certificateBundle.ca_certificate },
      server: { name: "deepnotifier-server.pem", contents: certificateBundle.server_certificate },
      key: { name: "deepnotifier-server-key.pem", contents: certificateBundle.server_key },
    }[kind];
    setBusyId(`certificate-${kind}`);
    setCertificateToolError("");
    try {
      const path = await saveFileDialog({
        defaultPath: file.name,
        filters: [{ name: "PEM Certificate", extensions: ["pem"] }],
      });
      if (!path) return;
      await api.certificateExport(path, file.contents, kind === "key");
      setCertificateExports((current) => ({ ...current, [kind]: path }));
    } catch (error) {
      setCertificateToolError(String(error));
    } finally {
      setBusyId(null);
    }
  };

  const handleImportCertificate = async (serverId: string) => {
    setActionError(null);
    setCertificateNotice(null);
    try {
      const selected = await openFileDialog({
        multiple: false,
        filters: [{ name: "PEM CA Certificate", extensions: ["pem", "crt", "cer"] }],
      });
      if (typeof selected !== "string") return;
      setBusyId(serverId);
      await api.mobileServerSetCertificate(serverId, selected);
      await reload();
      setCertificateNotice({ serverId, message: t.settings.server.certificateSaved });
    } catch (error) {
      setActionError({ serverId, message: String(error) });
    } finally {
      setBusyId(null);
    }
  };

  const handleClearCertificate = async (serverId: string) => {
    setBusyId(serverId);
    setActionError(null);
    setCertificateNotice(null);
    try {
      await api.mobileServerClearCertificate(serverId);
      await reload();
      setCertificateNotice({ serverId, message: t.settings.server.certificateRemoved });
    } catch (error) {
      setActionError({ serverId, message: String(error) });
    } finally {
      setBusyId(null);
    }
  };

  const busy = busyId !== null;
  const caValidityDaysValue = Number(caValidityDays);
  const serverValidityDaysValue = Number(serverValidityDays);
  const certificateValidityReady = [caValidityDaysValue, serverValidityDaysValue].every((days) =>
    Number.isInteger(days) && days >= 1 && days <= MAX_CERTIFICATE_VALIDITY_DAYS
  ) && serverValidityDaysValue <= caValidityDaysValue;
  const newCertificateName = newCertificatePath.split(/[\\/]/).pop() || newCertificatePath;
  const authEndpoint = authTarget
    ? config.endpoints.find((endpoint) => endpoint.id === authTarget.serverId) ?? null
    : null;
  const credentialsReady = !!username.trim() && !!password;
  const authDescription = authTarget?.reason === "token_expired"
    ? t.settings.server.authTokenExpired
    : authTarget?.reason === "token_revoked"
      ? t.settings.server.authTokenRevoked
      : authTarget?.reason === "unauthorized"
        ? t.settings.server.authUnauthorized
        : t.settings.server.authDesc;

  return (
    <div className="space-y-4">
      <p className="text-xs leading-5 text-text-muted">{t.settings.server.serverListDesc}</p>

      {isMobile && (
        <p className="rounded-md bg-accent-dim px-3 py-2 text-xs leading-5 text-text-secondary">
          {t.mobile.foregroundOnly}
        </p>
      )}

      <div className="flex items-center justify-between gap-3 border-t border-border-subtle pt-4">
        <div>
          <p className="text-sm font-medium">{t.settings.server.autoConnect}</p>
          <p className="text-xs text-text-muted mt-0.5">{t.settings.server.autoConnectDesc}</p>
        </div>
        <Toggle
          checked={config.auto_connect}
          onChange={(value) => onChange({ ...config, auto_connect: value })}
        />
      </div>

      <div className="flex items-center justify-between gap-3 border-t border-border-subtle pt-4 max-sm:flex-col max-sm:items-start">
        <div className="min-w-0">
          <div className="flex items-center gap-2">
            <FileKey2 size={15} className="text-text-muted" />
            <p className="text-sm font-medium">{t.settings.server.certificateTool}</p>
          </div>
          <p className="mt-1 text-xs leading-5 text-text-muted">{t.settings.server.certificateToolDesc}</p>
        </div>
        <Button
          size="sm"
          variant="secondary"
          className="shrink-0"
          disabled={busy}
          onClick={() => setCertificateDialogOpen(true)}
        >
          <FileKey2 size={13} />
          {t.settings.server.certificateTool}
        </Button>
      </div>

      <div className="space-y-3 border-t border-border-subtle pt-4">
        <div className="flex items-center justify-between gap-3">
          <div className="flex items-center gap-2">
            <Server size={14} className="text-text-muted" />
            <p className="text-sm font-medium">{t.settings.server.configuredServers}</p>
            <span className="text-xs text-text-muted">{config.endpoints.length}</span>
          </div>
          <Button
            size="sm"
            variant="primary"
            className="shrink-0"
            disabled={busy}
            onClick={() => {
              setActionError(null);
              setAddDialogOpen(true);
            }}
          >
            <Plus size={13} />
            {t.settings.server.addServer}
          </Button>
        </div>

        {config.endpoints.length === 0 ? (
          <div className="rounded-md border border-dashed border-border-default px-4 py-6 text-center text-xs text-text-muted">
            {t.settings.server.emptyServers}
          </div>
        ) : config.endpoints.map((endpoint) => {
          const status = statuses[endpoint.id];
          const state = status?.state ?? "offline";
          const connected = state === "online" || state === "connecting";
          const deviceId = status?.device_id || endpoint.device_id;
          const connectedUsername = status?.username || endpoint.username;
          const connectedDisplayName = status?.display_name || endpoint.display_name;
          const usesTls = /^(https|wss):\/\//i.test(endpoint.server_url);
          const stateLabel = {
            offline: t.settings.server.stateOffline,
            connecting: t.settings.server.stateConnecting,
            online: t.settings.server.stateOnline,
          }[state];
          const error = status?.last_error ||
            (actionError?.serverId === endpoint.id ? actionError.message : null);

          return (
            <section key={endpoint.id} className="rounded-md border border-border-subtle bg-white p-3 space-y-3">
              <div className="flex items-start justify-between gap-3 max-sm:flex-col">
                <div className="min-w-0">
                  <div className="flex flex-wrap items-center gap-2">
                    <span className={cn("w-2 h-2 shrink-0 rounded-full", stateDot[state])} />
                    <span className="text-sm font-medium">{stateLabel}</span>
                    <span className="rounded-full bg-black/5 px-2 py-0.5 text-[10px] text-text-muted">
                      {t.settings.server.authBasic}
                    </span>
                  </div>
                  {editingId === endpoint.id ? (
                    <div className="mt-2 space-y-2">
                      <Input
                        value={editingUrl}
                        onChange={(event) => setEditingUrl(event.target.value)}
                        onKeyDown={(event) => {
                          if (event.key === "Enter" && !busy) handleUpdateUrl(endpoint);
                          if (event.key === "Escape") setEditingId(null);
                        }}
                        placeholder={t.settings.server.serverUrlPlaceholder}
                        className="font-mono text-xs"
                        disabled={busy}
                        autoFocus
                      />
                      <div className="flex flex-wrap gap-2">
                        <Button
                          size="sm"
                          variant="primary"
                          disabled={busy || !editingUrl.trim()}
                          onClick={() => handleUpdateUrl(endpoint)}
                        >
                          {busyId === endpoint.id && <LoaderCircle size={12} className="animate-spin" />}
                          {t.settings.server.saveAddress}
                        </Button>
                        <Button size="sm" variant="ghost" disabled={busy} onClick={() => setEditingId(null)}>
                          {t.settings.poll.cancel}
                        </Button>
                      </div>
                      <p className="text-[11px] leading-4 text-text-muted">
                        {t.settings.server.editAddressHint}
                      </p>
                    </div>
                  ) : (
                    <code className="mt-1.5 block break-all text-[11px] font-mono leading-4 text-text-secondary">
                      {endpoint.server_url}
                    </code>
                  )}
                </div>
                <div className="flex shrink-0 flex-wrap items-center gap-1.5">
                  <Button
                    size="sm"
                    variant={connected ? "secondary" : "primary"}
                    disabled={busy || !usesTls || editingId === endpoint.id}
                    onClick={() => handleConnect(endpoint)}
                  >
                    {busyId === endpoint.id ? <LoaderCircle size={12} className="animate-spin" /> : connected ? <Unplug size={12} /> : <Plug size={12} />}
                    {connected ? t.settings.server.disconnect : t.settings.server.connect}
                  </Button>
                  <Button
                    size="sm"
                    variant="ghost"
                    disabled={busy || editingId === endpoint.id}
                    onClick={() => startEditUrl(endpoint)}
                  >
                    <Pencil size={12} /> {t.settings.server.editAddress}
                  </Button>
                  <Button
                    size="sm"
                    variant="ghost"
                    disabled={busy || !usesTls || editingId === endpoint.id}
                    onClick={() => handleConnect(endpoint, true)}
                  >
                    <KeyRound size={12} /> {t.settings.server.reauthenticate}
                  </Button>
                  <Button
                    size="sm"
                    variant="ghost"
                    className="text-text-muted hover:text-red"
                    disabled={busy}
                    onClick={() => setConfirmRemove(endpoint.id)}
                  >
                    <Trash2 size={12} /> {t.settings.server.remove}
                  </Button>
                </div>
              </div>

              <div className="grid gap-1 text-xs text-text-muted sm:grid-cols-2">
                <p className="sm:col-span-2">
                  {t.settings.server.deviceId}: <span className="font-mono break-all">{deviceId || t.settings.server.notRegistered}</span>
                </p>
                {connectedUsername && <p>{t.settings.server.username}: <span className="text-text-secondary">{connectedUsername}</span></p>}
                {connectedDisplayName && <p>{t.settings.server.displayName}: <span className="text-text-secondary">{connectedDisplayName}</span></p>}
              </div>

              {usesTls && (
                <div className="rounded-sm border border-border-subtle bg-bg-subtle px-3 py-2.5 space-y-2">
                  <div className="flex items-start justify-between gap-3 max-sm:flex-col">
                    <div className="flex min-w-0 items-start gap-2">
                      <ShieldCheck size={14} className="mt-0.5 shrink-0 text-text-muted" />
                      <div className="min-w-0">
                        <p className="text-xs font-medium">{t.settings.server.tlsCertificate}</p>
                        <p className="mt-0.5 break-all text-[11px] text-text-secondary">
                          {endpoint.tls_ca_pem
                            ? endpoint.tls_ca_name || t.settings.server.tlsCertificateCustom
                            : t.settings.server.tlsCertificateSystem}
                        </p>
                      </div>
                    </div>
                    <div className="flex shrink-0 flex-wrap items-center gap-1.5">
                      <Button
                        size="sm"
                        variant="ghost"
                        disabled={busy}
                        onClick={() => handleImportCertificate(endpoint.id)}
                      >
                        {busyId === endpoint.id ? <LoaderCircle size={12} className="animate-spin" /> : <Upload size={12} />}
                        {endpoint.tls_ca_pem
                          ? t.settings.server.replaceCertificate
                          : t.settings.server.importCertificate}
                      </Button>
                      {endpoint.tls_ca_pem && (
                        <Button
                          size="sm"
                          variant="ghost"
                          className="text-text-muted hover:text-red"
                          disabled={busy}
                          onClick={() => handleClearCertificate(endpoint.id)}
                        >
                          <X size={12} /> {t.settings.server.clearCertificate}
                        </Button>
                      )}
                    </div>
                  </div>
                  <p className="text-[11px] leading-4 text-text-muted">{t.settings.server.tlsCertificateDesc}</p>
                  {certificateNotice?.serverId === endpoint.id && (
                    <p className="text-[11px] text-text-secondary">{certificateNotice.message}</p>
                  )}
                </div>
              )}

              {!usesTls && <p className="text-xs text-red break-words">{t.settings.server.tlsRequired}</p>}
              {error && <p className="text-xs text-red break-words">{error}</p>}

              {confirmRemove === endpoint.id && (
                <div className="flex flex-wrap items-center gap-2 rounded-sm bg-red/5 px-3 py-2">
                  <span className="min-w-0 flex-1 text-xs text-text-secondary">{t.settings.server.removeConfirm}</span>
                  <Button size="sm" variant="danger" disabled={busy} onClick={() => handleRemove(endpoint.id)}>
                    <AlertTriangle size={12} /> {t.settings.server.remove}
                  </Button>
                  <Button size="sm" variant="ghost" disabled={busy} onClick={() => setConfirmRemove(null)}>
                    {t.settings.poll.cancel}
                  </Button>
                </div>
              )}
            </section>
          );
        })}
      </div>

      {!isMobile && (
        <div className="border-t border-border-subtle pt-4 space-y-3">
          <div>
            <p className="text-sm font-medium">{t.settings.server.demoTitle}</p>
            <p className="text-xs text-text-muted mt-0.5">{t.settings.server.demoDesc}</p>
          </div>
          <ServerCodeSnippet label={t.settings.server.demoExample} />
        </div>
      )}

      {addDialogOpen && (
        <Dialog
          title={t.settings.server.addServer}
          closeDisabled={busy}
          onClose={() => setAddDialogOpen(false)}
        >
          <form
            className="space-y-4"
            onSubmit={(event) => {
              event.preventDefault();
              if (!busy) void handleAdd();
            }}
          >
            <p className="text-xs leading-5 text-text-muted">{t.settings.server.serverListDesc}</p>
            <label className="block space-y-1.5">
              <span className="text-xs font-medium">{t.settings.server.serverUrl}</span>
              <Input
                value={newUrl}
                onChange={(event) => setNewUrl(event.target.value)}
                placeholder={t.settings.server.serverUrlPlaceholder}
                className="font-mono text-xs"
                disabled={busy}
                autoFocus
              />
            </label>
            <div className="space-y-1.5">
              <label htmlFor="new-server-ca" className="block text-xs font-medium">
                {t.settings.server.tlsCertificate}
              </label>
              <p className="text-[11px] leading-4 text-text-muted">{t.settings.server.newCertificateDesc}</p>
              <textarea
                id="new-server-ca"
                value={newCertificatePem}
                onChange={(event) => {
                  setNewCertificatePem(event.target.value);
                  setNewCertificatePath("");
                }}
                placeholder={t.settings.server.certificatePemPlaceholder}
                className="min-h-36 w-full resize-y rounded-sm border border-border-subtle bg-white px-3 py-2 font-mono text-xs leading-5 text-text placeholder:text-text-muted focus:border-accent focus:outline-none focus:ring-1 focus:ring-accent/20 disabled:opacity-50"
                disabled={busy}
                autoCapitalize="off"
                autoCorrect="off"
                spellCheck={false}
              />
              <div className="flex flex-wrap items-center gap-2">
                <Button
                  type="button"
                  size="sm"
                  variant="secondary"
                  disabled={busy}
                  onClick={() => void handleSelectNewCertificate()}
                >
                  {busyId === "new-certificate" ? <LoaderCircle size={12} className="animate-spin" /> : <Upload size={12} />}
                  {t.settings.server.selectCertificateFile}
                </Button>
                {newCertificatePath && (
                  <div className="flex min-w-0 items-center gap-1.5 rounded-sm bg-bg-subtle px-2 py-1">
                    <ShieldCheck size={12} className="shrink-0 text-text-muted" />
                    <code className="truncate text-[11px] text-text-secondary" title={newCertificatePath}>
                      {newCertificateName}
                    </code>
                    <button
                      type="button"
                      className="shrink-0 text-text-muted hover:text-red disabled:opacity-40"
                      aria-label={t.settings.server.clearSelectedCertificate}
                      title={t.settings.server.clearSelectedCertificate}
                      disabled={busy}
                      onClick={() => setNewCertificatePath("")}
                    >
                      <X size={12} />
                    </button>
                  </div>
                )}
              </div>
            </div>
            {actionError?.serverId === "new" && (
              <p className="text-xs text-red break-words">{actionError.message}</p>
            )}
            <div className="flex justify-end pt-2">
              <Button type="submit" size="sm" variant="primary" disabled={busy || !newUrl.trim()}>
                {busyId === "new" ? <LoaderCircle size={13} className="animate-spin" /> : <Plus size={13} />}
                {busyId === "new" ? t.settings.server.adding : t.settings.server.addServer}
              </Button>
            </div>
          </form>
        </Dialog>
      )}

      {certificateDialogOpen && (
        <Dialog
          title={t.settings.server.certificateTool}
          wide
          closeDisabled={busy}
          onClose={() => setCertificateDialogOpen(false)}
        >
          <div className="space-y-4">
            <p className="text-xs leading-5 text-text-muted">{t.settings.server.certificateToolDesc}</p>
            <div className="grid grid-cols-2 gap-3 max-sm:grid-cols-1">
              <label className="block space-y-1.5">
                <span className="text-xs font-medium">{t.settings.server.caValidityDays}</span>
                <Input
                  type="number"
                  min={1}
                  max={MAX_CERTIFICATE_VALIDITY_DAYS}
                  step={1}
                  value={caValidityDays}
                  onChange={(event) => setCaValidityDays(event.target.value)}
                  disabled={busy}
                />
              </label>
              <label className="block space-y-1.5">
                <span className="text-xs font-medium">{t.settings.server.serverValidityDays}</span>
                <Input
                  type="number"
                  min={1}
                  max={MAX_CERTIFICATE_VALIDITY_DAYS}
                  step={1}
                  value={serverValidityDays}
                  onChange={(event) => setServerValidityDays(event.target.value)}
                  disabled={busy}
                />
              </label>
            </div>
            <p className="-mt-2 text-[11px] leading-4 text-text-muted">{t.settings.server.certificateValidityDesc}</p>
            <form
              className="flex gap-2 max-sm:flex-col"
              onSubmit={(event) => {
                event.preventDefault();
                if (!busy) void handleGenerateCertificate();
              }}
            >
              <Input
                value={certificateHost}
                onChange={(event) => setCertificateHost(event.target.value)}
                placeholder={t.settings.server.certificateHostPlaceholder}
                className="min-w-0 flex-1 font-mono text-xs"
                disabled={busy}
                aria-label={t.settings.server.certificateHost}
                autoFocus
              />
              <Button
                type="submit"
                size="sm"
                variant="secondary"
                className="h-8 shrink-0"
                disabled={busy || !certificateHost.trim() || !certificateValidityReady}
              >
                {busyId === "certificate-generate" ? <LoaderCircle size={13} className="animate-spin" /> : <FileKey2 size={13} />}
                {t.settings.server.generateCertificateOnce}
              </Button>
            </form>
            {certificateToolError && <p className="text-xs text-red break-words">{certificateToolError}</p>}
            {certificateBundle && (
              <div className="space-y-3 rounded-md border border-border-subtle bg-bg-layer p-3">
                <p className="text-xs font-medium text-cyan">{t.settings.server.certificateReady}</p>
                <div className="space-y-2">
                  {([
                    { kind: "ca", name: "deepnotifier-ca.pem", label: t.settings.server.downloadCa },
                    { kind: "server", name: "deepnotifier-server.pem", label: t.settings.server.downloadServerCertificate },
                    { kind: "key", name: "deepnotifier-server-key.pem", label: t.settings.server.downloadServerKey },
                  ] as const).map((file) => (
                    <div key={file.kind} className="flex items-center justify-between gap-3 rounded-sm border border-border-subtle bg-white px-3 py-2 max-sm:flex-col max-sm:items-stretch">
                      <div className="min-w-0">
                        <code className="block break-all text-[11px] font-mono text-text-secondary">{file.name}</code>
                        {certificateExports[file.kind] && (
                          <p className="mt-0.5 break-all text-[10px] text-text-muted">{certificateExports[file.kind]}</p>
                        )}
                      </div>
                      <Button
                        size="sm"
                        variant={certificateExports[file.kind] ? "secondary" : "primary"}
                        className="shrink-0"
                        disabled={busy}
                        onClick={() => handleExportCertificate(file.kind)}
                      >
                        {busyId === `certificate-${file.kind}` ? <LoaderCircle size={12} className="animate-spin" /> : <Download size={12} />}
                        {certificateExports[file.kind] ? t.settings.server.downloadAgain : file.label}
                      </Button>
                    </div>
                  ))}
                </div>
                <p className="text-[11px] leading-4 text-text-muted">{t.settings.server.generatedCertificateHint}</p>
                <p className="text-[11px] leading-4 text-text-secondary">{t.settings.server.certificateOneTimeHint}</p>
              </div>
            )}
          </div>
        </Dialog>
      )}

      {authTarget && (
        <div className="fixed inset-0 z-50 flex items-center justify-center max-sm:items-end">
          <div
            className="absolute inset-0 bg-black/40"
            onClick={() => { if (!busy) clearAuth(true); }}
          />
          <form
            onSubmit={handleAuthenticate}
            className="relative bg-bg-base border border-border-default rounded-lg shadow-lg w-[420px] max-w-[calc(100vw-32px)] p-5 space-y-4 max-sm:w-full max-sm:max-w-full max-sm:rounded-b-none max-sm:pb-[calc(1.25rem+env(safe-area-inset-bottom))]"
          >
            <div>
              <p className="text-sm font-semibold">
                {t.settings.server.authTitle} · {t.settings.server.authBasic}
              </p>
              {authEndpoint && (
                <code className="mt-2 block break-all text-[11px] font-mono text-text-secondary">{authEndpoint.server_url}</code>
              )}
              <p className="text-xs text-text-muted mt-1">{authDescription}</p>
            </div>

            <label className="block space-y-1.5">
              <span className="text-xs font-medium">{t.settings.server.username}</span>
              <Input
                autoComplete="username"
                autoFocus
                value={username}
                onChange={(event) => setUsername(event.target.value)}
                placeholder={t.settings.server.usernamePlaceholder}
              />
            </label>
            <label className="block space-y-1.5">
              <span className="text-xs font-medium">{t.settings.server.password}</span>
              <Input
                type="password"
                autoComplete="current-password"
                value={password}
                onChange={(event) => setPassword(event.target.value)}
                placeholder={t.settings.server.passwordPlaceholder}
              />
            </label>

            {actionError?.serverId === authTarget.serverId && (
              <p className="text-xs text-red break-words">{actionError.message}</p>
            )}

            <div className="flex justify-end gap-2 pt-2">
              <Button type="button" size="sm" variant="ghost" disabled={busy} onClick={() => clearAuth(true)}>
                {t.settings.poll.cancel}
              </Button>
              <Button type="submit" size="sm" variant="primary" disabled={busy || !credentialsReady}>
                {busy ? t.settings.server.authenticating : t.settings.server.authenticateConnect}
              </Button>
            </div>
          </form>
        </div>
      )}
    </div>
  );
}
