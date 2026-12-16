//! Настройки (раздел 8 ТЗ): `%APPDATA%\Glide\config.toml`, версия схемы, валидация,
//! атомарная запись. Некорректный файл не приводит к падению: делается резервная копия,
//! загружаются defaults.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use glide_core::{Hotkey, ThemeMode};
use serde::{Deserialize, Serialize};

pub const FILE_NAME: &str = "config.toml";
pub const VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ConfigV1 {
    pub version: u32,
    pub hotkey: String,
    /// Открывать панель по Alt+Tab вместо системного переключателя (FR-14).
    pub alt_tab: bool,
    pub theme_id: String,
    pub appearance: Appearance,
    pub animation: Animation,
    pub previews: Previews,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    pub blur: bool,
    pub icon_size: f32,
    pub radius: u8,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Animation {
    pub enabled: bool,
    pub duration_scale: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Previews {
    pub enabled: bool,
}

impl Default for ConfigV1 {
    fn default() -> Self {
        Self {
            version: VERSION,
            hotkey: "ctrl+alt+space".into(),
            alt_tab: false,
            theme_id: "system".into(),
            appearance: Appearance::default(),
            animation: Animation::default(),
            previews: Previews::default(),
        }
    }
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            blur: true,
            icon_size: 56.0,
            radius: 22,
        }
    }
}

impl Default for Animation {
    fn default() -> Self {
        Self {
            enabled: true,
            duration_scale: 1.0,
        }
    }
}

impl ConfigV1 {
    pub fn validate(&self) -> Result<(), String> {
        if self.version == 0 {
            return Err("version должна быть не меньше 1".into());
        }
        if Hotkey::parse(&self.hotkey).is_none() {
            return Err("hotkey: ожидается строка вида ctrl+alt+space".into());
        }
        if ThemeMode::parse(&self.theme_id).is_none() {
            return Err("theme_id: допустимы dark, light, system".into());
        }
        if !(32.0..=96.0).contains(&self.appearance.icon_size) {
            return Err("appearance.icon_size: допустимо 32–96".into());
        }
        if self.appearance.radius > 40 {
            return Err("appearance.radius: допустимо 0–40".into());
        }
        if !(0.25..=4.0).contains(&self.animation.duration_scale) {
            return Err("animation.duration_scale: допустимо 0.25–4".into());
        }
        Ok(())
    }
}

/// Результат загрузки. `warning` стоит показать пользователю.
#[derive(Debug)]
pub struct Loaded {
    pub config: ConfigV1,
    pub warning: Option<String>,
}

/// Папка настроек. `GLIDE_CONFIG_DIR` переопределяет её (тесты, portable-запуск).
pub fn config_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("GLIDE_CONFIG_DIR") {
        return Some(dir.into());
    }
    std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("Glide"))
}

/// Однократно переносит настройки из папки прежнего названия приложения (AeroSwitch),
/// если в новой папке конфига ещё нет. Старый файл остаётся на месте.
pub fn migrate_legacy(dir: &Path) -> io::Result<()> {
    let Some(old) = dir.parent().map(|p| p.join("AeroSwitch").join(FILE_NAME)) else {
        return Ok(());
    };
    let new = dir.join(FILE_NAME);
    if new.try_exists()? || !old.try_exists()? {
        return Ok(());
    }
    fs::create_dir_all(dir)?;
    fs::copy(old, new).map(|_| ())
}

/// Загружает конфиг из `dir`, создавая файл при первом запуске. Никогда не паникует.
pub fn load(dir: &Path) -> Loaded {
    let path = dir.join(FILE_NAME);
    let defaults = |warning| Loaded {
        config: ConfigV1::default(),
        warning,
    };
    let bytes = match fs::read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return defaults(
                save(dir, &ConfigV1::default())
                    .err()
                    .map(|e| format!("Не удалось создать config.toml: {e}")),
            );
        }
        // Файл есть, но не читается (занят, нет прав): не трогаем его.
        Err(e) => return defaults(Some(format!("Не удалось прочитать config.toml: {e}"))),
    };
    let problem = match std::str::from_utf8(&bytes) {
        Err(_) => "файл не в UTF-8".to_owned(),
        Ok(text) => match toml::from_str::<ConfigV1>(text.trim_start_matches('\u{feff}')) {
            Err(e) => e.message().to_owned(),
            // Файл от более новой версии приложения: не перезаписываем.
            Ok(c) if c.version > VERSION => {
                return defaults(Some(format!(
                    "config.toml имеет версию {}, поддерживается {VERSION}. Используются настройки по умолчанию.",
                    c.version
                )));
            }
            Ok(c) => match c.validate() {
                Ok(()) => {
                    return Loaded {
                        config: c,
                        warning: None,
                    }
                }
                Err(e) => e,
            },
        },
    };
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let backup = dir.join(format!("config.invalid-{stamp}.toml"));
    // Defaults записываются только после того, как копия пользовательского файла сохранена.
    let tail = match fs::write(&backup, &bytes).and_then(|()| save(dir, &ConfigV1::default())) {
        Ok(()) => format!("Прежний файл сохранён как {}.", backup.display()),
        Err(e) => format!("Сохранить резервную копию или новый файл не удалось: {e}"),
    };
    defaults(Some(format!(
        "Ошибка в config.toml: {problem}. Используются настройки по умолчанию. {tail}"
    )))
}

/// Атомарная запись: временный файл в той же папке, затем rename поверх.
pub fn save(dir: &Path, config: &ConfigV1) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let text = toml::to_string_pretty(config).map_err(io::Error::other)?;
    let tmp = dir.join(format!("{FILE_NAME}.{}.tmp", std::process::id()));
    let result = (|| {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, dir.join(FILE_NAME))
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(name: &str) -> Self {
            let p = std::env::temp_dir()
                .join(format!("glide-config-test-{}-{name}", std::process::id()));
            fs::create_dir_all(&p).unwrap();
            Self(p)
        }
        fn write(&self, text: &str) {
            fs::write(self.0.join(FILE_NAME), text).unwrap();
        }
        fn read(&self) -> String {
            fs::read_to_string(self.0.join(FILE_NAME)).unwrap()
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn missing_file_is_created_with_defaults() {
        let d = TempDir::new("missing");
        let l = load(&d.0);
        assert!(l.warning.is_none());
        assert_eq!(
            toml::from_str::<ConfigV1>(&d.read()).unwrap(),
            ConfigV1::default()
        );
    }

    #[test]
    fn partial_file_is_completed_with_defaults() {
        let d = TempDir::new("partial");
        d.write("hotkey = \"ctrl+shift+f11\"\n[appearance]\nblur = false\n");
        let l = load(&d.0);
        assert!(l.warning.is_none());
        assert_eq!(l.config.hotkey, "ctrl+shift+f11");
        assert!(!l.config.appearance.blur);
        assert_eq!(l.config.appearance.icon_size, 56.0);
    }

    #[test]
    fn broken_file_is_backed_up_and_replaced() {
        let d = TempDir::new("broken");
        d.write("hotkey = [oops");
        let l = load(&d.0);
        assert_eq!(l.config, ConfigV1::default());
        assert!(l.warning.is_some());
        let backup = fs::read_dir(&d.0)
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| {
                p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("config.invalid-")
            })
            .expect("backup");
        assert_eq!(fs::read_to_string(backup).unwrap(), "hotkey = [oops");
        assert!(load(&d.0).warning.is_none());
    }

    #[test]
    fn newer_version_is_left_untouched() {
        let d = TempDir::new("newer");
        d.write("version = 99\n");
        assert!(load(&d.0).warning.is_some());
        assert_eq!(d.read(), "version = 99\n");
    }

    #[test]
    fn validation_rejects_out_of_range_values() {
        let bad: [fn(&mut ConfigV1); 7] = [
            |c| c.version = 0,
            |c| c.hotkey = "space".into(),
            |c| c.theme_id = "neon".into(),
            |c| c.appearance.icon_size = f32::NAN,
            |c| c.appearance.radius = 200,
            |c| c.animation.duration_scale = 0.0,
            |c| c.animation.duration_scale = f32::INFINITY,
        ];
        for mutate in bad {
            let mut c = ConfigV1::default();
            mutate(&mut c);
            assert!(c.validate().is_err(), "{c:?}");
        }
        assert!(ConfigV1::default().validate().is_ok());
    }

    #[test]
    fn legacy_config_is_copied_once_and_never_overwrites() {
        let root = TempDir::new("legacy");
        let (old, new) = (root.0.join("AeroSwitch"), root.0.join("Glide"));
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join(FILE_NAME), "hotkey = \"ctrl+alt+q\"").unwrap();
        migrate_legacy(&new).unwrap();
        assert_eq!(load(&new).config.hotkey, "ctrl+alt+q");
        fs::write(old.join(FILE_NAME), "hotkey = \"ctrl+alt+w\"").unwrap();
        migrate_legacy(&new).unwrap();
        assert_eq!(load(&new).config.hotkey, "ctrl+alt+q");
    }

    #[test]
    fn save_replaces_existing_file_without_leftovers() {
        let d = TempDir::new("save");
        d.write("old");
        save(&d.0, &ConfigV1::default()).unwrap();
        assert_eq!(fs::read_dir(&d.0).unwrap().count(), 1);
    }
}
