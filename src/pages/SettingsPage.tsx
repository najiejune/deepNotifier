import { useEffect, useState } from "react";
import { useSearchParams } from "react-router-dom";
import {
  Globe,
  Webhook,
  Rss,
  Bell,
  Moon,
  Clock,
  Terminal,
  RotateCcw,
  AlertTriangle,
  CircleHelp,
  ChevronRight,
  ArrowLeft,
  ListChecks,
} from "lucide-react";
import { cn } from "@/lib/cn";
import { useConfig } from "@/hooks/useConfig";
import { usePlatform } from "@/hooks/usePlatform";
import { useI18n } from "@/i18n";
import { Button } from "@/components/ui/Button";
import { GeneralSettings } from "@/components/settings/GeneralSettings";
import { PollSettings } from "@/components/settings/PollSettings";
import { AlertSettings } from "@/components/settings/AlertSettings";
import { MobileAlertSettings } from "@/components/settings/MobileAlertSettings";
import { DndSettings } from "@/components/settings/DndSettings";
import { PomodoroSettings } from "@/components/settings/PomodoroSettings";
import { HookSettings } from "@/components/settings/HookSettings";
import { SubscriptionSettings } from "@/components/settings/SubscriptionSettings";
import { HelpAbout } from "@/components/settings/HelpAbout";
import { NotificationHandlingSettings } from "@/components/settings/NotificationHandlingSettings";

type Section =
  | "general"
  | "poll"
  | "subscription"
  | "notification"
  | "handling"
  | "dnd"
  | "pomodoro"
  | "hook"
  | "help";

const DESKTOP_SECTIONS: Section[] = [
  "general",
  "notification",
  "subscription",
  "poll",
  "handling",
  "hook",
  "dnd",
  "pomodoro",
  "help",
];
const MOBILE_SECTIONS: Section[] = ["subscription", "notification", "general", "help"];

export function SettingsPage() {
  const { config, loading, update, reset } = useConfig();
  const { isMobile } = usePlatform();
  const t = useI18n();
  const [activeSection, setActiveSection] = useState<Section>(
    isMobile ? "subscription" : "general",
  );
  const [mobileDetailOpen, setMobileDetailOpen] = useState(false);
  const [confirmReset, setConfirmReset] = useState(false);
  const [searchParams] = useSearchParams();

  useEffect(() => {
    const requested = searchParams.get("section") as Section | null;
    if (!requested || !DESKTOP_SECTIONS.includes(requested)) return;
    if (isMobile && !MOBILE_SECTIONS.includes(requested)) return;
    setActiveSection(requested);
    if (isMobile) setMobileDetailOpen(true);
  }, [searchParams, isMobile]);

  if (loading) {
    return (
      <div className="p-5">
        <span className="text-xs text-text-muted">Loading...</span>
      </div>
    );
  }

  const allSections: { id: Section; label: string; title: string; icon: typeof Globe }[] = [
    { id: "general", label: t.settings.nav.general, title: t.settings.sections.general, icon: Globe },
    { id: "notification", label: t.settings.nav.notifications, title: t.settings.sections.notifications, icon: Bell },
    { id: "subscription", label: t.settings.nav.subscription, title: t.settings.sections.subscription, icon: Webhook },
    { id: "poll", label: t.settings.nav.poll, title: t.settings.sections.poll, icon: Rss },
    { id: "handling", label: t.settings.nav.handling, title: t.settings.sections.handling, icon: ListChecks },
    { id: "hook", label: t.settings.nav.hook, title: t.settings.sections.hook, icon: Terminal },
    { id: "dnd", label: t.settings.nav.dnd, title: t.settings.sections.dnd, icon: Moon },
    { id: "pomodoro", label: t.settings.nav.pomodoro, title: t.settings.sections.pomodoro, icon: Clock },
    { id: "help", label: t.settings.nav.help, title: t.settings.sections.help, icon: CircleHelp },
  ];
  const sections = isMobile
    ? MOBILE_SECTIONS.map((id) => allSections.find((section) => section.id === id)!)
    : allSections;

  const renderSection = () => {
    switch (activeSection) {
      case "general":
        return (
          <GeneralSettings
            config={config.general}
            notificationConfig={config.notification}
            onChange={(v) => update("general", v)}
            onNotificationChange={(v) => update("notification", v)}
          />
        );
      case "poll":
        return (
          <PollSettings
            config={config.poll}
            onChange={(v) => update("poll", v)}
          />
        );
      case "subscription":
        return (
          <SubscriptionSettings
            webhookConfig={config.webhook}
            serverConfig={config.server}
            onWebhookChange={(v) => update("webhook", v)}
            onServerChange={(v) => update("server", v)}
          />
        );
      case "notification":
        return isMobile ? (
          <MobileAlertSettings
            notificationConfig={config.notification}
            todoConfig={config.todo}
            onNotificationChange={(v) => update("notification", v)}
            onTodoChange={(v) => update("todo", v)}
          />
        ) : (
          <AlertSettings
            config={config.notification}
            marqueeConfig={config.marquee}
            onChange={(v) => update("notification", v)}
            onMarqueeChange={(v) => update("marquee", v)}
          />
        );
      case "dnd":
        return (
          <DndSettings
            config={config.dnd}
            onChange={(v) => update("dnd", v)}
          />
        );
      case "handling":
        return (
          <NotificationHandlingSettings
            config={config.notification_handling}
            onChange={(v) => update("notification_handling", v)}
          />
        );
      case "pomodoro":
        return (
          <PomodoroSettings
            config={config.timer}
            todoConfig={config.todo}
            onChange={(v) => update("timer", v)}
            onTodoChange={(v) => update("todo", v)}
          />
        );
      case "hook":
        return (
          <HookSettings
            config={config.hook}
            notification={config.notification}
            highlightCliIds={searchParams.get("cli") ?? ""}
            onChange={(v) => update("hook", v)}
            onOpenNotificationAlerts={() => setActiveSection("notification")}
          />
        );
      case "help":
        return <HelpAbout />;
    }
  };

  const resetControl = isMobile ? (
    confirmReset ? (
      <div className="space-y-3 rounded-md border border-red/15 bg-red-dim p-3">
        <p className="text-xs leading-5 text-text-secondary">{t.mobile.resetConfirm}</p>
        <div className="flex gap-2">
          <Button
            size="sm"
            variant="danger"
            onClick={async () => {
              await reset();
              setConfirmReset(false);
            }}
          >
            <AlertTriangle size={12} /> {t.mobile.confirm}
          </Button>
          <Button size="sm" variant="ghost" onClick={() => setConfirmReset(false)}>
            {t.settings.poll.cancel}
          </Button>
        </div>
      </div>
    ) : (
      <Button size="sm" variant="ghost" onClick={() => setConfirmReset(true)}>
        <RotateCcw size={12} /> {t.mobile.resetSettings}
      </Button>
    )
  ) : confirmReset ? (
    <>
      <span className="text-xs text-text-muted font-medium">确认恢复默认设置？</span>
      <Button
        size="sm"
        variant="ghost"
        onClick={async () => {
          await reset();
          setConfirmReset(false);
        }}
      >
        <AlertTriangle size={12} /> 确认
      </Button>
      <Button
        size="sm"
        variant="ghost"
        onClick={() => setConfirmReset(false)}
        className="text-text-muted hover:text-text"
      >
        取消
      </Button>
    </>
  ) : (
    <Button size="sm" variant="ghost" onClick={() => setConfirmReset(true)}>
      <RotateCcw size={12} /> {t.settings.reset}
    </Button>
  );

  if (isMobile) {
    if (!mobileDetailOpen) {
      return (
        <div className="h-full overflow-auto p-3">
          <header className="mb-4 px-1">
            <h1 className="text-lg font-semibold tracking-tight text-text">
              {t.settings.title}
            </h1>
            <p className="mt-0.5 text-xs text-text-muted">{t.settings.subtitle}</p>
          </header>
          <div className="divide-y divide-border-subtle rounded-md border border-border-subtle bg-white">
            {sections.map(({ id, label, icon: Icon }) => (
              <button
                key={id}
                type="button"
                onClick={() => {
                  setActiveSection(id);
                  setMobileDetailOpen(true);
                  setConfirmReset(false);
                }}
                className="flex min-h-14 w-full items-center gap-3 px-4 text-left active:bg-bg-layer"
              >
                <Icon size={19} className="shrink-0 text-accent" />
                <span className="flex-1 text-sm font-medium">{label}</span>
                <ChevronRight size={16} className="text-text-muted" />
              </button>
            ))}
          </div>
        </div>
      );
    }

    return (
      <div className="h-full overflow-auto p-3">
        <button
          type="button"
          onClick={() => {
            setMobileDetailOpen(false);
            setConfirmReset(false);
          }}
          className="mb-3 flex min-h-10 items-center gap-1.5 text-sm font-medium text-accent"
        >
          <ArrowLeft size={17} /> {t.mobile.back}
        </button>
        <h2 className="mb-4 px-1 text-lg font-semibold text-text">
          {sections.find((section) => section.id === activeSection)?.title}
        </h2>
        <div className="rounded-md border border-border-subtle bg-white p-4 shadow-sm">
          {renderSection()}
        </div>
        {activeSection === "general" && <div className="mt-4">{resetControl}</div>}
      </div>
    );
  }

  return (
    <div className="p-2.5 h-full flex flex-col">
      <header className="flex items-center justify-between mb-4 max-sm:flex-wrap max-sm:gap-2">
        <div>
          <h1 className="text-lg font-semibold tracking-tight text-text">
            {t.settings.title}
          </h1>
          <p className="text-xs text-text-muted mt-0.5 font-mono">
            {t.settings.subtitle}
          </p>
        </div>
        <div className="flex items-center gap-2">{resetControl}</div>
      </header>

      <div className="flex gap-2 flex-1 overflow-hidden max-sm:flex-col">
        <div className="w-40 shrink-0 space-y-0.5 max-sm:w-full max-sm:flex max-sm:space-y-0 max-sm:gap-1 max-sm:overflow-x-auto">
          {sections.map(({ id, label, title, icon: Icon }) => (
            <button
              key={id}
              title={title}
              onClick={() => setActiveSection(id)}
              className={cn(
                "w-full flex items-center gap-2.5 px-3 py-2 rounded-sm text-sm transition-all duration-150",
                "max-sm:w-auto max-sm:shrink-0 max-sm:text-xs max-sm:px-2.5",
                activeSection === id
                  ? "bg-white text-text border border-border-subtle shadow-sm"
                  : "text-text-secondary hover:text-text hover:bg-white/60 border border-transparent",
              )}
            >
              <Icon
                size={14}
                className={cn("shrink-0", activeSection === id ? "text-accent" : "text-text-muted")}
              />
              <span className="min-w-0 flex-1 truncate whitespace-nowrap text-left">{label}</span>
            </button>
          ))}
        </div>

        <div className="flex-1 overflow-auto pr-1 max-sm:min-h-0">
          <div className="bg-white border border-border-subtle rounded-md p-5 shadow-sm">
            <h2 className="text-sm font-semibold mb-4 text-text">
              {sections.find((s) => s.id === activeSection)?.title}
            </h2>
            {renderSection()}
          </div>
        </div>
      </div>
    </div>
  );
}
