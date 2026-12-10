//! Настройки программы и список сохранённых серверов.

use crate::*;

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub(crate) struct Config {
    pub(crate) ip: String,
    pub(crate) port: String,
    pub(crate) password: String,
    /// Название сервера для списка (необязательно), например «Зал 1».
    pub(crate) name: String,
    pub(crate) windowed: bool,
    /// Клавиши в окне программы (стрелки, PageUp/PageDown, пробел, цифры + Enter) управляют показом.
    pub(crate) keyboard: bool,
    /// Предпочтительный PDF-движок на этом ПК: "pdfium" или "hayro".
    pub(crate) pdf_engine: String,
    /// Монитор для показа: системное имя `\\.\DISPLAY2`; пусто — основной.
    pub(crate) monitor: String,
    /// Серверы, к которым подключались, — последний использованный первым.
    #[serde(deserialize_with = "null_as_empty")]
    pub(crate) servers: Vec<SavedServer>,
    /// Совместимость со старым сетевым транспортом: выбранный резервный сервер.
    pub(crate) reserve: String,
    /// Совместимость со старым транспортом: дублирование загружаемых файлов на резерв.
    pub(crate) mirror: bool,
    /// Плеер (на сервере): играть по списку, по кругу, громкость 0–100.
    pub(crate) audio_list: bool,
    pub(crate) audio_repeat: bool,
    pub(crate) audio_volume: u8,
    /// Выбранный фон сцены — имя исходного файла (для показа); пусто — стандартный.
    pub(crate) background: String,
    /// Тёмная тема операторского окна (3.0). Светлая — по умолчанию.
    pub(crate) dark: bool,
    /// Автоматически открывать отдельное окно оператора после запуска группы.
    pub(crate) operator_auto_open: bool,
    /// Показывать текущий материал группы в отдельном оконном runtime
    /// оператора. Это сессионная настройка: при каждом новом запуске Controller
    /// она выключена и в файл настроек не записывается. Старое встраивание и
    /// `operator_auto_open` сюда не мигрируют.
    #[serde(skip)]
    pub(crate) operator_show_material: bool,
    /// Локальный звук операторского видеоплеера. По умолчанию выключен,
    /// чтобы не создавать второй звуковой тракт в зале. На Agent не влияет.
    pub(crate) operator_local_muted: bool,
    /// Последняя нормальная геометрия отдельного окна оператора в точках egui:
    /// `[x, y, width, height]`. `None` — использовать центрирование по умолчанию.
    pub(crate) operator_window: Option<[f32; 4]>,
    /// Режим приложения: controller / agent (применяется после перезапуска).
    /// Устаревшее значение classic читается как controller.
    pub(crate) app_mode: String,
}

/// `"servers": null` (файл правили руками или другой программой) читаем как пустой список,
/// иначе из-за одного поля пропали бы все настройки.
pub(crate) fn null_as_empty<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<SavedServer>, D::Error> {
    Ok(Option::<Vec<SavedServer>>::deserialize(d)?.unwrap_or_default())
}

impl Default for Config {
    fn default() -> Self {
        Self {
            ip: "127.0.0.1".into(),
            port: "14999".into(),
            password: "default_password".into(),
            name: String::new(),
            windowed: false,
            keyboard: true,
            pdf_engine: "pdfium".into(),
            monitor: String::new(),
            servers: Vec::new(),
            reserve: String::new(),
            mirror: true,
            audio_list: true,
            audio_repeat: false,
            audio_volume: 100,
            background: String::new(),
            dark: false,
            operator_auto_open: false,
            operator_show_material: false,
            operator_local_muted: true,
            operator_window: None,
            app_mode: "controller".into(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Default, PartialEq)]
#[serde(default)]
pub(crate) struct SavedServer {
    pub(crate) name: String,
    pub(crate) ip: String,
    pub(crate) port: String,
    pub(crate) password: String,
}

impl SavedServer {
    /// Сервер узнаём по адресу и порту.
    pub(crate) fn key(&self) -> String {
        format!("{}:{}", self.ip.trim(), self.port.trim())
    }

    pub(crate) fn label(&self) -> String {
        if self.name.trim().is_empty() { self.key() } else { format!("{} — {}", self.name.trim(), self.key()) }
    }
}

/// Добавить сервер в список сохранённых, не меняя порядок остальных. Такой адрес уже есть —
/// обновить его на том же месте; список переполнен — уходит самый давний, но не только что добавленный.
#[cfg(test)]
pub(crate) fn upsert_server(list: &mut Vec<SavedServer>, srv: SavedServer) {
    let key = srv.key();
    match list.iter_mut().find(|s| s.key() == key) {
        Some(s) => *s = srv,
        None => {
            list.push(srv);
            if list.len() > MAX_SERVERS {
                list.remove(MAX_SERVERS - 1);
            }
        }
    }
}

/// Сколько серверов помнить.
pub(crate) const MAX_SERVERS: usize = 20;

/// Добавить в `ours` серверы из `other`, которых там нет (кроме забытых в этом сеансе).
/// Наш порядок сохраняется: свои — первыми.
pub(crate) fn merge_servers(ours: &mut Vec<SavedServer>, other: Vec<SavedServer>, forgotten: &HashSet<String>) {
    for srv in other {
        let key = srv.key();
        if !forgotten.contains(&key) && !ours.iter().any(|s| s.key() == key) {
            ours.push(srv);
        }
    }
    ours.truncate(MAX_SERVERS);
}

/// Временный файл записи — рядом с основным и с номером процесса: две копии программы
/// на одном компьютере пишут один файл настроек и не должны мешать друг другу.
pub(crate) fn tmp_path(path: &Path) -> PathBuf {
    path.with_extension(format!("json.{}.tmp", std::process::id()))
}

/// Записать файл настроек через временный файл и переименование — как `save_list` у списка:
/// сбой посреди записи (нехватка места, выключение) оставит прежний файл целым.
pub(crate) fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    let tmp = tmp_path(path);
    match std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, path)) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}
