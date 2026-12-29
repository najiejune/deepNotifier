import React, { useEffect, useRef, useState } from "react";
import ReactDOM from "react-dom/client";
import { listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { NotificationDetailDialog } from "@/components/notifications/NotificationItem";
import { I18nProvider } from "@/i18n/I18nProvider";
import { ConfigProvider } from "@/hooks/useConfig";
import { api } from "@/lib/tauri";
import { notificationTags } from "@/lib/notificationStyle";
import type { NotificationEvent } from "@/types";
import detailStyleUrl from "../index.css?url";

type Severity = "Info" | "Warning" | "Critical";

interface ToastAction {
  type: "cli_hook";
  cli_ids: string[];
  install_label: string;
  later_label: string;
  never_label: string;
}

interface ToastItemView {
  id: number;
  type?: string;
  title: string;
  tag?: string;
  tags?: string[];
  description?: string;
  body: string;
  severity: Severity;
  action: ToastAction | null;
}

interface ToastSnapshot {
  toasts: ToastItemView[];
  opacity: number;
}

// Geometry must match src-tauri/src/notifier/toast.rs — the backend sizes the
// window to exactly fit N cards of these dimensions.
const CARD_H = 92;
const ACTION_CARD_H = 132;
const GAP = 8;
// Transparent padding around the cards; the backend enlarges the window by
// the same amount. Only needs to protect the rounded corners from being
// clipped by the window edge (Windows rounds transparent window corners).
// No box-shadow by design: a shadow extending past the window edge gets
// clipped flat and shows as a faint second rectangle around the card.
const PAD = 8;

// Atlassian / Bitbucket icon colors per severity.
const SEVERITY_STYLE: Record<Severity, { icon: string }> = {
  Info: { icon: "#0052CC" },
  Warning: { icon: "#FF8B00" },
  Critical: { icon: "#DE350B" },
};

// Card background is a light Bitbucket blue. The marquee opacity setting
// controls the transparency, but with a floor: below 0.8 the dark desktop
// would bleed through and sink text contrast below readable levels.
function cardBg(opacity: number): string {
  return `rgba(222, 235, 255, ${Math.max(opacity, 0.8)})`;
}

function SeverityGlyph({ severity }: { severity: Severity }) {
  const color = SEVERITY_STYLE[severity].icon;
  if (severity === "Warning") {
    return (
      <svg width="18" height="18" viewBox="0 0 16 16" style={{ flexShrink: 0, marginTop: 1 }}>
        <path d="M8 1.6 L14.8 13.6 H1.2 Z" fill={color} />
        <rect x="7.25" y="6" width="1.5" height="4" rx="0.75" fill="#fff" />
        <circle cx="8" cy="11.6" r="0.9" fill="#fff" />
      </svg>
    );
  }
  return (
    <svg width="18" height="18" viewBox="0 0 16 16" style={{ flexShrink: 0, marginTop: 1 }}>
      <circle cx="8" cy="8" r="7" fill={color} />
      {severity === "Info" ? (
        <>
          <rect x="7.25" y="7" width="1.5" height="4.5" rx="0.75" fill="#fff" />
          <circle cx="8" cy="4.6" r="1" fill="#fff" />
        </>
      ) : (
        <>
          <rect x="7.25" y="3.8" width="1.5" height="5.4" rx="0.75" fill="#fff" />
          <circle cx="8" cy="11.4" r="1" fill="#fff" />
        </>
      )}
    </svg>
  );
}

interface HookInstallResult {
  cli_id: string;
  success: boolean;
  message: string;
}

function ToastCard({ toast, opacity }: { toast: ToastItemView; opacity: number }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const action = toast.action;
  const tags = notificationTags(toast);

  const performAction = async (event: React.MouseEvent, kind: "install" | "later" | "never") => {
    event.stopPropagation();
    if (!action || busy) return;
    setBusy(true);
    setError("");
    try {
      const results = await invoke<HookInstallResult[]>("cli_hook_reminder_action", {
        action: kind,
        cliIds: action.cli_ids,
      });
      if (kind === "install" && results.some((result) => !result.success)) {
        setError(results.filter((result) => !result.success).map((result) => result.message).join("; "));
        return;
      }
      await invoke("toast_dismiss", { id: toast.id });
    } catch (reason) {
      setError(String(reason));
    } finally {
      setBusy(false);
    }
  };

  const buttonStyle: React.CSSProperties = {
    border: "1px solid rgba(9, 30, 66, 0.16)",
    borderRadius: 4,
    minHeight: 28,
    padding: "4px 10px",
    fontSize: 12,
    lineHeight: "16px",
    cursor: busy ? "wait" : "pointer",
    opacity: busy ? 0.55 : 1,
  };

  return (
    <div
      onClick={() => {
        if (!busy) invoke("toast_activate", { id: toast.id }).catch(() => {});
      }}
      onMouseEnter={() => invoke("toast_keepalive", { id: toast.id }).catch(() => {})}
      style={{
        position: "relative",
        width: "100%",
        height: action ? ACTION_CARD_H : CARD_H,
        backgroundColor: cardBg(opacity),
        border: "1px solid rgba(9, 30, 66, 0.14)",
        borderRadius: 8,
        display: "flex",
        alignItems: "flex-start",
        gap: 10,
        padding: action ? "10px 10px 10px 14px" : "14px 10px 14px 14px",
        cursor: busy ? "wait" : "pointer",
        animation: "toast-in 180ms cubic-bezier(0.2, 0, 0, 1)",
      }}
    >
      <SeverityGlyph severity={toast.severity} />
      <div style={{ flex: 1, minWidth: 0, display: "flex", flexDirection: "column", gap: 5 }}>
        <div style={{ display: "flex", alignItems: "flex-start", gap: 8 }}>
          <span
            style={{
              flex: 1,
              minWidth: 0,
              fontSize: 13,
              fontWeight: 600,
              lineHeight: "18px",
              color: "#172B4D",
              whiteSpace: "nowrap",
              overflow: "hidden",
              textOverflow: "ellipsis",
            }}
          >
            {toast.title || tags[0] || toast.type || "Notification"}
          </span>
          <button
            onClick={(event) => {
              event.stopPropagation();
              invoke("toast_dismiss", { id: toast.id }).catch(() => {});
            }}
            disabled={busy}
            style={{
              flexShrink: 0,
              width: 22,
              height: 22,
              border: "none",
              background: "transparent",
              borderRadius: 6,
              color: "#42526E",
              fontSize: 15,
              fontWeight: 600,
              lineHeight: 1,
              cursor: busy ? "wait" : "pointer",
              padding: 0,
            }}
            aria-label="Dismiss"
          >
            ×
          </button>
        </div>
        <div
          style={{
            fontSize: 12,
            lineHeight: "16px",
            color: error ? "#DE350B" : "#42526E",
            display: "-webkit-box",
            WebkitBoxOrient: "vertical",
            WebkitLineClamp: action ? 1 : 2,
            overflow: "hidden",
            wordBreak: "break-word",
          }}
        >
          {error || toast.description || toast.body}
        </div>
        {action && (
          <div style={{ display: "flex", justifyContent: "flex-end", gap: 8, marginTop: 5 }}>
            <button
              disabled={busy}
              onClick={(event) => performAction(event, "install")}
              style={{ ...buttonStyle, background: "#0052CC", color: "#fff", borderColor: "#0052CC" }}
            >
              {busy ? `${action.install_label}…` : action.install_label}
            </button>
            <button
              disabled={busy}
              onClick={(event) => performAction(event, "later")}
              style={{ ...buttonStyle, background: "rgba(255,255,255,0.5)", color: "#172B4D" }}
            >
              {action.later_label}
            </button>
            <button
              disabled={busy}
              onClick={(event) => performAction(event, "never")}
              style={{ ...buttonStyle, background: "transparent", color: "#42526E" }}
            >
              {action.never_label}
            </button>
          </div>
        )}
      </div>
    </div>
  );
}

function Toasts() {
  const isDetailWindow = getCurrentWebviewWindow().label === "notification-detail";
  const [snapshot, setSnapshot] = useState<ToastSnapshot | null>(null);
  const [detail, setDetail] = useState<NotificationEvent | null>(null);
  const [language, setLanguage] = useState("en");
  const [detailStyleReady, setDetailStyleReady] = useState(false);
  const [detailReady, setDetailReady] = useState(false);
  const detailRef = useRef<NotificationEvent | null>(null);
  const detailCloseInFlight = useRef(false);

  const applyDetail = (next: NotificationEvent | null) => {
    if (detailRef.current?.id === next?.id) return;
    detailRef.current = next;
    setDetailReady(false);
    setDetail(next);
  };

  const closeDetail = () => {
    if (detailCloseInFlight.current) return;
    detailCloseInFlight.current = true;
    applyDetail(null);
    void invoke("notification_detail_close")
      .catch(() => {})
      .finally(() => {
        detailCloseInFlight.current = false;
      });
  };

  useEffect(() => {
    if (!detail) {
      setDetailStyleReady(false);
      setDetailReady(false);
    }
  }, [detail]);

  useEffect(() => {
    if (!isDetailWindow || !detail || !detailStyleReady) return;
    const timer = window.setTimeout(() => {
      const element = document.querySelector<HTMLElement>("#toast-root section[role='dialog']");
      if (!element) return;
      element.style.maxHeight = "none";
      const height = Math.ceil(element.getBoundingClientRect().height);
      element.style.maxHeight = "100dvh";
      if (height > 0) {
        void invoke("notification_detail_resize", { height }).catch(() => setDetailReady(true));
      }
    }, 0);
    return () => window.clearTimeout(timer);
  }, [detail, detailStyleReady]);

  // State acquisition: push events + 1s polling. Same rationale as the
  // marquee page: on hybrid-GPU machines a webview can silently stop
  // receiving Tauri events, so polling get_toast_state is the fallback.
  useEffect(() => {
    const apply = (next: ToastSnapshot | null) =>
      setSnapshot((prev) =>
        JSON.stringify(prev) === JSON.stringify(next) ? prev : next,
      );

    const pull = () => {
      invoke<ToastSnapshot | null>("get_toast_state")
        .then(apply)
        .catch(() => {});
      invoke<NotificationEvent | null>("get_notification_detail")
        .then((next) => {
          if (!detailCloseInFlight.current) applyDetail(next);
        })
        .catch(() => {});
    };
    pull();
    const pollTimer = setInterval(pull, 1000);

    const unlisten = listen<ToastSnapshot>("toast-state", (e) => apply(e.payload));
    const unlistenDetail = listen<NotificationEvent>("notification-detail", (event) => {
      if (!detailCloseInFlight.current) applyDetail(event.payload);
    });
    const unlistenDetailReady = listen("notification-detail-ready", () => setDetailReady(true));
    const unlistenDetailClose = listen("notification-detail-closed", () => applyDetail(null));
    api.getConfig().then((config) => setLanguage(config.general.language)).catch(() => {});
    return () => {
      clearInterval(pollTimer);
      unlisten.then((f) => f());
      unlistenDetail.then((f) => f());
      unlistenDetailReady.then((f) => f());
      unlistenDetailClose.then((f) => f());
    };
  }, []);

  if (isDetailWindow) {
    if (!detail) return null;
    return (
      <I18nProvider language={language}>
        <link rel="stylesheet" href={detailStyleUrl} onLoad={() => setDetailStyleReady(true)} />
        {detailStyleReady && (
          <ConfigProvider>
            <div style={{ width: "100vw", height: "100vh", background: "transparent", display: "flex", alignItems: "center", justifyContent: "center", visibility: detailReady ? "visible" : "hidden" }}>
              <NotificationDetailDialog event={detail} onClose={closeDetail} onOpened={setDetail} windowDraggable />
            </div>
          </ConfigProvider>
        )}
      </I18nProvider>
    );
  }

  const toasts = snapshot?.toasts ?? [];
  if (toasts.length === 0) return null;

  return (
    <div
      style={{
        width: "100vw",
        display: "flex",
        flexDirection: "column",
        gap: GAP,
        padding: PAD,
      }}
    >
      {toasts.map((t) => (
        <ToastCard key={t.id} toast={t} opacity={snapshot?.opacity ?? 0.9} />
      ))}
    </div>
  );
}

ReactDOM.createRoot(document.getElementById("toast-root")!).render(
  <React.StrictMode>
    <Toasts />
  </React.StrictMode>,
);
