use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct TimerInfo {
    /// Обратный отсчёт; иначе секундомер.
    pub countdown: bool,
    /// Длительность обратного отсчёта, с.
    pub total: u32,
    /// Сколько прошло на момент отправки состояния, мс. Пока таймер идёт, клиент досчитывает сам.
    pub elapsed: u64,
    pub running: bool,
}

/// Таймер на сервере. Время считается от `Instant`, поэтому не зависит от частоты кадров.
pub struct Timer {
    countdown: bool,
    total: u32,
    /// Сколько набежало до последней остановки, мс.
    base: u64,
    started: Option<Instant>,
}

impl Default for Timer {
    fn default() -> Self {
        Self { countdown: true, total: 5 * 60, base: 0, started: None }
    }
}

/// Больше 99 часов таймер не показывает.
const MAX_SECS: u32 = 99 * 3600 + 59 * 60 + 59;

impl Timer {
    fn elapsed(&self) -> u64 {
        self.base + self.started.map_or(0, |t| t.elapsed().as_millis() as u64)
    }

    pub fn info(&self) -> TimerInfo {
        TimerInfo { countdown: self.countdown, total: self.total, elapsed: self.elapsed(), running: self.started.is_some() }
    }

    /// Adapter: принять read-only прикладное состояние таймера. `elapsed`
    /// становится базой, а работающий таймер продолжает идти от текущего
    /// локального Instant.
    pub fn apply_info(&mut self, info: &TimerInfo) {
        self.countdown = info.countdown;
        self.total = info.total.clamp(1, MAX_SECS);
        self.base = info.elapsed;
        self.started = info.running.then(Instant::now);
    }

    /// Смена режима сбрасывает таймер; новая длительность того же режима время не трогает
    /// (так можно добавить минуту идущему отсчёту).
    pub fn set(&mut self, countdown: bool, secs: u32) {
        if countdown != self.countdown {
            self.reset();
        }
        self.countdown = countdown;
        self.total = secs.clamp(1, MAX_SECS);
    }

    pub fn run(&mut self, run: bool) {
        match (run, self.started) {
            (true, None) => self.started = Some(Instant::now()),
            (false, Some(_)) => {
                self.base = self.elapsed();
                self.started = None;
            }
            _ => {}
        }
    }

    pub fn reset(&mut self) {
        self.base = 0;
        self.started = None;
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Phase {
    Normal,
    /// Обратный отсчёт: осталась последняя минута.
    Warn,
    /// Обратный отсчёт: время вышло (дальше идёт перерасход со знаком «+»).
    Over,
}

/// Текст таймера («04:59», «1:02:03», «+00:12») и его фаза. `extra` — сколько мс прошло с момента,
/// когда сняли `info` (клиент досчитывает идущий таймер сам).
pub fn timer_text(info: &TimerInfo, extra: u64) -> (String, Phase) {
    let elapsed = info.elapsed + if info.running { extra } else { 0 };
    let hms = |s: u64| if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{:02}:{:02}", s / 60, s % 60) };
    if !info.countdown {
        return (hms(elapsed / 1000), Phase::Normal);
    }
    let total = info.total as u64 * 1000;
    if elapsed < total {
        // Оставшиеся секунды округляем вверх: «00:01» до самого конца, затем сразу «00:00».
        let left = (total - elapsed).div_ceil(1000);
        (hms(left), if left <= 60 { Phase::Warn } else { Phase::Normal })
    } else if elapsed - total < 1000 {
        (hms(0), Phase::Over)
    } else {
        (format!("+{}", hms((elapsed - total) / 1000)), Phase::Over)
    }
}

/// Через сколько сменится текст идущего таймера (чтобы перерисовать ровно тогда).
pub fn timer_tick(info: &TimerInfo, extra: u64) -> Duration {
    let elapsed = info.elapsed + extra;
    Duration::from_millis(1000 - elapsed % 1000 + 5)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(countdown: bool, total: u32, elapsed: u64, running: bool) -> TimerInfo {
        TimerInfo { countdown, total, elapsed, running }
    }

    #[test]
    fn countdown_text() {
        assert_eq!(timer_text(&info(true, 300, 0, false), 0), ("05:00".into(), Phase::Normal));
        assert_eq!(timer_text(&info(true, 300, 1, true), 0), ("05:00".into(), Phase::Normal));
        assert_eq!(timer_text(&info(true, 300, 1000, true), 0), ("04:59".into(), Phase::Normal));
        assert_eq!(timer_text(&info(true, 300, 240_000, true), 0), ("01:00".into(), Phase::Warn));
        assert_eq!(timer_text(&info(true, 300, 299_500, true), 0), ("00:01".into(), Phase::Warn));
        assert_eq!(timer_text(&info(true, 300, 300_000, true), 0), ("00:00".into(), Phase::Over));
        assert_eq!(timer_text(&info(true, 300, 312_400, true), 0), ("+00:12".into(), Phase::Over));
        assert_eq!(timer_text(&info(true, 7200, 0, false), 0), ("2:00:00".into(), Phase::Normal));
        // Клиент досчитывает идущий таймер, стоящий — нет.
        assert_eq!(timer_text(&info(true, 300, 0, true), 2000).0, "04:58");
        assert_eq!(timer_text(&info(true, 300, 0, false), 2000).0, "05:00");
    }

    #[test]
    fn stopwatch_text() {
        assert_eq!(timer_text(&info(false, 300, 0, false), 0).0, "00:00");
        assert_eq!(timer_text(&info(false, 300, 61_999, true), 0).0, "01:01");
        assert_eq!(timer_text(&info(false, 300, 3_723_000, true), 0).0, "1:02:03");
    }

    #[test]
    fn timer_logic() {
        let mut t = Timer::default();
        assert!(t.info().countdown && t.info().total == 300 && !t.info().running);
        t.base = 10_000;
        t.set(true, 600); // та же «обратная» — время не сбрасывается
        assert_eq!((t.info().total, t.info().elapsed), (600, 10_000));
        t.set(false, 600); // смена режима — сброс
        assert_eq!(t.info().elapsed, 0);
        t.run(true);
        assert!(t.info().running);
        t.run(false);
        assert!(!t.info().running);
        t.reset();
        assert_eq!(t.info().elapsed, 0);
    }
}
