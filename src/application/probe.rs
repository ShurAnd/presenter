//! Диагностический headless-прогон прикладного runtime.
//!
//! Запускается только явным аргументом `--application-probe`; не создаёт
//! egui-окно и не использует пользовательский профиль восстановления. Нужен,
//! чтобы проверить команды, snapshot, сроки и подтверждённую остановку без
//! вызова `eframe::App::update`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::fleet::recovery::{
    now_unix_ms, SavedActiveShow, SavedMaterial, SavedParticipant, SavedPhase, STATE_VERSION,
};
use crate::fleet::AppMode;
use crate::material::{DisplayMode, MaterialKind};

use super::commands::{AppCommand, CommandReply, RecoveryCommand};
use super::runtime::ApplicationHandle;

pub(crate) fn run() -> Result<String, String> {
    let dir = std::env::temp_dir().join(format!(
        "presentator-application-probe-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|error| format!("probe dir: {error}"))?;
    let result = run_in(&dir, dir.join("recovery.json"));
    let _ = std::fs::remove_dir_all(&dir);
    result
}

fn run_in(dir: &std::path::Path, state_path: std::path::PathBuf) -> Result<String, String> {
    let _ = dir;
    let saved = probe_state();
    let text = serde_json::to_vec(&saved).map_err(|error| format!("probe state JSON: {error}"))?;
    std::fs::write(&state_path, text).map_err(|error| format!("probe state write: {error}"))?;

    let handle = ApplicationHandle::start(
        AppMode::Controller,
        Some(state_path.clone()),
        Arc::new(|| {}),
    );
    let initial = handle.snapshot();
    if initial.recovery.prompt.is_none() {
        return Err("runtime не загрузил сохранённое состояние в snapshot".into());
    }

    match handle.submit(AppCommand::Recovery(RecoveryCommand::TakePrompt)) {
        CommandReply::Prompt { saved: Some(taken), .. } => {
            if taken.group_id != saved.group_id {
                return Err("TakePrompt вернул другое мероприятие".into());
            }
        }
        other => return Err(format!("TakePrompt: неожиданный ответ {other:?}")),
    }
    let after_take = handle.snapshot();
    if after_take.recovery.prompt.is_some() {
        return Err("prompt не очищен после решения оператора".into());
    }

    match handle.submit(AppCommand::Recovery(RecoveryCommand::Discard)) {
        CommandReply::Discarded(Ok(())) => {}
        other => return Err(format!("Discard: неожиданный ответ {other:?}")),
    }
    match handle.submit(AppCommand::Recovery(RecoveryCommand::SetEnabled(true))) {
        CommandReply::Accepted { .. } => {}
        other => return Err(format!("SetEnabled: неожиданный ответ {other:?}")),
    }
    match handle.submit(AppCommand::Recovery(RecoveryCommand::Flush {
        saved: None,
        active: false,
    })) {
        CommandReply::Saved(Ok(())) => {}
        other => return Err(format!("Flush: неожиданный ответ {other:?}")),
    }

    // Сроки исполняет поток runtime. Небольшое ожидание здесь — часть
    // диагностического прогона, а не рабочая задержка показа.
    std::thread::sleep(Duration::from_millis(300));
    // Команда, меняющая состояние, публикует snapshot вместе с текущими
    // метриками; иначе они обновляются только раз в секунду.
    let _ = handle.submit(AppCommand::Recovery(RecoveryCommand::CancelPending));
    let snapshot = handle.snapshot();
    if snapshot.metrics.iterations == 0 || snapshot.metrics.deadline_fires == 0 {
        return Err("планировщик runtime не выполнил ни одного срока".into());
    }
    if snapshot.revision == 0 {
        return Err("snapshot не публиковался".into());
    }

    let done = handle.done_flag();
    handle.request_shutdown();
    let deadline = Instant::now() + Duration::from_secs(2);
    while !done.load(std::sync::atomic::Ordering::SeqCst) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    if !done.load(std::sync::atomic::Ordering::SeqCst) {
        return Err("runtime не подтвердил остановку".into());
    }

    Ok(format!(
        "APPLICATION_PROBE OK instance={} revision={} commands={} deadlines={} snapshots={} state_removed={}",
        handle.instance_id(),
        snapshot.revision,
        snapshot.metrics.commands,
        snapshot.metrics.deadline_fires,
        snapshot.metrics.snapshots,
        !state_path.exists()
    ))
}

fn probe_state() -> SavedActiveShow {
    SavedActiveShow {
        version: STATE_VERSION,
        phase: SavedPhase::Active,
        group_id: 1,
        material: SavedMaterial {
            sha256: "a".repeat(64),
            size: 1,
            name: "probe.pptx".into(),
            kind: MaterialKind::PowerPoint,
            source: None,
            item_id: None,
        },
        position: Some(1),
        single: false,
        total: Some(1),
        click_index: None,
        click_count: None,
        participants: vec![SavedParticipant {
            agent_id: "probe-agent".into(),
            show_id: 2,
            display_mode: DisplayMode::Native,
            locally_closed: false,
            muted: None,
        }],
        retired: Vec::new(),
        started_at_unix_ms: None,
        saved_at_unix_ms: now_unix_ms(),
        chairman_appointment: None,
    }
}
