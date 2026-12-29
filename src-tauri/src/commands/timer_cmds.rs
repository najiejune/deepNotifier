use crate::notifier::dispatcher::{NotificationEvent, NotificationSource, Severity};
use crate::state::AppState;
use crate::timer::engine::{remaining_seconds, PomodoroPhase, TimerMode, TimerState, TimerStatus};
use crate::timer::pomodoro::PomodoroMachine;
use std::sync::atomic::Ordering;
use tauri::{Emitter, State};

async fn cancel_existing_timer(state: &AppState) {
    if let Some(cancel) = state.timer_cancel.write().await.take() {
        let _ = cancel.send(());
    }
}

struct PhaseChange {
    title: String,
    body: String,
    is_completion: bool,
    work_finished: bool,
    task_id: Option<String>,
}

fn emit_state(app: &tauri::AppHandle, state: &TimerState) {
    let _ = app.emit("timer-state", state);
}

fn spawn_timer_tick(
    app_handle: tauri::AppHandle,
    state: AppState,
    generation: u64,
    mut cancel_rx: tokio::sync::oneshot::Receiver<()>,
    mut machine: Option<PomodoroMachine>,
    auto_start_break: bool,
    auto_start_work: bool,
) {
    tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(tokio::time::Duration::from_secs(1));
        interval.tick().await;

        loop {
            tokio::select! {
                _ = &mut cancel_rx => break,
                _ = interval.tick() => {}
            }

            let _operation = state.timer_operation.lock().await;
            if state.timer_generation.load(Ordering::SeqCst) != generation {
                break;
            }

            let mut ts = state.timer_state.write().await;
            if state.timer_generation.load(Ordering::SeqCst) != generation {
                break;
            }
            if ts.status != TimerStatus::Running {
                continue;
            }

            let now = chrono::Local::now();
            let Some(deadline) = ts.phase_ends_at else {
                continue;
            };
            let remaining = remaining_seconds(&deadline, &now);
            if remaining != ts.remaining_secs {
                ts.remaining_secs = remaining;
                let _ = app_handle.emit("timer-tick", remaining);
            }
            if deadline > now {
                continue;
            }

            let change = match ts.mode {
                TimerMode::Countdown => {
                    ts.status = TimerStatus::Completed;
                    ts.phase_ends_at = None;
                    ts.current_task_id = None;
                    PhaseChange {
                        title: "Timer Completed".into(),
                        body: "Time's up!".into(),
                        is_completion: true,
                        work_finished: false,
                        task_id: None,
                    }
                }
                TimerMode::Pomodoro => {
                    let Some(machine) = machine.as_mut() else {
                        ts.status = TimerStatus::Completed;
                        ts.phase_ends_at = None;
                        ts.current_task_id = None;
                        emit_state(&app_handle, &ts);
                        break;
                    };
                    let advance = machine.advance(auto_start_break, auto_start_work);
                    let task_id = if advance.work_finished {
                        ts.current_task_id.clone()
                    } else {
                        None
                    };
                    if let Some(phase) = advance.phase {
                        ts.pomodoro_phase = Some(phase.clone());
                        ts.pomodoro_round = advance.round;
                        ts.total_secs = advance.duration_secs;
                        ts.remaining_secs = advance.duration_secs;
                        ts.status = if advance.auto_start {
                            TimerStatus::Running
                        } else {
                            TimerStatus::Paused
                        };
                        ts.phase_ends_at = advance
                            .auto_start
                            .then(|| now + chrono::Duration::seconds(advance.duration_secs as i64));
                        let (title, body) = match phase {
                            PomodoroPhase::ShortBreak => (
                                "Work Session Done".to_string(),
                                format!("Take a {}-min short break.", machine.short_break_mins),
                            ),
                            PomodoroPhase::LongBreak => (
                                "Work Session Done".to_string(),
                                format!(
                                    "All {} rounds done. Take a {}-min long break.",
                                    machine.total_rounds, machine.long_break_mins
                                ),
                            ),
                            PomodoroPhase::Work => (
                                "Break Over".to_string(),
                                format!(
                                    "Back to work — round {}/{}.",
                                    machine.round, machine.total_rounds
                                ),
                            ),
                        };
                        PhaseChange {
                            title,
                            body,
                            is_completion: false,
                            work_finished: advance.work_finished,
                            task_id,
                        }
                    } else {
                        ts.status = TimerStatus::Completed;
                        ts.remaining_secs = 0;
                        ts.total_secs = 0;
                        ts.phase_ends_at = None;
                        ts.current_task_id = None;
                        PhaseChange {
                            title: "Pomodoro Completed".into(),
                            body: "All rounds finished. Well done!".into(),
                            is_completion: true,
                            work_finished: advance.work_finished,
                            task_id,
                        }
                    }
                }
            };
            emit_state(&app_handle, &ts);
            let mode = ts.mode.clone();
            drop(ts);

            if change.work_finished {
                if let Some(id) = &change.task_id {
                    let incremented = state.todo_store.write().await.increment_pomodoro(id);
                    if incremented {
                        let _ = app_handle.emit("todos-updated", ());
                    }
                }
                let _ = app_handle.emit("pomodoro-work-completed", &change.task_id);
            }

            let source = match mode {
                TimerMode::Pomodoro => NotificationSource::Pomodoro,
                TimerMode::Countdown => NotificationSource::Timer,
            };
            let event = NotificationEvent {
                id: uuid::Uuid::new_v4().to_string(),
                source,
                event_type: if change.is_completion {
                    "timer.completed".into()
                } else {
                    "timer.phase".into()
                },
                notification_type: None,
                title: change.title,
                tag: None,
                tags: None,
                description: None,
                body: change.body,
                severity: Severity::Warning,
                timestamp: chrono::Local::now(),
                raw_payload: None,
                url: None,
                pid: None,
                todo: None,
                expires_at: None,
                project: None,
                handling_prompt: None,
                handling_state: None,
                device_state: None,
                styles: None,
            };
            let _ = state.notification_tx.send(event).await;

            if change.is_completion {
                let _ = app_handle.emit("timer-completed", ());
                break;
            }
        }
    });
}

#[tauri::command]
pub async fn stop_timer(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<TimerState, String> {
    let _operation = state.timer_operation.lock().await;
    state.timer_generation.fetch_add(1, Ordering::SeqCst);
    cancel_existing_timer(state.inner()).await;
    let next = TimerState::default();
    *state.timer_state.write().await = next.clone();
    emit_state(&app, &next);
    Ok(next)
}

#[tauri::command]
pub async fn pause_timer(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<TimerState, String> {
    let _operation = state.timer_operation.lock().await;
    let now = chrono::Local::now();
    let mut ts = state.timer_state.write().await;
    if ts.status == TimerStatus::Running {
        if let Some(deadline) = ts.phase_ends_at {
            ts.remaining_secs = remaining_seconds(&deadline, &now);
        }
        ts.status = TimerStatus::Paused;
        ts.phase_ends_at = None;
    }
    let next = ts.clone();
    drop(ts);
    emit_state(&app, &next);
    Ok(next)
}

#[tauri::command]
pub async fn resume_timer(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<TimerState, String> {
    let _operation = state.timer_operation.lock().await;
    let mut ts = state.timer_state.write().await;
    if ts.status == TimerStatus::Paused && ts.remaining_secs > 0 {
        ts.status = TimerStatus::Running;
        ts.phase_ends_at =
            Some(chrono::Local::now() + chrono::Duration::seconds(ts.remaining_secs as i64));
    }
    let next = ts.clone();
    drop(ts);
    emit_state(&app, &next);
    Ok(next)
}

#[tauri::command]
pub async fn get_timer_state(state: State<'_, AppState>) -> Result<TimerState, String> {
    let ts = state.timer_state.read().await;
    Ok(ts.clone())
}

#[tauri::command]
pub async fn start_pomodoro(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    work_mins: Option<u32>,
    short_break_mins: Option<u32>,
    long_break_mins: Option<u32>,
    rounds: Option<u32>,
    todo_id: Option<String>,
) -> Result<TimerState, String> {
    let _operation = state.timer_operation.lock().await;
    let config = state.config.read().await;
    let work_mins = work_mins.unwrap_or(config.timer.pomodoro_work_mins);
    let short_break_mins = short_break_mins.unwrap_or(config.timer.pomodoro_short_break_mins);
    let long_break_mins = long_break_mins.unwrap_or(config.timer.pomodoro_long_break_mins);
    let rounds = rounds.unwrap_or(config.timer.pomodoro_rounds);
    let auto_start_break = config.timer.auto_start_break;
    let auto_start_work = config.timer.auto_start_work;
    drop(config);

    if work_mins == 0 || work_mins > 1440 || rounds == 0 || rounds > 99 {
        return Err("Work duration must be 1-1440 minutes and rounds must be 1-99".into());
    }
    if short_break_mins > 1440 || long_break_mins > 1440 {
        return Err("Break duration must be 0-1440 minutes".into());
    }
    if let Some(id) = &todo_id {
        let exists = state
            .todo_store
            .read()
            .await
            .list()
            .iter()
            .any(|todo| &todo.id == id);
        if !exists {
            return Err("The selected todo no longer exists".into());
        }
    }

    let generation = state.timer_generation.fetch_add(1, Ordering::SeqCst) + 1;
    cancel_existing_timer(state.inner()).await;

    let now = chrono::Local::now();
    let work_secs = work_mins as u64 * 60;
    let next = TimerState {
        mode: TimerMode::Pomodoro,
        status: TimerStatus::Running,
        remaining_secs: work_secs,
        total_secs: work_secs,
        pomodoro_round: 1,
        pomodoro_phase: Some(PomodoroPhase::Work),
        started_at: Some(now),
        phase_ends_at: Some(now + chrono::Duration::seconds(work_secs as i64)),
        current_task_id: todo_id,
    };
    *state.timer_state.write().await = next.clone();

    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    *state.timer_cancel.write().await = Some(tx);
    let machine = PomodoroMachine::new(rounds, work_mins, short_break_mins, long_break_mins);
    spawn_timer_tick(
        app.clone(),
        state.inner().clone(),
        generation,
        rx,
        Some(machine),
        auto_start_break,
        auto_start_work,
    );
    emit_state(&app, &next);
    Ok(next)
}
