import { memo, useEffect, useRef, useState } from "react";
import {
  Github,
  Gitlab,
  Clock,
  Timer,
  Radio,
  Terminal,
  ArrowUpRight,
  AlertTriangle,
  Info,
  AlertCircle,
  Bell,
  ExternalLink,
  Tag,
  X,
  SquareTerminal,
  ArrowLeft,
} from "lucide-react";
import { NotificationHandlingPanel } from "@/components/notifications/NotificationHandlingPanel";
import { cn } from "@/lib/cn";
import { Button } from "@/components/ui/Button";
import { useConfig } from "@/hooks/useConfig";
import { useI18n } from "@/i18n";
import { usePlatform } from "@/hooks/usePlatform";
import { notificationFieldStyle, notificationTags } from "@/lib/notificationStyle";
import { matchedHandlingRule } from "@/lib/notificationHandling";
import type { NotificationEvent, NotificationSource } from "@/types";

function getSourceLabel(source: NotificationSource) {
  if (source === "GitHub") return "GitHub";
  if (source === "GitLab") return "GitLab";
  if (source === "Bitbucket") return "Bitbucket";
  if (source === "Custom") return "Custom";
  if (source === "Timer") return "Timer";
  if (source === "Pomodoro") return "Pomodoro";
  if (source === "System") return "System";
  if (typeof source === "object" && "Poll" in source)
    return source.Poll.endpoint_name;
  if (typeof source === "object" && "Hook" in source)
    return source.Hook.cli_name;
  return "Unknown";
}

function SourceIcon({ source }: { source: NotificationSource }) {
  const cls = "shrink-0";
  if (source === "GitHub") return <Github size={14} className={cls} />;
  if (source === "GitLab") return <Gitlab size={14} className={cls} />;
  if (source === "Bitbucket") return <Radio size={14} className={cls} />;
  if (source === "Custom") return <Radio size={14} className={cls} />;
  if (source === "Timer") return <Clock size={14} className={cls} />;
  if (source === "Pomodoro") return <Timer size={14} className={cls} />;
  if (source === "System") return <Radio size={14} className={cls} />;
  if (typeof source === "object" && "Hook" in source) return <Terminal size={14} className={cls} />;
  return <Radio size={14} className={cls} />;
}

const severityStyles = {
  Info: {
    border: "border-l-[#00875A]",
    bg: "bg-cyan-dim",
    icon: "text-cyan",
  },
  Warning: {
    border: "border-l-[#FF8B00]",
    bg: "bg-orange-50",
    icon: "text-orange-600",
  },
  Critical: {
    border: "border-l-red",
    bg: "bg-red-dim",
    icon: "text-red",
  },
} as const;

function SeverityBadge({ severity }: { severity: NotificationEvent["severity"] }) {
  const t = useI18n();
  const icons = { Info: Info, Warning: AlertTriangle, Critical: AlertCircle };
  const labels = { Info: t.notification.info, Warning: t.notification.warning, Critical: t.notification.critical };
  const Icon = icons[severity];
  return (
    <span
      className={cn(
        "inline-flex items-center gap-1 text-[10px] font-medium",
        severityStyles[severity].icon,
      )}
    >
      <Icon size={10} />
      {labels[severity] || severity}
    </span>
  );
}

function PopupStateBadge({ event }: { event: NotificationEvent }) {
  const t = useI18n();
  const state = event.device_state;
  if (!state?.popup_shown && !state?.opened_at) return null;
  const viewed = Boolean(state.opened_at);

  return (
    <span
      className={cn(
        "inline-flex items-center gap-1 rounded-sm px-1.5 py-0.5 text-[10px] font-medium",
        viewed ? "bg-cyan-dim text-cyan" : "bg-bg-layer text-text-muted",
      )}
    >
      <span className="h-1 w-1 rounded-full bg-current" />
      {viewed ? t.notification.popupViewed : t.notification.popupUnclicked}
    </span>
  );
}

function formatTimestamp(ts: string) {
  const t = useI18n();
  const date = new Date(ts);
  const now = new Date();
  const diffMs = now.getTime() - date.getTime();
  const diffMins = Math.floor(diffMs / 60000);

  if (diffMins < 1) return t.notification.justNow;
  if (diffMins < 60) return `${diffMins}${t.notification.mAgo}`;
  const diffHours = Math.floor(diffMins / 60);
  if (diffHours < 24) return `${diffHours}${t.notification.hAgo}`;
  return date.toLocaleDateString();
}

export const NotificationItem = memo(function NotificationItem({
  event,
  isNew,
  onOpen,
}: {
  event: NotificationEvent;
  isNew?: boolean;
  onOpen?: (event: NotificationEvent) => void;
}) {
  const s = severityStyles[event.severity];
  const tags = notificationTags(event);
  const t = useI18n();
  const { config } = useConfig();
  const { isMobile } = usePlatform();
  const matchedRule = matchedHandlingRule(config.notification_handling.rules, event);
  const handlingLabel = matchedRule?.cli_id
    ? t.notification.handling.useCli.replace("{cli}", matchedRule.cli_id)
    : t.notification.handling.chooseCli;

  return (
    <div
      className={cn(
        "notification-item bg-white border border-border-subtle border-l-2 rounded-sm px-3 py-2.5 transition-all duration-300 group shadow-sm",
        s.border,
        s.bg,
        isNew && "animate-slide-up",
        onOpen && "cursor-pointer active:bg-bg-layer",
      )}
      onClick={onOpen ? () => onOpen(event) : undefined}
      onKeyDown={onOpen ? (e) => {
        if (e.key === "Enter" || e.key === " ") {
          e.preventDefault();
          onOpen(event);
        }
      } : undefined}
      role={onOpen ? "button" : undefined}
      tabIndex={onOpen ? 0 : undefined}
    >
      <div className="flex items-start gap-2.5">
        <div className={cn("mt-0.5", s.icon)}>
          <SourceIcon source={event.source} />
        </div>
        <div className="flex-1 min-w-0">
          <div className="flex items-center gap-2 flex-wrap">
            <span className="text-xs font-medium text-text truncate">
              {event.title || tags[0] || event.type || getSourceLabel(event.source)}
            </span>
            <SeverityBadge severity={event.severity} />
            <PopupStateBadge event={event} />
          </div>
          <p className="text-xs text-text-secondary mt-0.5 line-clamp-2">
            {event.body || event.description}
          </p>
          <div className="flex items-center gap-2 mt-1.5">
            <span className="text-[10px] font-mono text-text-muted">
              {getSourceLabel(event.source)}
            </span>
            <span className="text-[10px] text-text-muted/70">
              {formatTimestamp(event.timestamp)}
            </span>
            {onOpen && config.notification_handling.enabled && matchedRule && !isMobile && (
              <button
                type="button"
                title={handlingLabel}
                aria-label={handlingLabel}
                className="ml-auto inline-flex h-6 w-6 items-center justify-center rounded-sm text-text-muted hover:bg-white hover:text-accent"
                onClick={(clickEvent) => {
                  clickEvent.stopPropagation();
                  onOpen(event);
                }}
              >
                <SquareTerminal size={13} />
              </button>
            )}
            {event.url && (
              <a
                href={event.url}
                target="_blank"
                rel="noopener noreferrer"
                className="ml-auto text-text-muted hover:text-accent transition-colors"
                onClick={(e) => e.stopPropagation()}
              >
                <ArrowUpRight size={12} />
              </a>
            )}
          </div>
        </div>
      </div>
    </div>
  );
});

export function NotificationDetailDialog({
  event,
  onClose,
  isMobile = false,
  windowDraggable = false,
  dialogDraggable = false,
  onOpened,
}: {
  event: NotificationEvent;
  onClose: () => void;
  isMobile?: boolean;
  windowDraggable?: boolean;
  dialogDraggable?: boolean;
  onOpened?: (event: NotificationEvent) => void;
}) {
  const t = useI18n();
  const { config } = useConfig();
  const tags = notificationTags(event);
  const handlingRule = matchedHandlingRule(config.notification_handling.rules, event);
  const [handlingOpen, setHandlingOpen] = useState(false);
  const title = event.title.trim() || tags[0] || event.type?.trim() || t.notification.untitled;
  const description = event.description?.trim();
  const body = event.body.trim();
  const priority = {
    Info: { label: t.notification.priorityLow, className: "bg-slate-100 text-slate-600" },
    Warning: { label: t.notification.priorityMedium, className: "bg-amber-50 text-amber-700" },
    Critical: { label: t.notification.priorityHigh, className: "bg-red-dim text-red" },
  }[event.severity];
  const [dialogOffset, setDialogOffset] = useState({ x: 0, y: 0 });
  const dragState = useRef<{
    pointerId: number;
    startX: number;
    startY: number;
    originX: number;
    originY: number;
    baseLeft: number;
    baseTop: number;
    width: number;
    height: number;
  } | null>(null);

  const startDialogDrag = (pointerEvent: React.PointerEvent<HTMLDivElement>) => {
    if (!dialogDraggable || pointerEvent.button !== 0) return;
    const dialog = pointerEvent.currentTarget.closest("section");
    if (!dialog) return;
    const rect = dialog.getBoundingClientRect();
    dragState.current = {
      pointerId: pointerEvent.pointerId,
      startX: pointerEvent.clientX,
      startY: pointerEvent.clientY,
      originX: dialogOffset.x,
      originY: dialogOffset.y,
      baseLeft: rect.left - dialogOffset.x,
      baseTop: rect.top - dialogOffset.y,
      width: rect.width,
      height: rect.height,
    };
    pointerEvent.currentTarget.setPointerCapture(pointerEvent.pointerId);
    pointerEvent.preventDefault();
  };

  const moveDialog = (pointerEvent: React.PointerEvent<HTMLDivElement>) => {
    const drag = dragState.current;
    if (!drag || drag.pointerId !== pointerEvent.pointerId) return;
    const nextX = drag.originX + pointerEvent.clientX - drag.startX;
    const nextY = drag.originY + pointerEvent.clientY - drag.startY;
    const minX = 8 - drag.baseLeft;
    const maxX = window.innerWidth - drag.baseLeft - drag.width - 8;
    const minY = 8 - drag.baseTop;
    const maxY = window.innerHeight - drag.baseTop - drag.height - 8;
    setDialogOffset({
      x: Math.min(Math.max(nextX, minX), Math.max(minX, maxX)),
      y: Math.min(Math.max(nextY, minY), Math.max(minY, maxY)),
    });
  };

  const stopDialogDrag = (pointerEvent: React.PointerEvent<HTMLDivElement>) => {
    if (dragState.current?.pointerId !== pointerEvent.pointerId) return;
    dragState.current = null;
    if (pointerEvent.currentTarget.hasPointerCapture(pointerEvent.pointerId)) {
      pointerEvent.currentTarget.releasePointerCapture(pointerEvent.pointerId);
    }
  };

  useEffect(() => {
    const handleKeyDown = (keyboardEvent: KeyboardEvent) => {
      if (keyboardEvent.key !== "Escape") return;
      if (handlingOpen) {
        setHandlingOpen(false);
      } else {
        onClose();
      }
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [onClose, handlingOpen]);

  const handlingVisible = handlingOpen && config.notification_handling.enabled && Boolean(handlingRule);

  return (
    <section
      role="dialog"
      aria-modal="true"
      aria-label={title}
      className={cn(
        "relative flex max-h-[85dvh] w-full flex-col overflow-hidden bg-white",
        isMobile
          ? "rounded-t-2xl"
          : "max-w-[720px] rounded-xl border border-border-subtle shadow-xl",
      )}
      style={{
        paddingBottom: isMobile ? "env(safe-area-inset-bottom)" : undefined,
        transform: dialogDraggable
          ? `translate(${dialogOffset.x}px, ${dialogOffset.y}px)`
          : undefined,
      }}
    >
      <div className="min-h-0 flex-1 overflow-y-auto px-5 py-5 sm:px-6">
        {handlingVisible ? (
          <>
            <header className="mb-4 flex items-center gap-2">
              <Button
                type="button"
                variant="ghost"
                size="sm"
                className="shrink-0 px-2"
                onClick={() => setHandlingOpen(false)}
              >
                <ArrowLeft size={14} /> {t.notification.handling.backToDetails}
              </Button>
              <div
                data-tauri-drag-region={windowDraggable ? "deep" : undefined}
                className={cn(
                  "min-w-0 flex-1",
                  (windowDraggable || dialogDraggable) && "cursor-move",
                )}
                style={{ touchAction: dialogDraggable ? "none" : undefined }}
                onPointerDown={startDialogDrag}
                onPointerMove={moveDialog}
                onPointerUp={stopDialogDrag}
                onPointerCancel={stopDialogDrag}
              >
                <h2 className="text-sm font-semibold">{t.notification.handling.title}</h2>
                <p className="mt-0.5 truncate text-xs text-text-muted">{title}</p>
              </div>
              <button
                type="button"
                onClick={onClose}
                aria-label={t.mobile.close}
                className="flex h-9 w-9 shrink-0 items-center justify-center rounded-lg text-text-muted outline-none transition-colors hover:bg-bg-layer hover:text-text focus-visible:ring-2 focus-visible:ring-accent"
              >
                <X size={19} />
              </button>
            </header>
            <NotificationHandlingPanel event={event} onOpened={onOpened} />
          </>
        ) : (
          <>
        {isMobile && <div className="mx-auto mb-4 h-1 w-10 rounded-full bg-border-default" />}
        <header>
          <div className="flex items-center gap-3">
            <div
              data-tauri-drag-region={windowDraggable ? "deep" : undefined}
              className={cn(
                "flex min-w-0 flex-1 items-center gap-3",
                (windowDraggable || dialogDraggable) && "cursor-move",
              )}
              style={{ touchAction: dialogDraggable ? "none" : undefined }}
              onPointerDown={startDialogDrag}
              onPointerMove={moveDialog}
              onPointerUp={stopDialogDrag}
              onPointerCancel={stopDialogDrag}
            >
              <span
                className="flex h-11 w-11 shrink-0 items-center justify-center rounded-xl bg-accent-dim text-accent"
                style={notificationFieldStyle(event.styles?.type)}
              >
                <Bell size={21} />
              </span>
              <div className="min-w-0 flex-1">
                <h2 className="text-xl font-semibold tracking-tight text-text">
                  {t.notification.detailsTitle}
                </h2>
                <p className="mt-0.5 text-sm text-text-muted">Notification Details</p>
              </div>
            </div>
            <button
              type="button"
              onClick={onClose}
              aria-label={t.mobile.close}
              className="flex h-9 w-9 shrink-0 items-center justify-center rounded-lg text-text-muted outline-none transition-colors hover:bg-bg-layer hover:text-text focus-visible:ring-2 focus-visible:ring-accent"
            >
              <X size={19} />
            </button>
          </div>

          <div className="mt-5 flex flex-wrap items-center gap-x-3 gap-y-2">
            {tags.map((tag) => (
              <span
                key={tag}
                className="inline-flex items-center gap-1.5 rounded-full border border-violet-200 bg-violet-50 px-3 py-1 text-xs font-medium text-violet-700"
                style={notificationFieldStyle(event.styles?.tag)}
              >
                <Tag size={12} />
                {tag}
              </span>
            ))}
            <h3
              className={cn(
                "min-w-0 break-words text-xl font-semibold leading-7 tracking-tight text-text",
                event.styles?.title?.background_color && "rounded-md px-2 py-1",
              )}
              style={notificationFieldStyle(event.styles?.title)}
            >
              {title}
            </h3>
          </div>

          <div className="mt-4 flex flex-wrap items-center gap-2 border-b border-border-subtle pb-4 text-xs text-text-muted">
            <span className="rounded-full bg-bg-layer px-2.5 py-1">
              {t.notification.source}: {getSourceLabel(event.source)}
            </span>
            <span className={cn("rounded-full px-2.5 py-1", priority.className)}>
              {t.notification.priority}: {priority.label}
            </span>
            {event.type?.trim() && (
              <span
                className="rounded-full bg-cyan-dim px-2.5 py-1 text-cyan"
                style={notificationFieldStyle(event.styles?.type)}
              >
                {event.type.trim()}
              </span>
            )}
            <time className="px-1 py-1">
              {t.notification.time}: {new Date(event.timestamp).toLocaleString()}
            </time>
          </div>
        </header>

        {description && (
          <p
            className={cn(
              "mt-5 select-text whitespace-pre-wrap break-words text-[15px] leading-7 text-text",
              event.styles?.description?.background_color && "rounded-lg px-3 py-2",
            )}
            style={notificationFieldStyle(event.styles?.description)}
          >
            {description}
          </p>
        )}
        {(body || !description) && (
          <div
            className="mt-4 select-text whitespace-pre-wrap break-words rounded-lg border border-border-subtle bg-[#f8fafc] px-4 py-3.5 text-sm leading-7 text-text-secondary"
            style={notificationFieldStyle(event.styles?.body)}
          >
            {body || t.mobile.noBody}
          </div>
        )}
        {!isMobile && config.notification_handling.enabled && handlingRule && (
          <Button
            type="button"
            variant="primary"
            className="mt-5 h-9 w-full"
            onClick={() => setHandlingOpen(true)}
          >
            <SquareTerminal size={15} /> {t.notification.handling.openCliHandling}
          </Button>
        )}
          </>
        )}
      </div>

      {!handlingVisible && (
      <footer className="flex shrink-0 flex-wrap justify-end gap-2 border-t border-border-subtle bg-white px-5 py-4 sm:px-6">
        <Button type="button" variant="secondary" onClick={onClose} className="h-10 min-w-20 px-4">
          {t.mobile.close}
        </Button>
        {event.url && (
          <a
            href={event.url}
            target="_blank"
            rel="noopener noreferrer"
            className="inline-flex h-10 items-center justify-center gap-2 rounded-md bg-accent px-4 text-sm font-medium text-white shadow-sm transition-colors hover:bg-[#0065ff]"
          >
            <ExternalLink size={15} />
            {t.notification.proceed}
          </a>
        )}
      </footer>
      )}
    </section>
  );
}

export function NotificationDetailSheet({
  event,
  onClose,
  onOpened,
}: {
  event: NotificationEvent;
  onClose: () => void;
  onOpened?: (event: NotificationEvent) => void;
}) {
  const t = useI18n();
  const { isMobile } = usePlatform();

  return (
    <div className={cn(
      "fixed inset-0 z-50 flex justify-center",
      isMobile ? "items-end" : "items-center p-5",
    )}>
      <button
        type="button"
        aria-label={t.mobile.close}
        className="absolute inset-0 bg-black/40"
        onClick={onClose}
      />
      <NotificationDetailDialog
        event={event}
        onClose={onClose}
        isMobile={isMobile}
        dialogDraggable={!isMobile}
        onOpened={onOpened}
      />
    </div>
  );
}
