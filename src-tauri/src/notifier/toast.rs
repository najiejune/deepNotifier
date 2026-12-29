use crate::notifier::dispatcher::{NotificationEvent, Severity};
use serde::Serialize;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager};

/// What the toast webview renders: the currently visible notification cards
/// plus the card background opacity (shared with the marquee's setting).
/// Emitted as `toast-state` on every change and pulled via `get_toast_state`
/// on page (re)load + once per second — same dual-channel rationale as the
/// marquee (hybrid-GPU webviews can silently stop receiving Tauri events).
#[derive(Debug, Clone, Serialize)]
pub struct ToastSnapshot {
    pub toasts: Vec<ToastItemView>,
    pub opacity: f32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToastAction {
    CliHook {
        cli_ids: Vec<String>,
        install_label: String,
        later_label: String,
        never_label: String,
    },
}

#[derive(Debug, Clone, Serialize)]
pub struct ToastItemView {
    pub id: u64,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub notification_type: Option<String>,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub body: String,
    pub severity: Severity,
    pub action: Option<ToastAction>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub styles: Option<dn_core::NotificationDisplayStyles>,
}

#[derive(Debug, Clone)]
struct ToastItem {
    id: u64,
    title: String,
    body: String,
    severity: Severity,
    /// Source terminal PID retained while click-to-focus is disabled.
    #[allow(dead_code)]
    pid: Option<u32>,
    event: Option<NotificationEvent>,
    action: Option<ToastAction>,
    /// Auto-dismiss after this long; None = sticky (manual close only).
    dwell: Option<Duration>,
    entered_at: Instant,
}

impl ToastItem {
    fn view(&self) -> ToastItemView {
        ToastItemView {
            id: self.id,
            notification_type: self
                .event
                .as_ref()
                .and_then(|event| event.notification_type.clone()),
            title: self.title.clone(),
            tag: self.event.as_ref().and_then(|event| event.tag.clone()),
            tags: self.event.as_ref().and_then(|event| event.tags.clone()),
            description: self
                .event
                .as_ref()
                .and_then(|event| event.description.clone()),
            body: self.body.clone(),
            severity: self.severity.clone(),
            action: self.action.clone(),
            styles: self.event.as_ref().and_then(|event| event.styles.clone()),
        }
    }
}

static LAST_STATE: OnceLock<RwLock<Option<ToastSnapshot>>> = OnceLock::new();
static DETAIL_EVENT: OnceLock<RwLock<Option<NotificationEvent>>> = OnceLock::new();
const DETAIL_WINDOW_LABEL: &str = "notification-detail";
const DETAIL_WIDTH_LOGICAL: f64 = 720.0;
const DETAIL_MIN_HEIGHT_LOGICAL: f64 = 180.0;
const DETAIL_MAX_HEIGHT_LOGICAL: f64 = 520.0;

/// Max cards on screen at once; extras wait in the pending queue.
const MAX_VISIBLE: usize = 4;
/// Max queued (not yet displayed) toasts; oldest are dropped beyond this so a
/// notification storm cannot pin cards on screen forever.
const MAX_PENDING: usize = 20;
/// Scheduler tick interval. Dwell times are ≥1s, so 500ms is plenty of
/// resolution and keeps lock hold times negligible.
const TICK_MS: u64 = 500;

/// Per-severity auto-dismiss durations. None = sticky (manual close only),
/// configured in seconds with 0 mapping to None.
#[derive(Debug, Clone, Copy)]
pub struct ToastDurations {
    pub info: Option<Duration>,
    pub warning: Option<Duration>,
    pub critical: Option<Duration>,
}

impl ToastDurations {
    pub fn from_secs(info: u32, warning: u32, critical: u32) -> Self {
        fn secs(s: u32) -> Option<Duration> {
            if s == 0 {
                None
            } else {
                Some(Duration::from_secs(s as u64))
            }
        }
        Self {
            info: secs(info),
            warning: secs(warning),
            critical: secs(critical),
        }
    }

    fn for_severity(&self, severity: &Severity) -> Option<Duration> {
        match severity {
            Severity::Info => self.info,
            Severity::Warning => self.warning,
            Severity::Critical => self.critical,
        }
    }
}
/// Card geometry in logical pixels — must match toast-main.tsx exactly, the
/// backend sizes the window from these numbers.
pub const WIDTH_LOGICAL: f64 = 380.0;
pub const CARD_H_LOGICAL: f64 = 92.0;
pub const ACTION_CARD_H_LOGICAL: f64 = 132.0;
pub const GAP_LOGICAL: f64 = 8.0;
/// Transparent padding inside the window on every side. Only needs to keep
/// the card's rounded corners clear of the window edge (Windows rounds
/// transparent window corners). No box-shadow is used on the cards: a shadow
/// reaching the window edge is clipped flat and shows as a faint second
/// rectangle around the card — and a large padded window would swallow
/// clicks meant for the windows beneath it.
pub const PAD_LOGICAL: f64 = 8.0;
const MARGIN_LOGICAL: f64 = 12.0;

/// Strip residual frame styles from undecorated windows. The main window
/// uses its WebView resize handles after WS_THICKFRAME is removed.
#[cfg(target_os = "windows")]
fn strip_window_frame_impl(window: &tauri::WebviewWindow) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::*;
    let Ok(hwnd) = window.hwnd() else {
        return;
    };
    let hwnd = HWND(hwnd.0 as *mut core::ffi::c_void);
    unsafe {
        let style = GetWindowLongW(hwnd, GWL_STYLE);
        let remove = WS_BORDER.0 | WS_DLGFRAME.0 | WS_THICKFRAME.0;
        SetWindowLongW(hwnd, GWL_STYLE, style & !(remove as i32));
        let exstyle = GetWindowLongW(hwnd, GWL_EXSTYLE);
        let new_exstyle = exstyle
            & !((WS_EX_WINDOWEDGE.0
                | WS_EX_DLGMODALFRAME.0
                | WS_EX_STATICEDGE.0
                | WS_EX_CLIENTEDGE.0) as i32);
        SetWindowLongW(hwnd, GWL_EXSTYLE, new_exstyle);
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}

#[cfg(not(target_os = "windows"))]
pub fn strip_window_frame(_window: &tauri::WebviewWindow) {}

/// Windows-only: remove the WS_BORDER/WS_DLGFRAME window styles that DWM draws
/// as a frame around undecorated windows. Other platforms draw nothing to strip.
#[cfg(target_os = "windows")]
pub fn strip_window_frame(window: &tauri::WebviewWindow) {
    strip_window_frame_impl(window);
}

struct Queue {
    visible: VecDeque<ToastItem>,
    pending: VecDeque<ToastItem>,
    next_id: u64,
    /// Card background opacity, mirroring the marquee config.
    opacity: f32,
}

impl Default for Queue {
    fn default() -> Self {
        Self {
            visible: VecDeque::new(),
            pending: VecDeque::new(),
            next_id: 0,
            opacity: 0.9,
        }
    }
}

impl Queue {
    fn snapshot(&self) -> ToastSnapshot {
        ToastSnapshot {
            toasts: self.visible.iter().map(|t| t.view()).collect(),
            opacity: self.opacity,
        }
    }

    /// Move pending items into freed visible slots. Returns true if changed.
    fn fill_visible(&mut self) -> bool {
        let mut changed = false;
        while self.visible.len() < MAX_VISIBLE {
            match self.pending.pop_front() {
                Some(item) => {
                    self.visible.push_back(item);
                    changed = true;
                }
                None => break,
            }
        }
        changed
    }

    /// Core queue mutation, kept app-handle-free so it is unit-testable.
    #[cfg(test)]
    fn enqueue_item(
        &mut self,
        title: String,
        body: String,
        severity: Severity,
        pid: Option<u32>,
        dwell: Option<Duration>,
    ) {
        self.enqueue_item_with_action(title, body, severity, pid, dwell, None, None);
    }

    fn enqueue_item_with_action(
        &mut self,
        title: String,
        body: String,
        severity: Severity,
        pid: Option<u32>,
        dwell: Option<Duration>,
        event: Option<NotificationEvent>,
        action: Option<ToastAction>,
    ) {
        self.next_id += 1;
        let item = ToastItem {
            id: self.next_id,
            title,
            body,
            severity,
            pid,
            event,
            action,
            dwell,
            entered_at: Instant::now(),
        };
        if self.visible.len() < MAX_VISIBLE {
            self.visible.push_back(item);
        } else {
            self.pending.push_back(item);
            while self.pending.len() > MAX_PENDING {
                if let Some(dropped) = self.pending.pop_front() {
                    tracing::warn!(
                        "Toast queue full ({}), dropped oldest: {}",
                        MAX_PENDING,
                        dropped.title
                    );
                }
            }
        }
    }

    /// Remove a toast by id (visible or pending), refilling visible slots.
    fn dismiss_item(&mut self, id: u64) -> Option<ToastItem> {
        if let Some(pos) = self.visible.iter().position(|t| t.id == id) {
            let item = self.visible.remove(pos).expect("position checked");
            self.fill_visible();
            Some(item)
        } else if let Some(pos) = self.pending.iter().position(|t| t.id == id) {
            self.pending.remove(pos)
        } else {
            None
        }
    }

    /// Restart the auto-dismiss timer for a visible toast (hover pause).
    fn touch_item(&mut self, id: u64) {
        if let Some(item) = self.visible.iter_mut().find(|t| t.id == id) {
            item.entered_at = Instant::now();
        }
    }

    /// Drop expired toasts and refill from pending. Sticky items (dwell None)
    /// never expire. Returns true if the visible set changed.
    fn expire(&mut self, now: Instant) -> bool {
        let before: Vec<u64> = self.visible.iter().map(|t| t.id).collect();
        self.visible.retain(|t| match t.dwell {
            None => true,
            Some(d) => now.duration_since(t.entered_at) < d,
        });
        let mut changed = before.len() != self.visible.len()
            || before
                .iter()
                .zip(self.visible.iter())
                .any(|(a, b)| *a != b.id);
        changed |= self.fill_visible();
        changed
    }

    fn is_idle(&self) -> bool {
        self.visible.is_empty() && self.pending.is_empty()
    }
}

static QUEUE: OnceLock<Mutex<Queue>> = OnceLock::new();
static SCHEDULER_RUNNING: AtomicBool = AtomicBool::new(false);

fn queue_lock() -> &'static Mutex<Queue> {
    QUEUE.get_or_init(|| Mutex::new(Queue::default()))
}

fn store_snapshot(snapshot: &ToastSnapshot) {
    let lock = LAST_STATE.get_or_init(|| RwLock::new(None));
    if let Ok(mut guard) = lock.write() {
        *guard = Some(snapshot.clone());
    }
}

fn clear_snapshot() {
    if let Some(lock) = LAST_STATE.get() {
        if let Ok(mut guard) = lock.write() {
            *guard = None;
        }
    }
}

/// Push the snapshot to the toast window, placing it at the primary monitor's
/// bottom-right corner when there are cards. Empty cards stay parked while a
/// detail is open so activation does not move a window before the detail shows.
fn broadcast(app_handle: &tauri::AppHandle, snapshot: &ToastSnapshot) {
    store_snapshot(snapshot);
    let Some(window) = app_handle.get_webview_window("toast") else {
        tracing::warn!("Toast window not found, dropping broadcast");
        return;
    };
    let count = snapshot.toasts.len();
    if count > 0 {
        place_bottom_right(&window, &snapshot.toasts);
        if let Err(error) = window.show() {
            tracing::error!(%error, "Failed to show toast window");
        }
    }
    if let Err(error) = window.emit("toast-state", snapshot) {
        tracing::warn!(%error, count, "Failed to emit toast state");
    }
    if should_park_empty_toast(count, detail_is_open()) {
        crate::notifier::marquee::park_marquee_window(&window);
    }
}

pub fn restore(app_handle: &tauri::AppHandle) {
    let snapshot = LAST_STATE
        .get()
        .and_then(|lock| lock.read().ok())
        .and_then(|state| state.clone());
    if let Some(snapshot) = snapshot {
        broadcast(app_handle, &snapshot);
    }
}

/// Enqueue a notification for display as a toast card.
pub fn enqueue(
    app_handle: &tauri::AppHandle,
    title: &str,
    body: &str,
    severity: Severity,
    pid: Option<u32>,
    opacity: f32,
    durations: ToastDurations,
) {
    enqueue_with_event(
        app_handle, title, body, severity, pid, opacity, durations, None,
    );
}

pub fn enqueue_event(
    app_handle: &tauri::AppHandle,
    event: &NotificationEvent,
    pid: Option<u32>,
    opacity: f32,
    durations: ToastDurations,
) {
    enqueue_with_event(
        app_handle,
        &event.title,
        &event.body,
        event.severity.clone(),
        pid,
        opacity,
        durations,
        Some(event.clone()),
    );
}

fn enqueue_with_event(
    app_handle: &tauri::AppHandle,
    title: &str,
    body: &str,
    severity: Severity,
    pid: Option<u32>,
    opacity: f32,
    durations: ToastDurations,
    event: Option<NotificationEvent>,
) {
    let event_id = event.as_ref().map(|event| event.id.clone());
    let snapshot = {
        let mut q = queue_lock().lock().unwrap();
        q.opacity = opacity;
        let dwell = durations.for_severity(&severity);
        q.enqueue_item_with_action(
            title.to_string(),
            body.to_string(),
            severity.clone(),
            pid,
            dwell,
            event,
            None,
        );
        tracing::info!(
            toast_id = q.next_id,
            ?event_id,
            ?severity,
            title,
            ?dwell,
            visible = q.visible.len(),
            pending = q.pending.len(),
            "Toast enqueue"
        );
        q.snapshot()
    };
    broadcast(app_handle, &snapshot);
    ensure_scheduler(app_handle);
}

pub fn enqueue_cli_hook(
    app_handle: &tauri::AppHandle,
    title: &str,
    body: &str,
    cli_ids: Vec<String>,
    opacity: f32,
    language: &str,
) {
    let (install_label, later_label, never_label) = if language == "zh" {
        ("安装 Hook", "稍后", "不再提醒")
    } else {
        ("Install Hook", "Later", "Don't remind")
    };
    let snapshot = {
        let mut q = queue_lock().lock().unwrap();
        q.opacity = opacity;
        q.enqueue_item_with_action(
            title.to_string(),
            body.to_string(),
            Severity::Info,
            None,
            None,
            None,
            Some(ToastAction::CliHook {
                cli_ids,
                install_label: install_label.into(),
                later_label: later_label.into(),
                never_label: never_label.into(),
            }),
        );
        q.snapshot()
    };
    broadcast(app_handle, &snapshot);
    ensure_scheduler(app_handle);
}

fn dismiss(id: u64) -> (Option<ToastItem>, ToastSnapshot) {
    let (removed, snapshot) = {
        let mut q = queue_lock().lock().unwrap();
        let removed = q.dismiss_item(id);
        (removed, q.snapshot())
    };
    tracing::info!(
        toast_id = id,
        removed = removed.is_some(),
        event_id = ?removed.as_ref().and_then(|item| item.event.as_ref().map(|event| event.id.as_str())),
        remaining = snapshot.toasts.len(),
        detail_open = detail_is_open(),
        "Toast dismissed"
    );
    (removed, snapshot)
}

fn dismiss_and_broadcast(app_handle: &tauri::AppHandle, id: u64) -> Option<ToastItem> {
    let (removed, snapshot) = dismiss(id);
    if removed.is_some() {
        broadcast(app_handle, &snapshot);
    }
    removed
}

#[tauri::command]
pub fn toast_dismiss(app_handle: tauri::AppHandle, id: u64) {
    tracing::info!(toast_id = id, "Toast close button clicked");
    if let Some(item) = dismiss_and_broadcast(&app_handle, id) {
        if let Some(event) = item.event {
            crate::mobile::submit_notification_feedback(
                &app_handle,
                event.id,
                dn_core::NotificationFeedbackAction::Closed,
            );
        }
    }
}

fn detail_is_open() -> bool {
    DETAIL_EVENT
        .get()
        .and_then(|lock| lock.read().ok())
        .is_some_and(|event| event.is_some())
}

#[tauri::command]
pub fn get_notification_detail() -> Option<NotificationEvent> {
    DETAIL_EVENT
        .get()
        .and_then(|lock| lock.read().ok().and_then(|event| event.clone()))
}

fn place_notification_detail_with_height(window: &tauri::WebviewWindow, height: f64) {
    let Some(monitor) = window
        .primary_monitor()
        .ok()
        .flatten()
        .or_else(|| window.current_monitor().ok().flatten())
    else {
        tracing::warn!("No monitor geometry for notification detail placement");
        return;
    };
    let scale = monitor.scale_factor();
    let width = (DETAIL_WIDTH_LOGICAL * scale).round() as u32;
    let height = (height * scale).round() as u32;
    let x = monitor.position().x + (monitor.size().width as i32 - width as i32) / 2;
    let y = monitor.position().y + (monitor.size().height as i32 - height as i32) / 2;
    crate::notifier::marquee::force_geometry(window, x, y, width, height);
}

#[tauri::command]
pub fn notification_detail_resize(window: tauri::WebviewWindow, height: f64) {
    if window.label() != DETAIL_WINDOW_LABEL || !height.is_finite() {
        tracing::warn!(
            window = window.label(),
            height,
            "Rejected notification detail resize"
        );
        return;
    }
    let clamped = height.clamp(DETAIL_MIN_HEIGHT_LOGICAL, DETAIL_MAX_HEIGHT_LOGICAL);
    place_notification_detail_with_height(&window, clamped);
    if let Err(error) = window.show() {
        tracing::error!(%error, "Failed to show notification detail window");
    }
    if let Err(error) = window.set_focus() {
        tracing::warn!(%error, "Failed to focus notification detail window");
    }
    if let Err(error) = window.emit("notification-detail-ready", ()) {
        tracing::warn!(%error, "Failed to emit notification detail ready");
    }
}

fn resume_toast_after_detail(app_handle: &tauri::AppHandle) {
    let (snapshot, has_work) = {
        let queue = queue_lock().lock().unwrap();
        (queue.snapshot(), !queue.is_idle())
    };
    broadcast(app_handle, &snapshot);
    if has_work {
        ensure_scheduler(app_handle);
    }
}

#[tauri::command]
pub fn notification_detail_close(app_handle: tauri::AppHandle) {
    let previous_event_id = DETAIL_EVENT.get().and_then(|lock| {
        lock.read()
            .ok()
            .and_then(|event| event.as_ref().map(|event| event.id.clone()))
    });
    if let Some(lock) = DETAIL_EVENT.get() {
        if let Ok(mut current) = lock.write() {
            *current = None;
        }
    }
    tracing::info!(?previous_event_id, "Notification detail close requested");
    if let Some(window) = app_handle.get_webview_window(DETAIL_WINDOW_LABEL) {
        if let Err(error) = window.emit("notification-detail-closed", ()) {
            tracing::warn!(%error, "Failed to emit notification detail closed");
        }
        if let Err(error) = window.hide() {
            tracing::warn!(%error, "Failed to hide notification detail window");
        }
    }
    resume_toast_after_detail(&app_handle);
}

pub fn prepare_notification_detail_window(app_handle: &tauri::AppHandle) {
    if let Err(error) = notification_detail_window(app_handle) {
        tracing::error!(%error, "Failed to prepare notification detail window");
    }
}

fn notification_detail_window(
    app_handle: &tauri::AppHandle,
) -> Result<tauri::WebviewWindow, tauri::Error> {
    if let Some(window) = app_handle.get_webview_window(DETAIL_WINDOW_LABEL) {
        return Ok(window);
    }
    let window = tauri::WebviewWindowBuilder::new(
        app_handle,
        DETAIL_WINDOW_LABEL,
        tauri::WebviewUrl::App("src/toast/toast.html".into()),
    )
    .title("")
    .inner_size(DETAIL_WIDTH_LOGICAL, DETAIL_MIN_HEIGHT_LOGICAL)
    .center()
    .decorations(false)
    .transparent(true)
    .shadow(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .visible(false)
    .focusable(true)
    .resizable(false)
    .build()?;
    strip_window_frame(&window);

    let handle = app_handle.clone();
    window.on_window_event(move |event| {
        if matches!(event, tauri::WindowEvent::Destroyed) {
            if let Some(lock) = DETAIL_EVENT.get() {
                if let Ok(mut current) = lock.write() {
                    *current = None;
                }
            }
            resume_toast_after_detail(&handle);
        }
    });
    Ok(window)
}

fn open_notification_detail(app_handle: &tauri::AppHandle, event: &NotificationEvent) {
    let window = match notification_detail_window(app_handle) {
        Ok(window) => window,
        Err(error) => {
            tracing::warn!(event_id = %event.id, %error, "Failed to create notification detail window");
            return;
        }
    };
    let lock = DETAIL_EVENT.get_or_init(|| RwLock::new(None));
    if let Ok(mut current) = lock.write() {
        *current = Some(event.clone());
    }
    tracing::info!(event_id = %event.id, "Notification detail state opened");

    if let Err(error) = window.set_focusable(true) {
        tracing::warn!(%error, "Failed to make notification detail focusable");
    }
    if let Err(error) = window.emit("notification-detail", event) {
        tracing::warn!(event_id = %event.id, %error, "Failed to show notification detail");
    }
}

/// Card body clicked: dismiss it and open an independent notification detail window.
/// CLI installation reminders open their requested settings page instead.
#[tauri::command]
pub fn toast_activate(app_handle: tauri::AppHandle, id: u64) {
    tracing::info!(toast_id = id, "Toast body clicked");
    let (removed, snapshot) = dismiss(id);
    if let Some(item) = removed {
        if let Some(event) = item.event {
            open_notification_detail(&app_handle, &event);
            crate::mobile::submit_notification_feedback(
                &app_handle,
                event.id,
                dn_core::NotificationFeedbackAction::Opened,
            );
        }
        if let Some(ToastAction::CliHook { cli_ids, .. }) = item.action {
            crate::hook::discovery::open_settings(&app_handle, cli_ids);
        }
        broadcast(&app_handle, &snapshot);
    }
}

/// Hover pause: restart the auto-dismiss timer for a visible card.
#[tauri::command]
pub fn toast_keepalive(id: u64) {
    queue_lock().lock().unwrap().touch_item(id);
}

#[tauri::command]
pub fn get_toast_state(_window: tauri::WebviewWindow) -> Option<ToastSnapshot> {
    let state = LAST_STATE
        .get()
        .and_then(|l| l.read().ok())
        .and_then(|g| g.clone());
    state
}

/// Preview entry point for the settings page: enqueues a sample Info card.
#[tauri::command]
pub async fn toast_preview(
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, crate::state::AppState>,
) -> Result<(), String> {
    let (opacity, durations) = {
        let cfg = state.config.read().await;
        (
            cfg.marquee.opacity,
            ToastDurations::from_secs(
                cfg.notification.toast_info_secs,
                cfg.notification.toast_warning_secs,
                cfg.notification.toast_critical_secs,
            ),
        )
    };
    enqueue(
        &app_handle,
        "deepNotifier",
        "通知弹窗预览 — This is a notification preview.",
        Severity::Info,
        None,
        opacity,
        durations,
    );
    Ok(())
}

fn should_park_empty_toast(count: usize, detail_open: bool) -> bool {
    count == 0 && !detail_open
}

fn should_park_idle(detail_open: bool, has_work: bool) -> bool {
    !detail_open && !has_work
}

/// Start the expiry scheduler if it is not running. The task drops expired
/// non-critical toasts, refills visible slots from the pending queue, and
/// parks the window (then exits) once everything has drained and no detail is open.
fn ensure_scheduler(app_handle: &tauri::AppHandle) {
    if SCHEDULER_RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    let handle = app_handle.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(TICK_MS)).await;
            let idle = {
                let mut q = queue_lock().lock().unwrap();
                if detail_is_open() {
                    q.is_idle()
                } else {
                    let changed = q.expire(Instant::now());
                    let idle = q.is_idle();
                    if changed {
                        let snapshot = q.snapshot();
                        // Drop the lock before touching windows/events.
                        drop(q);
                        broadcast(&handle, &snapshot);
                    }
                    idle
                }
            };
            if idle {
                // Reset the flag first, then re-check: an enqueue that slipped
                // in between the idle check and the flag reset must not be
                // stranded with no running scheduler.
                SCHEDULER_RUNNING.store(false, Ordering::SeqCst);
                let has_work = !queue_lock().lock().unwrap().is_idle();
                if has_work {
                    if !SCHEDULER_RUNNING.swap(true, Ordering::SeqCst) {
                        continue;
                    }
                    return; // a freshly spawned task took over
                }
                if should_park_idle(detail_is_open(), has_work) {
                    if let Some(window) = handle.get_webview_window("toast") {
                        crate::notifier::marquee::park_marquee_window(&window);
                    } else {
                        tracing::warn!("Toast window not found during idle parking");
                    }
                    clear_snapshot();
                }
                return;
            }
        }
    });
}

/// Primary monitor work area (screen minus taskbar) in physical pixels, as
/// (left, top, right, bottom). Using the work area keeps the toast clear of
/// the taskbar no matter which screen edge it sits on.
#[cfg(target_os = "windows")]
fn primary_work_area() -> Option<(i32, i32, i32, i32)> {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    };
    let mut rect = RECT::default();
    unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut rect as *mut RECT as *mut core::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .ok()?;
    }
    Some((rect.left, rect.top, rect.right, rect.bottom))
}

/// Resize and move the toast window so its client area sits at the primary
/// monitor's bottom-right corner (above the taskbar), sized to exactly fit
/// `count` cards. Physical pixels, DPI aware — reuses the marquee's
/// force_geometry, which already compensates mixed-DPI scale mismatches and
/// the invisible resize borders of undecorated windows.
fn place_bottom_right(window: &tauri::WebviewWindow, toasts: &[ToastItemView]) {
    let mon = window
        .primary_monitor()
        .ok()
        .flatten()
        .or_else(|| window.current_monitor().ok().flatten());
    let Some(mon) = mon else {
        tracing::warn!(
            count = toasts.len(),
            "No monitor geometry for toast placement"
        );
        return;
    };
    let scale = mon.scale_factor();
    let w = ((WIDTH_LOGICAL + 2.0 * PAD_LOGICAL) * scale).round() as i32;
    let cards_height = toasts
        .iter()
        .map(|toast| {
            if toast.action.is_some() {
                ACTION_CARD_H_LOGICAL
            } else {
                CARD_H_LOGICAL
            }
        })
        .sum::<f64>();
    let h = (cards_height + GAP_LOGICAL * (toasts.len() - 1) as f64 + 2.0 * PAD_LOGICAL) * scale;
    let h = h.round() as i32;
    let margin = (MARGIN_LOGICAL * scale).round() as i32;
    let pad = (PAD_LOGICAL * scale).round() as i32;
    // Bottom-right of the work area (taskbar excluded) when available,
    // falling back to raw monitor bounds on other platforms.
    #[cfg(target_os = "windows")]
    let area = primary_work_area();
    #[cfg(not(target_os = "windows"))]
    let area: Option<(i32, i32, i32, i32)> = None;
    let (right, bottom) = match area {
        Some((_, _, r, b)) => (r, b),
        None => (
            mon.position().x + mon.size().width as i32,
            mon.position().y + mon.size().height as i32,
        ),
    };
    // The window is larger than the cards by PAD on every side; shift the
    // origin up-left so the cards (not the window) keep the visual margin
    // from the work-area corner.
    let x = right - w - margin + pad;
    let y = bottom - h - margin + pad;
    crate::notifier::marquee::force_geometry(window, x, y, w as u32, h as u32);
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEN_S: Option<Duration> = Some(Duration::from_secs(10));

    fn enqueue_n(q: &mut Queue, n: usize) {
        for i in 0..n {
            q.enqueue_item(format!("t{i}"), String::new(), Severity::Info, None, None);
        }
    }

    fn visible_titles(q: &Queue) -> Vec<&str> {
        q.visible.iter().map(|t| t.title.as_str()).collect()
    }

    #[test]
    fn fills_visible_then_queues() {
        let mut q = Queue::default();
        enqueue_n(&mut q, MAX_VISIBLE + 2);
        assert_eq!(q.visible.len(), MAX_VISIBLE);
        assert_eq!(q.pending.len(), 2);
        assert_eq!(visible_titles(&q), vec!["t0", "t1", "t2", "t3"]);
    }

    #[test]
    fn pending_cap_drops_oldest() {
        let mut q = Queue::default();
        enqueue_n(&mut q, MAX_VISIBLE + MAX_PENDING + 3);
        assert_eq!(q.pending.len(), MAX_PENDING);
        assert_eq!(q.pending[0].title, format!("t{}", MAX_VISIBLE + 3));
    }

    #[test]
    fn dismiss_refills_from_pending() {
        let mut q = Queue::default();
        enqueue_n(&mut q, MAX_VISIBLE + 1);
        let id = q.visible[1].id;
        let removed = q.dismiss_item(id);
        assert_eq!(removed.map(|item| item.pid), Some(None)); // pid was None
        assert_eq!(visible_titles(&q), vec!["t0", "t2", "t3", "t4"]);
        assert!(q.pending.is_empty());
    }

    #[test]
    fn dismiss_pending_works() {
        let mut q = Queue::default();
        enqueue_n(&mut q, MAX_VISIBLE + 2);
        let id = q.pending[0].id;
        assert!(q.dismiss_item(id).is_some());
        assert_eq!(q.pending.len(), 1);
    }

    #[test]
    fn dismiss_unknown_id_is_noop() {
        let mut q = Queue::default();
        enqueue_n(&mut q, 1);
        assert!(q.dismiss_item(9999).is_none());
        assert_eq!(q.visible.len(), 1);
    }

    #[test]
    fn dismissed_toast_retains_the_full_notification_event() {
        let event = NotificationEvent {
            id: "event-1".into(),
            source: crate::notifier::dispatcher::NotificationSource::Custom,
            event_type: "test".into(),
            notification_type: None,
            title: "Full title".into(),
            tag: None,
            tags: None,
            description: None,
            body: "First line\nSecond line".into(),
            severity: Severity::Info,
            timestamp: chrono::Local::now(),
            raw_payload: None,
            url: Some("https://example.com/detail".into()),
            pid: None,
            todo: None,
            expires_at: None,
            project: None,
            handling_prompt: None,
            handling_state: None,
            device_state: None,
            styles: None,
        };
        let mut q = Queue::default();
        q.enqueue_item_with_action(
            "Truncated".into(),
            "Truncated".into(),
            Severity::Info,
            None,
            None,
            Some(event),
            None,
        );

        let restored = q.dismiss_item(1).unwrap().event.unwrap();
        assert_eq!(restored.id, "event-1");
        assert_eq!(restored.title, "Full title");
        assert_eq!(restored.body, "First line\nSecond line");
        assert_eq!(restored.url.as_deref(), Some("https://example.com/detail"));
    }

    #[test]
    fn expire_drops_old_timed_keeps_sticky() {
        let mut q = Queue::default();
        q.enqueue_item("old".into(), String::new(), Severity::Info, None, TEN_S);
        q.enqueue_item(
            "sticky".into(),
            String::new(),
            Severity::Critical,
            None,
            None,
        );
        // Age the timed toast past its dwell time.
        q.visible[0].entered_at = Instant::now() - Duration::from_secs(11);
        let now = Instant::now();
        assert!(q.expire(now));
        assert_eq!(visible_titles(&q), vec!["sticky"]);
        // Sticky never expires.
        assert!(!q.expire(now + Duration::from_secs(3600)));
        assert_eq!(visible_titles(&q), vec!["sticky"]);
    }

    #[test]
    fn empty_toast_stays_in_place_while_detail_is_open() {
        assert!(should_park_empty_toast(0, false));
        assert!(!should_park_empty_toast(0, true));
        assert!(!should_park_empty_toast(1, false));
        assert!(!should_park_empty_toast(1, true));
    }

    #[test]
    fn idle_scheduler_never_parks_an_open_detail() {
        assert!(should_park_idle(false, false));
        assert!(!should_park_idle(true, false));
        assert!(!should_park_idle(false, true));
        assert!(!should_park_idle(true, true));
    }

    #[test]
    fn severity_durations_map_correctly() {
        let d = ToastDurations::from_secs(5, 15, 0);
        assert_eq!(
            d.for_severity(&Severity::Info),
            Some(Duration::from_secs(5))
        );
        assert_eq!(
            d.for_severity(&Severity::Warning),
            Some(Duration::from_secs(15))
        );
        assert_eq!(d.for_severity(&Severity::Critical), None);
    }

    #[test]
    fn expire_refills_visible() {
        let mut q = Queue::default();
        for i in 0..MAX_VISIBLE + 1 {
            q.enqueue_item(format!("t{i}"), String::new(), Severity::Info, None, TEN_S);
        }
        for t in q.visible.iter_mut() {
            t.entered_at = Instant::now() - Duration::from_secs(11);
        }
        assert!(q.expire(Instant::now()));
        assert_eq!(visible_titles(&q), vec!["t4"]);
        assert!(!q.is_idle());
    }

    #[test]
    fn touch_restarts_timer() {
        let mut q = Queue::default();
        q.enqueue_item("a".into(), String::new(), Severity::Info, None, TEN_S);
        q.visible[0].entered_at = Instant::now() - Duration::from_secs(10);
        q.touch_item(q.visible[0].id);
        assert!(!q.expire(Instant::now()));
        assert_eq!(q.visible.len(), 1);
    }
}
