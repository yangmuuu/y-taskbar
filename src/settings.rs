use serde::{Deserialize, Serialize};
use std::{io, path::PathBuf};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Column {
    #[serde(default)]
    pub format: Format,
    #[serde(default)]
    pub kind: Kind,
    pub id: String,
    pub label: String,
    pub enabled: bool,
    pub width: i32,
    pub dark: u32,
    pub light: u32,
    pub ms: u64,
}
impl Column {
    pub fn kind(mut self, kind: Kind) -> Self {
        self.kind = kind;
        self
    }
    pub fn new(id: &str, label: &str, width: i32, dark: u32, light: u32) -> Self {
        Self {
            format: Format::default(),
            kind: Kind::Text,
            id: id.into(),
            label: label.into(),
            enabled: true,
            width,
            dark,
            light,
            ms: 1000,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<Format>,
    pub font: String,
    pub size: i32,
    pub bold: bool,
    pub gap: i32,
    pub top: i32,
    pub bottom: i32,
    pub offset: i32,
    pub columns: Vec<Column>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            format: None,
            font: "Microsoft YaHei UI".into(),
            size: 14,
            bold: true,
            gap: 0,
            top: 2,
            bottom: 2,
            offset: 0,
            columns: crate::metrics::sources()
                .iter()
                .map(|s| s.defaults())
                .collect(),
        }
    }
}
impl Settings {
    fn path() -> io::Result<PathBuf> {
        Ok(std::env::current_exe()?.with_file_name("settings.json"))
    }
    pub fn load() -> Self {
        Self::path()
            .ok()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice::<Self>(&b).ok())
            .map(Self::checked)
            .unwrap_or_default()
    }
    pub fn initialize() -> (Self, bool) {
        let Ok(path) = Self::path() else {
            return (Self::default(), false);
        };
        if path.exists() {
            return (Self::load(), true);
        }
        let mut config = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .and_then(|p| std::fs::read(p.join("YTaskbar/settings.json")).ok())
            .and_then(|b| serde_json::from_slice::<Self>(&b).ok())
            .unwrap_or_default()
            .checked();
        // Change only the former built-in widths during the one-time migration.
        for c in &mut config.columns {
            if matches!(
                (c.id.as_str(), c.width),
                ("CPU", 82) | ("内存", 84) | ("上行" | "下行", 102)
            ) {
                c.width = 0;
            }
        }
        if config.gap == 10 {
            config.gap = 0;
        }
        let saved = config.save().is_ok();
        (config, saved)
    }
    pub fn checked(mut self) -> Self {
        self.size = self.size.clamp(8, 32);
        self.gap = self.gap.clamp(0, 48);
        self.top = self.top.clamp(0, 24);
        self.bottom = self.bottom.clamp(0, 24);
        self.offset = self.offset.clamp(-1, 100);
        let mut missing = Self::default().columns;
        let legacy = self.format.take();
        self.columns.retain_mut(|c| {
            let Some(i) = missing.iter().position(|d| d.id == c.id) else {
                return false;
            };
            c.kind = missing.remove(i).kind;
            if let Some(old) = &legacy {
                c.format = old.clone();
            }
            c.format.memory = c.format.memory.min(2);
            if c.width != 0 {
                c.width = c.width.clamp(16, 600);
            }
            c.ms = c.ms.clamp(250, 3600000);
            c.label = crate::emoji::label(&c.label);
            true
        });
        self.columns.extend(missing);
        self
    }
    pub fn save(&self) -> io::Result<()> {
        let path = Self::path()?;
        std::fs::create_dir_all(path.parent().unwrap())?;
        let temp = path.with_extension(format!("{}.tmp", std::process::id()));
        std::fs::write(&temp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(temp, path)
    }
}
#[test]
fn merge_settings() {
    let mut s = Settings::default();
    assert_eq!(s.gap, 0);
    assert!(s.columns.iter().all(|c| c.width == 0));
    s.columns.truncate(1);
    s.columns[0].ms = 0;
    s.columns.push(s.columns[0].clone());
    let s = s.checked();
    assert_eq!(s.columns.len(), Settings::default().columns.len());
    assert_eq!(s.columns[0].ms, 250);
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Format {
    pub memory: usize,
    pub hide_g: bool,
    pub short: bool,
    pub min_mb: bool,
    pub decimals: usize,
    pub hide_percent: bool,
    pub smooth: usize,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    Text,
    Percent,
    Memory,
    Rate,
}

#[test]
fn upgrade_formats() {
    let mut s = Settings::default();
    s.format = Some(Format {
        short: true,
        hide_percent: true,
        ..Default::default()
    });
    let mut s = s.checked();
    s.columns[0].format.hide_percent = false;
    let copy = serde_json::from_str::<Settings>(&serde_json::to_string(&s).unwrap())
        .unwrap()
        .checked();
    assert!(copy.columns[1].format.hide_percent && !copy.columns[0].format.hide_percent);
    assert!(copy.columns[2].format.short);
}
