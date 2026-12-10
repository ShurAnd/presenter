//! Состояния подсистемы ВКС Vinteo: доступность, авторизация и вызов — три независимых
//! набора (спека интеграции, разд. 15). Доступность веб-интерфейса не означает готовность
//! к вызову, а успешный HTTP-ответ на команду — установившееся соединение.

use serde::{Deserialize, Serialize};

/// Доступность веб-интерфейса кодека.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Availability {
    /// Интеграция выключена — ни одного сетевого запроса нет.
    Disabled,
    /// Ещё не проверяли (исполнитель не запускался).
    Unknown,
    /// Проверяем.
    Connecting,
    /// Кодек отвечает по сети. Не значит «готов к вызову».
    Online,
    Offline,
}

impl Availability {
    pub fn label(self) -> &'static str {
        match self {
            Availability::Disabled => "интеграция выключена",
            Availability::Unknown => "неизвестно",
            Availability::Connecting => "проверяем…",
            Availability::Online => "доступен",
            Availability::Offline => "недоступен",
        }
    }

}

/// Авторизация на кодеке.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AuthState {
    /// Кодек не требует входа (или протокол не подтверждён — см. заметку состояния).
    NotRequired,
    Unknown,
    Authenticating,
    Authenticated,
    /// Сессия истекла — попробуем войти заново.
    Expired,
    Failed,
}

impl AuthState {
    pub fn label(self) -> &'static str {
        match self {
            AuthState::NotRequired => "не требуется",
            AuthState::Unknown => "неизвестно",
            AuthState::Authenticating => "входим…",
            AuthState::Authenticated => "выполнена",
            AuthState::Expired => "истекла, возобновляем",
            AuthState::Failed => "не пройдена",
        }
    }

}

/// Состояние вызова. Unknown — не «нет вызова», а «не знаем»: кодек недоступен
/// или протокол не подтверждён. Idle — подтверждённое «на кодеке нет вызова».
///
/// Часть вариантов (Dialing…Disconnecting) в бою строит только подтверждённый
/// протокол кодека (сейчас — Mock в тестах); интерфейс уже умеет их показывать.
#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CallState {
    Unknown,
    Idle,
    Dialing,
    Ringing,
    Incoming,
    Connected,
    Disconnecting,
    Failed,
}

impl CallState {
    pub fn label(self) -> &'static str {
        match self {
            CallState::Unknown => "состояние неизвестно",
            CallState::Idle => "нет вызова",
            CallState::Dialing => "вызываем",
            CallState::Ringing => "звоним у абонента",
            CallState::Incoming => "входящий вызов",
            CallState::Connected => "разговор идёт",
            CallState::Disconnecting => "завершаем",
            CallState::Failed => "вызов не состоялся",
        }
    }


    /// Идёт вызов (или пытаемся): новые исходящие блокируются, «Завершить» доступна.
    pub fn active(self) -> bool {
        matches!(self, CallState::Dialing | CallState::Ringing | CallState::Incoming | CallState::Connected | CallState::Disconnecting)
    }
}

/// Актуальность последнего подтверждённого состояния вызова. Потеря связи с кодеком
/// не означает конец разговора, но и показывать старое состояние как текущее нельзя:
/// GUI обязан отличать свежие данные от устаревших (этап 2, VK-05).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Freshness {
    /// Состояние ещё ни разу не подтверждалось (или устройство сменилось).
    #[default]
    Unknown,
    /// Свежие данные последнего успешного `call_state`.
    Fresh,
    /// Данные были, но кодек давно не отвечал: показанное — «последнее известное».
    Stale,
}

impl Freshness {
    pub fn is_fresh(self) -> bool {
        self == Freshness::Fresh
    }
}

/// Управляющая операция ВКС. Сетевой запрос и подтверждение кодеком — разные вещи:
/// успешный HTTP-ответ на вызов не делает вызов установленным, а `CommandDone`
/// не разрешает повторную команду, пока кодек не подтвердит безопасное состояние
/// (этап 2, VK-03).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum PendingOp {
    /// Ничего не выполняется — команды можно отправлять.
    #[default]
    None,
    /// Команда вызова отправлена, ответа исполнителя ещё нет.
    DialRequest,
    /// Кодек принял команду вызова, но состояние ещё не подтвердило её.
    AwaitDial,
    /// Команда завершения отправлена, ответа ещё нет.
    HangUpRequest,
    /// Кодек принял команду завершения, ждём подтверждения состояния.
    AwaitHangUp,
    /// Результат неоднозначен (тайм-аут/обрыв): нужна сверка состояния.
    Reconcile,
}

impl PendingOp {
    /// Операция в полёте — новые управляющие команды запрещены.
    pub fn busy(self) -> bool {
        self != PendingOp::None
    }

    pub fn label(self) -> &'static str {
        match self {
            PendingOp::None => "",
            PendingOp::DialRequest => "команда вызова отправляется",
            PendingOp::AwaitDial => "ждём подтверждения соединения",
            PendingOp::HangUpRequest => "команда завершения отправляется",
            PendingOp::AwaitHangUp => "ждём подтверждения завершения",
            PendingOp::Reconcile => "результат не подтверждён — нужна сверка",
        }
    }
}

/// Абонент «Избранного»: локальный список, к адресной книге кодека отношения не имеет.
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
pub struct Favorite {
    pub name: String,
    /// IP-адрес, SIP URI, H.323-адрес или номер — как их понимает кодек.
    pub address: String,
}
