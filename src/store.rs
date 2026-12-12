use chrono::{DateTime, FixedOffset, Utc};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    env, fs,
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
    sync::Arc,
};
use uuid::Uuid;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Settings {
    pub emergency_shortcut_key_data: u32,
    pub type_shortcut_key_data: u32,
    pub stop_shortcut_key_data: u32,
    pub emergency_shortcut_enabled: bool,
    pub type_shortcut_enabled: bool,
    pub stop_shortcut_enabled: bool,
    pub always_on_top: bool,
    pub save_type_history: bool,
    pub remote_compatibility: bool,
    pub maximum_history_items: i32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            emergency_shortcut_key_data: 0x77,
            type_shortcut_key_data: 0x78,
            stop_shortcut_key_data: 0x79,
            emergency_shortcut_enabled: true,
            type_shortcut_enabled: true,
            stop_shortcut_enabled: true,
            always_on_top: true,
            save_type_history: false,
            remote_compatibility: false,
            maximum_history_items: 100,
        }
    }
}

pub fn valid_key(code: u32) -> bool {
    let key = code & 0xffff;
    let mods = code >> 16;
    (1..=254).contains(&key)
        && mods <= 7
        && !matches!(key, 0x10..=0x12 | 0x5b | 0x5c | 0xa0..=0xa5)
        && ((0x70..=0x87).contains(&key) || key == 0x13 || mods & 6 != 0)
        && !matches!(code, 0x20048 | 0x40073 | 0x40009 | 0x4001b | 0x2001b)
}

impl Settings {
    pub fn keys(&self) -> [u32; 3] {
        [
            self.emergency_shortcut_key_data,
            self.type_shortcut_key_data,
            self.stop_shortcut_key_data,
        ]
    }
    pub fn enabled(&self) -> [bool; 3] {
        [
            self.emergency_shortcut_enabled,
            self.type_shortcut_enabled,
            self.stop_shortcut_enabled,
        ]
    }
    pub fn set_key(&mut self, i: usize, key: u32) {
        match i {
            0 => self.emergency_shortcut_key_data = key,
            1 => self.type_shortcut_key_data = key,
            2 => self.stop_shortcut_key_data = key,
            _ => unreachable!(),
        }
    }
    pub fn set_enabled(&mut self, i: usize, on: bool) {
        match i {
            0 => self.emergency_shortcut_enabled = on,
            1 => self.type_shortcut_enabled = on,
            2 => self.stop_shortcut_enabled = on,
            _ => unreachable!(),
        }
    }
    fn decode(bytes: &[u8]) -> serde_json::Result<Self> {
        let json: serde_json::Value = serde_json::from_slice(bytes)?;
        let mut settings: Self = serde_json::from_value(json.clone())?;
        for (i, prefix, letter) in [(1, "Type", 't'), (2, "Stop", 's')] {
            let Some(old) = json[format!("{prefix}ShortcutId")].as_str() else {
                continue;
            };
            let old = old.to_ascii_lowercase();
            if json.get(format!("{prefix}ShortcutKeyData")).is_none() {
                let key = u32::from(letter.to_ascii_uppercase());
                if old == format!("ctrl-shift-{letter}") {
                    settings.set_key(i, 0x30000 | key);
                }
                if old == format!("ctrl-alt-{letter}") {
                    settings.set_key(i, 0x60000 | key);
                }
            }
            if json.get(format!("{prefix}ShortcutEnabled")).is_none() && old == "disabled" {
                settings.set_enabled(i, false);
            }
        }
        settings.maximum_history_items = settings.maximum_history_items.clamp(20, 1000);
        let mut used = Vec::new();
        for (i, mut key) in settings.keys().into_iter().enumerate() {
            if !valid_key(key) {
                key = Settings::default().keys()[i];
            }
            if settings.enabled()[i] {
                if used.contains(&key) {
                    key = (0x70..=0x87).find(|k| !used.contains(k)).unwrap();
                }
                used.push(key);
            }
            settings.set_key(i, key);
        }
        Ok(settings)
    }
}

#[derive(Clone, Copy, Default, Serialize, Deserialize, Debug, PartialEq, Eq)]
pub enum Status {
    #[default]
    Started,
    Completed,
    Stopped,
    Failed,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Item {
    #[serde(default = "Uuid::new_v4")]
    pub id: Uuid,
    pub content: Arc<str>,
    pub created_at: DateTime<FixedOffset>,
    pub last_used_at: DateTime<FixedOffset>,
    #[serde(default = "first_use")]
    pub use_count: i32,
    #[serde(default, deserialize_with = "read_status")]
    pub status: Status,
    #[serde(default)]
    pub is_pinned: bool,
}

fn first_use() -> i32 {
    1
}

// JsonStringEnumConverter also accepts enum numbers and case-insensitive names.
fn read_status<'de, D: serde::Deserializer<'de>>(reader: D) -> Result<Status, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum StoredStatus {
        Number(u8),
        Name(String),
    }
    let statuses = [
        Status::Started,
        Status::Completed,
        Status::Stopped,
        Status::Failed,
    ];
    let index = match StoredStatus::deserialize(reader)? {
        StoredStatus::Number(n) => Some(usize::from(n)),
        StoredStatus::Name(s) => ["Started", "Completed", "Stopped", "Failed"]
            .iter()
            .position(|v| v.eq_ignore_ascii_case(&s))
            .or_else(|| s.parse().ok()),
    };
    index
        .and_then(|i| statuses.get(i).copied())
        .ok_or_else(|| serde::de::Error::custom("invalid history status"))
}

#[derive(Default)]
pub struct History(pub Vec<Item>);

impl History {
    pub fn start(&mut self, text: Arc<str>, limit: i32) -> Uuid {
        let now = Utc::now().fixed_offset();
        let mut item = if let Some(i) = self.0.iter().position(|item| item.content == text) {
            self.0.remove(i)
        } else {
            Item {
                id: Uuid::new_v4(),
                content: text,
                created_at: now,
                last_used_at: now,
                use_count: 0,
                status: Status::Started,
                is_pinned: false,
            }
        };
        item.use_count = item.use_count.saturating_add(1);
        item.last_used_at = now;
        item.status = Status::Started;
        let id = item.id;
        self.0.insert(0, item);
        self.trim(limit);
        id
    }

    // In memory, newest items come first regardless of pin state.
    pub fn trim(&mut self, limit: i32) {
        let mut remaining = limit.clamp(20, 1000) as usize;
        if self.0.len() <= remaining {
            return;
        }
        self.0.retain(|item| {
            if item.is_pinned {
                return true;
            }
            if remaining == 0 {
                return false;
            }
            remaining -= 1;
            true
        });
    }
}

pub struct Paths {
    pub settings: PathBuf,
    pub history: PathBuf,
}

impl Paths {
    pub fn user() -> io::Result<Self> {
        fn path(var: &str, file: &str) -> io::Result<PathBuf> {
            env::var_os(var)
                .map(|v| PathBuf::from(v).join("TypeClipboard").join(file))
                .ok_or_else(|| io::Error::other(format!("{var} is unavailable")))
        }
        Ok(Self {
            settings: path("LOCALAPPDATA", "settings.json")?,
            history: path("APPDATA", "type-history.json")?,
        })
    }
}

fn read(path: &Path) -> io::Result<Vec<u8>> {
    match fs::read(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        result => result,
    }
}

fn without_bom(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes)
}

pub fn load_settings(path: &Path) -> io::Result<Settings> {
    Ok(Settings::decode(without_bom(&read(path)?)).unwrap_or_default())
}

pub fn load_history(path: &Path, limit: i32) -> io::Result<History> {
    let data = read(path)?;
    if data.is_empty() {
        return Ok(History::default());
    }
    if let Ok(mut items) = serde_json::from_slice::<Vec<Item>>(without_bom(&data)) {
        let mut ids = HashSet::new();
        if items.iter().all(|i| {
            !i.id.is_nil() && ids.insert(i.id) && !i.content.trim().is_empty() && i.use_count > 0
        }) {
            items.sort_by_key(|i| std::cmp::Reverse(i.last_used_at));
            let mut history = History(items);
            history.trim(limit);
            return Ok(history);
        }
    }
    fs::rename(
        path,
        path.with_file_name(format!("type-history-corrupted-{}.json", Uuid::new_v4())),
    )?;
    Ok(History::default())
}

pub fn save(path: &Path, value: &impl Serialize) -> io::Result<()> {
    fs::create_dir_all(
        path.parent()
            .ok_or_else(|| io::Error::other("Missing parent directory"))?,
    )?;
    let temp = path.with_extension(format!("{}.tmp", Uuid::new_v4()));
    let file = fs::File::create_new(&temp)?;
    let result = (|| {
        let mut writer = BufWriter::new(file);
        serde_json::to_writer(&mut writer, value)?;
        writer.flush()?;
        drop(writer);
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

#[cfg(test)]
pub mod tests {
    use super::*;
    pub struct Temp(pub PathBuf);
    impl Temp {
        pub fn new() -> Self {
            let dir = env::temp_dir().join(format!("typeclipboard-test-{}", Uuid::new_v4()));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }
        pub fn paths(&self) -> Paths {
            Paths {
                settings: self.0.join("settings.json"),
                history: self.0.join("history.json"),
            }
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn legacy_settings_and_precedence() {
        let old=Settings::decode(br#"{"TypeShortcutId":"CTRL-SHIFT-T","StopShortcutId":"disabled","MaximumHistoryItems":1}"#).unwrap();
        assert_eq!(old.type_shortcut_key_data, 0x30054);
        assert!(!old.stop_shortcut_enabled && !old.save_type_history && !old.remote_compatibility);
        assert_eq!(old.maximum_history_items, 20);
        let modern=Settings::decode(br#"{"TypeShortcutId":"disabled","TypeShortcutEnabled":true,"TypeShortcutKeyData":122,"SaveTypeHistory":true,"RemoteCompatibility":true,"MaximumHistoryItems":5000}"#).unwrap();
        assert!(
            modern.type_shortcut_enabled && modern.save_type_history && modern.remote_compatibility
        );
        assert_eq!(
            (modern.maximum_history_items, modern.type_shortcut_key_data),
            (1000, 122)
        );
    }
    #[test]
    fn invalid_and_duplicate_keys_recover() {
        let s=Settings::decode(br#"{"EmergencyShortcutKeyData":88,"TypeShortcutKeyData":119,"StopShortcutKeyData":119}"#).unwrap();
        assert_eq!(s.keys().into_iter().collect::<HashSet<_>>().len(), 3);
        for key in [
            0x10, 0x20048, 0x40073, 0x40009, 0x4001b, 0x2001b, 0x5b, 0x10041, 0xff,
        ] {
            assert!(!valid_key(key));
        }
        for key in [0x13, 0x70, 0x87, 0x30054, 0x60053] {
            assert!(valid_key(key));
        }
    }
    #[test]
    fn dotnet_json_roundtrip_with_offsets_and_fractional_seconds() {
        let tmp = Temp::new();
        let path = tmp.paths().history;
        let old = r#"[{"Id":"13e03bd5-a60b-4fb2-bb1e-1288c942d31d","Content":"text\r\n\u4e2d\ud83d\ude00","CreatedAt":"2026-01-03T21:11:21.1234567+10:00","LastUsedAt":"2026-01-03T21:11:21.1234567+10:00","UseCount":8,"Status":"Completed","IsPinned":true}]"#;
        fs::write(&path, [&[0xef, 0xbb, 0xbf][..], old.as_bytes()].concat()).unwrap();
        let h = load_history(&path, 100).unwrap();
        assert_eq!(&*h.0[0].content, "text\r\n中😀");
        save(&path, &h.0).unwrap();
        let new: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let old: serde_json::Value = serde_json::from_str(old).unwrap();
        for key in ["Id", "Content", "UseCount", "Status", "IsPinned"] {
            assert_eq!(old[0][key], new[0][key]);
        }
        assert_eq!(
            load_history(&path, 100).unwrap().0[0].last_used_at,
            h.0[0].last_used_at
        );
    }
    #[test]
    fn older_history_defaults_and_numeric_statuses() {
        let mut record = serde_json::json!({"Content":"legacy","CreatedAt":"2020-01-01T00:00:00Z","LastUsedAt":"2020-01-01T00:00:00Z"});
        let item: Item = serde_json::from_value(record.clone()).unwrap();
        assert!(!item.id.is_nil() && !item.is_pinned);
        assert_eq!((item.use_count, item.status), (1, Status::Started));
        for status in [serde_json::json!(2), serde_json::json!("stopped")] {
            record["Status"] = status;
            assert_eq!(
                serde_json::from_value::<Item>(record.clone())
                    .unwrap()
                    .status,
                Status::Stopped
            );
        }
    }
    #[test]
    fn quarantine_only_corrupt_files() {
        let tmp = Temp::new();
        let path = tmp.paths().history;
        fs::write(&path, b"[{").unwrap();
        assert!(load_history(&path, 20).unwrap().0.is_empty());
        assert_eq!(
            fs::read(
                fs::read_dir(&tmp.0)
                    .unwrap()
                    .next()
                    .unwrap()
                    .unwrap()
                    .path()
            )
            .unwrap(),
            b"[{"
        );
        fs::create_dir(&path).unwrap();
        assert!(load_history(&path, 20).is_err());
        assert!(save(&path, &Vec::<Item>::new()).is_err());
        assert_eq!(fs::read_dir(&tmp.0).unwrap().count(), 2);
    }
    #[test]
    fn history_limit_reuse_and_stable_snapshot() {
        let mut h = History::default();
        let pin = h.start("pin".into(), 20);
        h.0[0].is_pinned = true;
        for i in 0..25 {
            h.start(i.to_string().into(), 20);
        }
        assert_eq!(h.0.len(), 21);
        assert_eq!(h.start("pin".into(), 20), pin);
        let snapshot = h.0.clone();
        h.0[0].status = Status::Failed;
        assert_eq!(snapshot[0].status, Status::Started);
        assert!(Arc::ptr_eq(&snapshot[0].content, &h.0[0].content));
        assert_eq!(h.0[0].use_count, 2);
        h.0[0].is_pinned = false;
        h.trim(20);
        assert_eq!(h.0.len(), 20);
        assert_eq!(h.0[0].id, pin);
    }
}
