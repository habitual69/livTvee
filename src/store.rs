use crate::models::{AppSettings, JioCredentials};
use directories::ProjectDirs;
use std::fs;
use std::path::PathBuf;
use uuid::Uuid;

pub struct AppStore {
    base_dir: PathBuf,
}

impl AppStore {
    pub fn new() -> Self {
        let base_dir = ProjectDirs::from("dev", "livtvee", "livTvee")
            .map(|dirs| dirs.data_local_dir().to_path_buf())
            .unwrap_or_else(|| PathBuf::from(".livtvee"));
        Self::with_dir(base_dir)
    }

    /// A store rooted at `base_dir` (tests use a temporary folder).
    pub fn with_dir(base_dir: PathBuf) -> Self {
        let _ = fs::create_dir_all(&base_dir);
        Self { base_dir }
    }

    pub fn data_dir(&self) -> &PathBuf {
        &self.base_dir
    }

    fn credentials_path(&self) -> PathBuf {
        self.base_dir.join("credentials.json")
    }

    fn settings_path(&self) -> PathBuf {
        self.base_dir.join("settings.json")
    }

    fn device_id_path(&self) -> PathBuf {
        self.base_dir.join("device_id.txt")
    }

    pub fn get_or_create_device_id(&self) -> String {
        let path = self.device_id_path();
        if let Ok(existing) = fs::read_to_string(&path) {
            let trimmed = existing.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
        let generated: String = Uuid::new_v4()
            .simple()
            .to_string()
            .chars()
            .take(16)
            .collect();
        let _ = fs::write(&path, &generated);
        generated
    }

    pub fn load_credentials(&self) -> JioCredentials {
        let device_id = self.get_or_create_device_id();
        match fs::read_to_string(self.credentials_path()) {
            Ok(raw) => {
                let mut creds: JioCredentials = serde_json::from_str(&raw).unwrap_or_default();
                if creds.device_id.is_empty() {
                    creds.device_id = device_id;
                }
                creds
            }
            Err(_) => JioCredentials {
                device_id,
                ..Default::default()
            },
        }
    }

    pub fn save_credentials(&self, creds: &JioCredentials) -> Result<(), String> {
        let json = serde_json::to_string_pretty(creds).map_err(|e| e.to_string())?;
        write_atomic(&self.credentials_path(), json.as_bytes())
    }

    pub fn clear_credentials(&self) -> Result<(), String> {
        let path = self.credentials_path();
        if path.exists() {
            fs::remove_file(path).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn load_settings(&self) -> AppSettings {
        let path = self.settings_path();
        let Ok(raw) = fs::read_to_string(&path) else {
            return AppSettings::default();
        };
        match serde_json::from_str(&raw) {
            Ok(settings) => settings,
            Err(e) => {
                // Keep the unreadable file instead of letting the next save overwrite the
                // user's favourites, playlists and reminders with defaults.
                let ts = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let backup = path.with_file_name(format!("settings.corrupt-{ts}.json"));
                let _ = fs::copy(&path, &backup);
                tracing::warn!(
                    "settings.json is unreadable ({e}); kept a copy at {}",
                    backup.display()
                );
                AppSettings::default()
            }
        }
    }

    pub fn save_settings(&self, settings: &AppSettings) -> Result<(), String> {
        let json = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
        write_atomic(&self.settings_path(), json.as_bytes())
    }
}

/// Write to a temporary file, then rename it over the target, so a crash or power loss mid-save
/// never leaves a half-written file behind.
fn write_atomic(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        e.to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store(tag: &str) -> (AppStore, PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("livtvee-store-{tag}-{}", Uuid::new_v4().simple()));
        (AppStore::with_dir(dir.clone()), dir)
    }

    #[test]
    fn settings_round_trip_and_overwrite() {
        let (store, dir) = temp_store("roundtrip");
        let mut s = AppSettings {
            favorites: vec!["jio:143".into()],
            ..Default::default()
        };
        store.save_settings(&s).unwrap();
        s.favorites.push("sam:X".into());
        store.save_settings(&s).unwrap(); // replaces an existing file
        assert_eq!(store.load_settings().favorites, vec!["jio:143", "sam:X"]);
        assert!(!dir.join("settings.json.tmp").exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn unreadable_settings_are_kept_not_lost() {
        let (store, dir) = temp_store("corrupt");
        fs::write(dir.join("settings.json"), "{ not json").unwrap();
        let s = store.load_settings();
        assert!(s.favorites.is_empty());
        let kept: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("settings.corrupt-")
            })
            .collect();
        assert_eq!(kept.len(), 1);
        assert_eq!(fs::read_to_string(kept[0].path()).unwrap(), "{ not json");
        let _ = fs::remove_dir_all(dir);
    }
}
