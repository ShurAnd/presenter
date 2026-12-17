//! Сопоставление материалов и команд основного и резервного серверов.

use crate::net::{Cmd, StateMsg};
use std::collections::HashSet;

pub(crate) fn map_item_id(primary: &StateMsg, reserve: &StateMsg, id: u64) -> Option<u64> {
    map_id(primary.items.as_slice(), reserve.items.as_slice(), id, |i| (i.id, i.sha256.as_str()))
}

pub(crate) fn map_audio_id(primary: &StateMsg, reserve: &StateMsg, id: u64) -> Option<u64> {
    map_id(primary.audio.tracks.as_slice(), reserve.audio.tracks.as_slice(), id, |t| (t.id, t.sha256.as_str()))
}

fn map_id<T>(primary: &[T], reserve: &[T], id: u64, get: impl for<'a> Fn(&'a T) -> (u64, &'a str)) -> Option<u64> {
    let pos = primary.iter().position(|v| get(v).0 == id)?;
    let hash = get(&primary[pos]).1;
    if hash.is_empty() {
        return None;
    }
    let occurrence = primary[..pos].iter().filter(|v| get(v).1 == hash).count();
    reserve.iter().filter(|v| get(v).1 == hash).nth(occurrence).map(|v| get(v).0)
}

pub(crate) fn item_mapping(primary: &StateMsg, reserve: &StateMsg) -> Vec<Option<u64>> {
    primary.items.iter().map(|i| map_item_id(primary, reserve, i.id)).collect()
}

pub(crate) fn audio_mapping(primary: &StateMsg, reserve: &StateMsg) -> Vec<Option<u64>> {
    primary.audio.tracks.iter().map(|t| map_audio_id(primary, reserve, t.id)).collect()
}

pub(crate) fn mapped_ids(ids: &[Option<u64>]) -> Option<Vec<u64>> {
    ids.iter().copied().collect()
}

pub(crate) fn extra_ids<T>(all: &[T], matched: &[Option<u64>], id: impl Fn(&T) -> u64) -> Vec<u64> {
    let used: HashSet<u64> = matched.iter().flatten().copied().collect();
    all.iter().map(id).filter(|id| !used.contains(id)).collect()
}

pub(crate) fn reorder_commands(current: &[u64], desired: &[u64], audio: bool) -> Option<Vec<Cmd>> {
    if current.len() != desired.len() || desired.iter().any(|id| !current.contains(id)) {
        return None;
    }
    let mut work = current.to_vec();
    let mut out = Vec::new();
    for target in 0..work.len() {
        if work[target] == desired[target] {
            continue;
        }
        let mut pos = (target + 1..work.len()).find(|&i| work[i] == desired[target])?;
        while pos > target {
            let id = work[pos];
            work.swap(pos, pos - 1);
            out.push(if audio { Cmd::AudioMove { id, up: true } } else { Cmd::Move { id, up: true } });
            pos -= 1;
        }
    }
    Some(out)
}

/// Команды, зависящие от уже совпадающего показа или порядка плеера.
/// Их нельзя безопасно начинать с произвольного состояния резерва.
pub(crate) fn needs_aligned_state(cmd: &Cmd) -> bool {
    matches!(
        cmd,
        Cmd::Next
            | Cmd::Prev
            | Cmd::GoTo { .. }
            | Cmd::Play
            | Cmd::AudioToggle
            | Cmd::AudioNext
            | Cmd::AudioPrev
            | Cmd::AudioSeek { .. }
            | Cmd::Zoom { .. }
            | Cmd::Pan { .. }
            | Cmd::PptMedia { .. }
            | Cmd::RestorePptFocus
            | Cmd::RestoreStageFocus
            | Cmd::RestoreFocus
    )
}

/// Преобразовать только локальные идентификаторы. Порядок и относительная семантика команд сохраняются.
pub(crate) fn route_command(cmd: &Cmd, primary: &StateMsg, reserve: &StateMsg) -> Result<Cmd, String> {
    let item = |id| map_item_id(primary, reserve, id).ok_or_else(|| format!("на резерве нет материала с ID {id} или его SHA-256 ещё не готов"));
    let audio = |id| map_audio_id(primary, reserve, id).ok_or_else(|| format!("на резерве нет аудиофайла с ID {id} или его SHA-256 ещё не готов"));
    Ok(match cmd {
        Cmd::Open { id } => Cmd::Open { id: item(*id)? },
        Cmd::Remove { id } => Cmd::Remove { id: item(*id)? },
        Cmd::Move { id, up } => Cmd::Move { id: item(*id)?, up: *up },
        Cmd::VideoRepeat { id, on } => Cmd::VideoRepeat { id: item(*id)?, on: *on },
        Cmd::AudioPlay { id } => Cmd::AudioPlay { id: audio(*id)? },
        Cmd::AudioInsert { id } => Cmd::AudioInsert { id: audio(*id)? },
        Cmd::AudioRemove { id } => Cmd::AudioRemove { id: audio(*id)? },
        Cmd::AudioMove { id, up } => Cmd::AudioMove { id: audio(*id)?, up: *up },
        Cmd::PptMedia { id, action } => Cmd::PptMedia { id: map_media_id(primary, reserve, *id)?, action: *action },
        Cmd::Next => Cmd::Next,
        Cmd::Prev => Cmd::Prev,
        Cmd::GoTo { page } => Cmd::GoTo { page: *page },
        Cmd::Close => Cmd::Close,
        Cmd::Clear => Cmd::Clear,
        Cmd::Background => Cmd::Background,
        Cmd::Play => Cmd::Play,
        Cmd::Clock => Cmd::Clock,
        Cmd::Timer => Cmd::Timer,
        Cmd::TimerSet { countdown, secs } => Cmd::TimerSet { countdown: *countdown, secs: *secs },
        Cmd::TimerRun { run } => Cmd::TimerRun { run: *run },
        Cmd::TimerReset => Cmd::TimerReset,
        Cmd::BackgroundReset => Cmd::BackgroundReset,
        Cmd::AudioEndInsert => Cmd::AudioEndInsert,
        Cmd::AudioToggle => Cmd::AudioToggle,
        Cmd::AudioStop => Cmd::AudioStop,
        Cmd::AudioNext => Cmd::AudioNext,
        Cmd::AudioPrev => Cmd::AudioPrev,
        Cmd::AudioSeek { secs } => Cmd::AudioSeek { secs: *secs },
        Cmd::AudioMode { list, repeat } => Cmd::AudioMode { list: *list, repeat: *repeat },
        Cmd::AudioVolume { volume } => Cmd::AudioVolume { volume: *volume },
        Cmd::AudioClear => Cmd::AudioClear,
        Cmd::Zoom { step } => Cmd::Zoom { step: *step },
        Cmd::Pan { dx, dy } => Cmd::Pan { dx: *dx, dy: *dy },
        Cmd::Cursor { on } => Cmd::Cursor { on: *on },
        Cmd::RestorePptFocus => Cmd::RestorePptFocus,
        Cmd::RestoreStageFocus => Cmd::RestoreStageFocus,
        Cmd::RestoreFocus => Cmd::RestoreFocus,
        Cmd::SetPdfEngine { engine } => Cmd::SetPdfEngine { engine: engine.clone() },
    })
}

fn map_media_id(primary: &StateMsg, reserve: &StateMsg, id: i32) -> Result<i32, String> {
    let pid = primary.active.ok_or_else(|| "на основном сервере нет активной презентации PowerPoint".to_string())?;
    let rid = map_item_id(primary, reserve, pid).ok_or_else(|| "активная презентация отсутствует на резерве".to_string())?;
    if reserve.active != Some(rid) {
        return Err("на резерве открыт другой материал — встроенное медиа не запускалось".into());
    }
    if primary.page != reserve.page {
        return Err("на резерве другой слайд — встроенное медиа не запускалось".into());
    }
    let pos = primary.media.iter().position(|m| m.id == id).ok_or_else(|| format!("медиа с ID {id} уже отсутствует на основном сервере"))?;
    let wanted = &primary.media[pos];
    let same = |m: &crate::net::MediaInfo| {
        m.name == wanted.name
            && m.video == wanted.video
            && m.rect.iter().zip(wanted.rect).all(|(a, b)| (a - b).abs() < 0.0001)
    };
    let occurrence = primary.media[..pos].iter().filter(|m| same(m)).count();
    reserve
        .media
        .iter()
        .filter(|m| same(m))
        .nth(occurrence)
        .map(|m| m.id)
        .ok_or_else(|| format!("медиа «{}» не сопоставлено на резерве", wanted.name))
}

/// Очевидные расхождения, которые видны в существующем StateMsg.
/// Позиции видео/аудио, ход таймера и фаза анимаций здесь намеренно не сравниваются.
pub(crate) fn state_divergence(primary: &StateMsg, reserve: &StateMsg) -> Option<String> {
    match primary.active {
        Some(pid) => {
            let Some(rid) = map_item_id(primary, reserve, pid) else {
                return Some("активный материал отсутствует на резерве или его SHA-256 неизвестен".into());
            };
            if reserve.active != Some(rid) {
                return Some("открыт другой материал".into());
            }
            if primary.page != reserve.page {
                return Some(format!("другой слайд: основной {}, резерв {}", primary.page + 1, reserve.page + 1));
            }
            match (&primary.video, &reserve.video) {
                (Some(p), Some(r)) if p.state != r.state => return Some(format!("видео на резерве: {:?} вместо {:?}", r.state, p.state)),
                (Some(_), None) => return Some("видео на резерве не запущено или ещё не готово".into()),
                (None, Some(_)) => return Some("на резерве осталось открыто видео".into()),
                _ => {}
            }
        }
        None if reserve.active.is_some() => return Some("резерв ещё показывает материал".into()),
        None => {}
    }
    if primary.active.is_none() && primary.screen != reserve.screen {
        return Some("другой экран: фон, часы или таймер".into());
    }
    if primary.background_sha256 != reserve.background_sha256 {
        return Some("фоновое изображение отличается".into());
    }
    if primary.timer.countdown != reserve.timer.countdown || primary.timer.total != reserve.timer.total || primary.timer.running != reserve.timer.running {
        return Some("настройки или состояние запуска таймера отличаются; ход при позднем подключении не восстанавливается".into());
    }
    let timer_tolerance = if primary.timer.running { 3000 } else { 1000 };
    if primary.timer.elapsed.abs_diff(reserve.timer.elapsed) > timer_tolerance {
        return Some("ход таймера заметно отличается; автоматическая коррекция времени не выполняется".into());
    }
    if primary.cursor != reserve.cursor {
        return Some("видимость курсора отличается".into());
    }
    if primary.active.is_some() && (primary.zoom - reserve.zoom).abs() > 0.01 {
        return Some("масштаб отличается".into());
    }
    if primary.pdf_engine.is_some() && reserve.pdf_engine.is_some() && primary.pdf_engine != reserve.pdf_engine {
        return Some("движок PDF отличается".into());
    }
    if primary.audio.state != crate::net::AudioState::Stopped || reserve.audio.state != crate::net::AudioState::Stopped {
        match primary.audio.current {
            Some(id) if map_audio_id(primary, reserve, id) != reserve.audio.current => return Some("в плеере выбран другой трек".into()),
            None if reserve.audio.current.is_some() => return Some("плеер резерва ещё содержит текущий трек".into()),
            _ => {}
        }
    }
    if primary.audio.state != reserve.audio.state {
        return Some("состояние воспроизведения аудио отличается".into());
    }
    match (primary.audio.insert, reserve.audio.insert) {
        (Some(id), Some(rid)) if map_audio_id(primary, reserve, id) != Some(rid) => return Some("на резерве играет другая аудиовставка".into()),
        (Some(_), None) => return Some("на резерве не играет аудиовставка".into()),
        (None, Some(_)) => return Some("на резерве осталась аудиовставка".into()),
        _ => {}
    }
    None
}

pub(crate) fn synchronized_count(primary: &StateMsg, reserve: &StateMsg) -> (usize, usize) {
    let items = item_mapping(primary, reserve)
        .iter()
        .zip(&primary.items)
        .filter(|(rid, p)| {
            rid.is_some_and(|id| reserve.items.iter().any(|r| r.id == id && r.ready)) && p.ready
        })
        .count();
    let audio = audio_mapping(primary, reserve).iter().flatten().count();
    (items + audio, primary.items.len() + primary.audio.tracks.len())
}

#[cfg(test)]
#[path = "standby_tests.rs"]
mod tests;
