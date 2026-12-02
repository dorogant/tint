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
}

pub struct Vault {
    folder: Option<PathBuf>,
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
