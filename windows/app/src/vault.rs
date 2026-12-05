//! What the app keeps between runs: the Soloist API key and a few settings.
//!
//! On Windows the key is sealed with the signed-in user's own key (DPAPI), so
//! another account on the PC, or a copy of the file taken elsewhere, can't read it.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::journal;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    /// The volume slider, 0…1.
    #[serde(default)]
    pub volume: Option<f64>,
    /// Where the listener said `soloist.exe` is, when it isn't where Tint looks.
    #[serde(default)]
    pub soloist: Option<PathBuf>,
    /// Tint 0.1's choice of background, taken into `visuals` once.
    #[serde(default, skip_serializing)]
    pub chladni: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    #[serde(default)]
    pub visuals: crate::app::VisualPrefs,
    #[serde(default)]
    pub frame: crate::app::FramePrefs,
}

#[derive(Clone)]
pub struct Vault {
    folder: Option<PathBuf>,
}

/// The library's sign-in, sealed like the Soloist key. Its own file, so that a
/// settings file sent along with a log never carries it.
impl tint_web::GrantStore for Vault {
    fn load(&self) -> Option<tint_web::Grant> {
        if let Some(sealed) = self.read("spotify-grant") {
            return serde_json::from_slice(&seal::open(&sealed)?).ok();
        }
        // Tint 0.1 kept the Client ID and the refresh token with its pins.
        #[derive(Deserialize)]
        struct Earlier {
            client_id: String,
            refresh: String,
        }
        let earlier: Earlier = serde_json::from_slice(&seal::open(&self.read("spotify-library")?)?).ok()?;
        Some(tint_web::Grant { client_id: earlier.client_id, refresh_token: earlier.refresh, scope: None })
    }

    fn save(&self, grant: &tint_web::Grant) {
        match serde_json::to_vec(grant).ok().and_then(|bytes| seal::seal(&bytes)) {
            Some(sealed) => {
                self.write("spotify-grant", &sealed);
                self.remove("spotify-library");
            }
            None => journal::note("vault: the library's sign-in could not be sealed"),
        }
    }

    fn clear(&self) {
        self.remove("spotify-grant");
        self.remove("spotify-library");
    }
}

#[cfg(test)]
mod tests {
    use super::Settings;

    #[test]
    fn settings_round_trip_and_start_from_the_macs_defaults() {
        let mut settings: Settings = serde_json::from_str(r#"{"volume":0.6}"#).unwrap();
        assert_eq!(settings.visuals, crate::app::VisualPrefs::default());
        settings.visuals.sensitivity = 2.0;
        let saved = serde_json::to_string(&settings).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&saved).unwrap(), settings);
    }

    #[test]
    fn recents_are_kept_in_a_file_of_their_own() {
        let folder = std::env::temp_dir().join(format!("tint-recents-test-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&folder).unwrap();
        let vault = super::Vault { folder: Some(folder.clone()) };
        assert_eq!(vault.recents(), tint_web::Recents::default());
        let mut recents = tint_web::Recents::default();
        recents.note("p1", 1_700_000_000);
        vault.save_recents(&recents);
        assert_eq!(vault.recents(), recents);
        assert!(folder.join("recents.json").exists());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_grant_from_tint_0_1_is_taken_over_and_forgotten_on_disconnect() {
        use tint_web::GrantStore;
        let folder = std::env::temp_dir().join(format!("tint-grant-test-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&folder).unwrap();
        let vault = super::Vault { folder: Some(folder.clone()) };
        vault.set_api_key(Some("test-soloist"));
        // Sealed, as Tint 0.1 wrote it (with DPAPI on Windows).
        let earlier = super::seal::seal(br#"{"client_id":"test-client","refresh":"test-refresh","pins":[]}"#).unwrap();
        std::fs::write(folder.join("spotify-library"), earlier).unwrap();
        let grant = vault.load().unwrap();
        assert_eq!((grant.client_id.as_str(), grant.refresh_token.as_str()), ("test-client", "test-refresh"));
        GrantStore::save(&vault, &grant);
        assert!(!folder.join("spotify-library").exists());
        assert_eq!(vault.load(), Some(grant));
        GrantStore::clear(&vault);
        assert!(vault.load().is_none());
        assert_eq!(vault.api_key().as_deref(), Some("test-soloist"));
        std::fs::remove_dir_all(folder).unwrap();
    }
}

impl Vault {
    /// `%APPDATA%\Tint`. Elsewhere, a folder that only a developer's runs use.
    pub fn open() -> Vault {
        let folder = if cfg!(windows) {
            std::env::var_os("APPDATA").map(|roaming| PathBuf::from(roaming).join("Tint"))
        } else {
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share/tint-windows-dev"))
        };
        // Before the log is open, which lives in this folder. If it can't be made,
        // the first save says so.
        if let Some(folder) = &folder {
            let _ = fs::create_dir_all(folder);
        }
        Vault { folder }
    }

    /// Where a file of this name is kept, if there is anywhere.
    pub fn path(&self, name: &str) -> Option<PathBuf> {
        Some(self.folder.as_ref()?.join(name))
    }

    pub fn settings(&self) -> Settings {
        self.read("settings.json").and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
    }

    pub fn save(&self, settings: &Settings) {
        if let Ok(bytes) = serde_json::to_vec_pretty(settings) {
            self.write("settings.json", &bytes);
        }
    }

    pub fn api_key(&self) -> Option<String> {
        let sealed = self.read("soloist-api-key")?;
        let key = String::from_utf8(seal::open(&sealed)?).ok()?;
        (!key.trim().is_empty()).then_some(key)
    }

    /// `None` forgets the key.
    pub fn set_api_key(&self, key: Option<&str>) {
        match key.and_then(|key| seal::seal(key.as_bytes())) {
            Some(sealed) => self.write("soloist-api-key", &sealed),
            None => {
                if let Some(folder) = &self.folder {
                    let _ = fs::remove_file(folder.join("soloist-api-key"));
                }
            }
        }
    }

    /// Pinned playlists and hidden artists: this computer's, kept when the
    /// library is disconnected.
    pub fn library_prefs(&self) -> tint_web::LibraryPrefs {
        self.read("library.json").and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
    }

    pub fn save_library_prefs(&self, prefs: &tint_web::LibraryPrefs) {
        if let Ok(bytes) = serde_json::to_vec_pretty(prefs) {
            self.write("library.json", &bytes);
        }
    }

    /// When each playlist was last used, for ordering them by recency. A file
    /// of its own: it changes with every play, and the pins don't.
    pub fn recents(&self) -> tint_web::Recents {
        self.read("recents.json").and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
    }

    pub fn save_recents(&self, recents: &tint_web::Recents) {
        if let Ok(bytes) = serde_json::to_vec(recents) {
            self.write("recents.json", &bytes);
        }
    }

    fn remove(&self, name: &str) {
        if let Some(folder) = &self.folder {
            for file in [folder.join(name), folder.join(format!("{name}.new"))] {
                if let Err(error) = fs::remove_file(&file)
                    && error.kind() != std::io::ErrorKind::NotFound
                {
                    journal::note(&format!("vault: {name} was not removed: {error}"));
                }
            }
        }
    }

    fn read(&self, name: &str) -> Option<Vec<u8>> {
        fs::read(self.folder.as_ref()?.join(name)).ok()
    }

    fn write(&self, name: &str, bytes: &[u8]) {
        let Some(folder) = &self.folder else { return };
        // Written beside and renamed over, so a crash can't leave half a file.
        let (path, fresh) = (folder.join(name), folder.join(format!("{name}.new")));
        let written = seal::create(&fresh, bytes).and_then(|()| fs::rename(&fresh, &path));
        if let Err(error) = written {
            journal::note(&format!("vault: {name} was not saved: {error}"));
        }
    }
}

#[cfg(windows)]
mod seal {
    use std::path::Path;
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };

    pub fn seal(plain: &[u8]) -> Option<Vec<u8>> {
        convert(plain, true)
    }

    pub fn open(sealed: &[u8]) -> Option<Vec<u8>> {
        convert(sealed, false)
    }

    fn convert(bytes: &[u8], sealing: bool) -> Option<Vec<u8>> {
        let input = CRYPT_INTEGER_BLOB { cbData: u32::try_from(bytes.len()).ok()?, pbData: bytes.as_ptr().cast_mut() };
        let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
        // SAFETY: `input` points at `bytes` for the length given and is only read;
        // `output` is filled with a buffer Windows allocates, copied and freed below.
        unsafe {
            let done = if sealing {
                CryptProtectData(&input, null(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut output)
            } else {
                CryptUnprotectData(&input, null_mut(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut output)
            };
            if done == 0 || output.pbData.is_null() {
                return None;
            }
            let result = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
            LocalFree(output.pbData.cast());
            Some(result)
        }
    }

    pub fn create(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        std::fs::write(path, bytes)
    }
}

#[cfg(not(windows))]
mod seal {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    use std::path::Path;

    // A developer's machine only: kept readable to its owner alone, not sealed.
    pub fn seal(plain: &[u8]) -> Option<Vec<u8>> {
        Some(plain.to_vec())
    }

    pub fn open(sealed: &[u8]) -> Option<Vec<u8>> {
        Some(sealed.to_vec())
    }

    pub fn create(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path)?.write_all(bytes)
    }
}
