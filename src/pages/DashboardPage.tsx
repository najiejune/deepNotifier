import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Bell, BellOff, Search, SlidersHorizontal, Trash2, X } from "lucide-react";
import { useNavigate } from "react-router-dom";
import { useNotifications } from "@/hooks/useNotifications";
import { useConfig } from "@/hooks/useConfig";
import { useDnd } from "@/hooks/useDnd";
import { usePlatform } from "@/hooks/usePlatform";
import { useI18n } from "@/i18n";
import {
  NotificationDetailSheet,
  NotificationItem,
} from "@/components/notifications/NotificationItem";
import { ClearNotificationsDialog } from "@/components/notifications/ClearNotificationsDialog";
import { Button } from "@/components/ui/Button";
import { Input } from "@/components/ui/Input";
import { Select } from "@/components/ui/Select";
import { cn } from "@/lib/cn";
import { api, onEvent } from "@/lib/tauri";
import type { NotificationEvent, NotificationSource, ServerStatus } from "@/types";

function sourceToString(s: NotificationSource): string {
  if (typeof s === "object" && "Poll" in s) return s.Poll.endpoint_name;
  if (typeof s === "object" && "Hook" in s) return `Hook: ${s.Hook.cli_name}`;
  return s;
}

function MobileConnectionStatus() {
  const t = useI18n();
  const navigate = useNavigate();
  const [statuses, setStatuses] = useState<ServerStatus[]>([]);

  useEffect(() => {
    api.getMobileServerStatus().then(setStatuses).catch(() => {});
    const unlisten = onEvent<ServerStatus>("server-status", (status) => {
      setStatuses((current) => {
        const exists = current.some((item) => item.server_id === status.server_id);
        return exists
          ? current.map((item) => item.server_id === status.server_id ? status : item)
          : [...current, status];
      });
    });
    const unlistenRemoved = onEvent<string>("server-removed", (serverId) => {
      setStatuses((current) => current.filter((status) => status.server_id !== serverId));
    });
    return () => {
      unlisten.then((fn) => fn()).catch(() => {});
      unlistenRemoved.then((fn) => fn()).catch(() => {});
    };
  }, []);

  const onlineCount = statuses.filter((status) => status.state === "online").length;
  const state = onlineCount > 0
    ? "online"
    : statuses.some((status) => status.state === "connecting") ? "connecting" : "offline";
  const stateLabel = {
    offline: t.settings.server.stateOffline,
    connecting: t.settings.server.stateConnecting,
    online: t.settings.server.stateOnline,
  }[state];

  return (
    <button
      type="button"
      onClick={() => navigate("/settings?section=subscription")}
      className="flex min-h-11 w-full items-center gap-2.5 rounded-md border border-border-subtle bg-white px-3 py-2 text-left shadow-sm"
    >
      <span
        className={cn(
          "h-2 w-2 shrink-0 rounded-full",
          state === "online" && "bg-cyan",
          state === "connecting" && "animate-pulse bg-amber-400",
          state === "offline" && "bg-border-strong",
        )}
      />
      <span className="text-xs font-medium text-text">{stateLabel}</span>
      <span className="min-w-0 flex-1 truncate text-right text-[11px] text-text-muted">
        {statuses.length === 0
          ? t.mobile.subscriptionHint
          : statuses.find((status) => status.last_error)?.last_error ||
            `${onlineCount}/${statuses.length} · ${statuses.find((status) => status.state === "online")?.display_name || statuses[0].server_url}`}
      </span>
    </button>
  );
}

export function DashboardPage() {
  const t = useI18n();
  const { isMobile } = usePlatform();
  const { config } = useConfig();
  const { notifications, clear, clearBefore } = useNotifications(config.notification.max_history);
  const { effectiveDnd, scheduledDnd, toggle } = useDnd();
  const [newIds, setNewIds] = useState<Set<string>>(new Set());
  const [search, setSearch] = useState("");
  const [severityFilter, setSeverityFilter] = useState("all");
  const [sourceFilter, setSourceFilter] = useState("all");
  const [dateFrom, setDateFrom] = useState("");
  const [dateTo, setDateTo] = useState("");
  const [filtersOpen, setFiltersOpen] = useState(false);
  const [selected, setSelected] = useState<NotificationEvent | null>(null);
  const [cleanupOpen, setCleanupOpen] = useState(false);
  const [cleanupResult, setCleanupResult] = useState<string | null>(null);
  const prevLen = useRef(0);

  useEffect(() => {
    if (notifications.length > prevLen.current) {
      const newest = notifications.slice(0, notifications.length - prevLen.current);
      setNewIds(new Set(newest.map((n) => n.id)));
      const timeout = setTimeout(() => setNewIds(new Set()), 800);
      prevLen.current = notifications.length;
      return () => clearTimeout(timeout);
    }
    prevLen.current = notifications.length;
  }, [notifications]);

  const sources = useMemo(() => {
    const set = new Set<string>();
    notifications.forEach((n) => set.add(sourceToString(n.source)));
    return Array.from(set);
  }, [notifications]);

  const filtered = useMemo(() => {
    return notifications.filter((n) => {
      if (severityFilter !== "all" && n.severity !== severityFilter) return false;
      if (sourceFilter !== "all" && sourceToString(n.source) !== sourceFilter) return false;
      if (search) {
        const q = search.toLowerCase();
        if (!n.title.toLowerCase().includes(q) && !n.body.toLowerCase().includes(q)) {
          return false;
        }
      }
      if (dateFrom || dateTo) {
        const ts = new Date(n.timestamp).getTime();
        if (dateFrom && ts < new Date(dateFrom).getTime()) return false;
        if (dateTo) {
          const end = new Date(dateTo);
          end.setHours(23, 59, 59, 999);
          if (ts > end.getTime()) return false;
        }
      }
      return true;
    });
  }, [notifications, search, severityFilter, sourceFilter, dateFrom, dateTo]);

  const hasExtraFilters = severityFilter !== "all" || sourceFilter !== "all" || !!dateFrom || !!dateTo;

  const handleCleared = (count: number) => {
    setSelected(null);
    setCleanupOpen(false);
    setCleanupResult(t.history.clearResult.replace("{count}", String(count)));
  };

  const handleOpen = useCallback((event: NotificationEvent) => {
    setSelected(event);
    if (!event.device_state?.opened_at) {
      void api.mobileNotificationFeedback(event.id, "opened").catch(() => {});
    }
  }, []);

  return (
    <div className={cn("flex h-full flex-col space-y-4", isMobile ? "space-y-3 p-3" : "p-5")}>
      <header className="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h1 className="text-lg font-semibold tracking-tight text-text">
            {t.dashboard.title}
          </h1>
          <p className="mt-0.5 font-mono text-xs text-text-muted">
            {filtered.length} {t.history.of} {notifications.length} {t.history.entries}
          </p>
          {cleanupResult && <p className="mt-1 text-xs text-emerald-700">{cleanupResult}</p>}
        </div>
        <div className="flex items-center gap-2">
          {!isMobile && (
            <button
              onClick={toggle}
              className={cn(
                "flex items-center gap-2 rounded-sm border px-3 py-1.5 text-xs font-medium transition-all duration-200",
                effectiveDnd
                  ? "border-red/15 bg-red-dim text-red hover:bg-red/10"
                  : "border-border-subtle bg-white text-text-secondary shadow-sm hover:border-border-default",
              )}
            >
              {effectiveDnd ? <BellOff size={12} /> : <Bell size={12} />}
              {scheduledDnd ? t.dashboard.dndScheduled : effectiveDnd ? t.dashboard.dndActive : t.dashboard.dndOff}
            </button>
          )}
          <Button
            size="sm"
            variant={isMobile ? "ghost" : "secondary"}
            onClick={() => {
              setCleanupResult(null);
              setCleanupOpen(true);
            }}
            disabled={notifications.length === 0}
          >
            <Trash2 size={12} /> {t.history.clearNotifications}
          </Button>
        </div>
      </header>

      {isMobile && <MobileConnectionStatus />}

      <div className="space-y-2">
        <div className="flex items-center gap-2">
          <div className="relative min-w-0 flex-1">
            <Search
              size={12}
              className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 text-text-muted"
            />
            <Input
              placeholder={t.history.search}
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              className="pl-7 text-xs"
            />
          </div>
          {isMobile && (
            <button
              type="button"
              aria-label={t.mobile.filters}
              aria-expanded={filtersOpen}
              onClick={() => setFiltersOpen((open) => !open)}
              className={cn(
                "relative flex h-8 w-10 shrink-0 items-center justify-center rounded-sm border bg-white",
                hasExtraFilters
                  ? "border-accent/30 text-accent"
                  : "border-border-subtle text-text-secondary",
              )}
            >
              <SlidersHorizontal size={16} />
              {hasExtraFilters && (
                <span className="absolute right-1 top-1 h-1.5 w-1.5 rounded-full bg-accent" />
              )}
            </button>
          )}
        </div>

        {(!isMobile || filtersOpen) && (
          <div className={cn("space-y-2", isMobile && "rounded-md border border-border-subtle bg-white p-3")}>
            <div className="flex flex-wrap items-center gap-2">
              <Select
                value={severityFilter}
                onChange={(e) => setSeverityFilter(e.target.value)}
                options={[
                  { value: "all", label: t.history.allSeverity },
                  { value: "Info", label: t.notification.info },
                  { value: "Warning", label: t.notification.warning },
                  { value: "Critical", label: t.notification.critical },
                ]}
                className={isMobile ? "min-w-0 flex-1" : "w-28"}
              />
              <Select
                value={sourceFilter}
                onChange={(e) => setSourceFilter(e.target.value)}
                options={[
                  { value: "all", label: t.history.allSources },
                  ...sources.map((s) => ({ value: s, label: s })),
                ]}
                className={isMobile ? "min-w-0 flex-1" : "w-32"}
              />
            </div>
            <div className={cn("flex flex-wrap items-center gap-2", isMobile && "grid grid-cols-[1fr_auto_1fr_auto]")}>
              <Input
                type="date"
                aria-label={t.history.dateFrom}
                value={dateFrom}
                onChange={(e) => setDateFrom(e.target.value)}
                className={isMobile ? "min-w-0 text-xs" : "w-36 text-xs"}
              />
              <span className="text-[11px] text-text-muted">{t.history.dateTo}</span>
              <Input
                type="date"
                aria-label={t.history.dateTo}
                value={dateTo}
                onChange={(e) => setDateTo(e.target.value)}
                className={isMobile ? "min-w-0 text-xs" : "w-36 text-xs"}
              />
              {(dateFrom || dateTo) && (
                <button
                  type="button"
                  aria-label={t.mobile.clearDates}
                  onClick={() => { setDateFrom(""); setDateTo(""); }}
                  className="flex h-8 w-8 items-center justify-center text-text-muted"
                >
                  <X size={14} />
                </button>
              )}
            </div>
          </div>
        )}
      </div>

      <div className="flex-1 space-y-1.5 overflow-auto pr-1">
        {filtered.length === 0 ? (
          <div className="py-12 text-center">
            {notifications.length === 0 && (
              <Bell size={24} className="mx-auto mb-2 text-text-muted/30" />
            )}
            <p className="text-xs text-text-muted">
              {notifications.length === 0
                ? isMobile ? t.dashboard.noNotificationsMobile : t.dashboard.noNotifications
                : t.history.noMatching}
            </p>
          </div>
        ) : (
          filtered.map((n) => (
            <NotificationItem
              key={n.id}
              event={n}
              isNew={newIds.has(n.id)}
              onOpen={handleOpen}
            />
          ))
        )}
      </div>

      {cleanupOpen && (
        <ClearNotificationsDialog
          onClose={() => setCleanupOpen(false)}
          onClearAll={clear}
          onClearBefore={clearBefore}
          onCleared={handleCleared}
        />
      )}
      {selected && <NotificationDetailSheet event={selected} onClose={() => setSelected(null)} onOpened={setSelected} />}
    </div>
  );
}
