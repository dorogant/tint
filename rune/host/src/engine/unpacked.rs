//! A Soloist the listener has unpacked. Spotify hands out the one for Windows as a ZIP and names no
//! place for it, so it lies wherever that was extracted: mostly in Downloads, in a folder by the ZIP's name.
//!
//! Anybody's file can lie in Downloads and be called soloist.exe. Tint runs what it finds without a
//! question, so there it takes only one with Spotify's own signature on it.

use std::path::{Path, PathBuf};
use std::time::SystemTime;
use std::{env, fs};

const PROGRAM: &str = "soloist.exe";

/// Every program of that name in `folders`, and in the folders in there that are named after it, two
/// deep: a ZIP is extracted to a folder by its name, and by some programs to one more inside that. The
/// newest is the first, for each works for 90 days and the old ones are left lying.
fn among(folders: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut found: Vec<(SystemTime, PathBuf)> = Vec::new();
    for folder in folders.into_iter().filter(|folder| folder.is_absolute()) {
        let inside = named_after_it(&folder);
        let deeper: Vec<PathBuf> = inside.iter().flat_map(|folder| named_after_it(folder)).collect();
        for program in [folder].into_iter().chain(inside).chain(deeper).map(|folder| folder.join(PROGRAM)) {
            let made = fs::metadata(&program).ok().filter(|file| file.is_file()).and_then(|file| file.modified().ok());
            if let Some(made) = made && !found.iter().any(|(_, known)| *known == program) {
                found.push((made, program));
            }
        }
    }
    found.sort_by_key(|(made, _)| std::cmp::Reverse(*made));
    found.into_iter().map(|(_, program)| program).collect()
}

fn named_after_it(folder: &Path) -> Vec<PathBuf> {
    let after_it = |entry: &fs::DirEntry| entry.file_name().to_string_lossy().to_lowercase().contains("soloist");
    fs::read_dir(folder).into_iter().flatten().flatten().filter(after_it).map(|entry| entry.path()).filter(|path| path.is_dir()).collect()
}

/// The newest of Spotify's on this computer. It reads all of a program to check it, so it is never
/// called on the interface's thread.
#[cfg(windows)]
pub fn soloist() -> Option<PathBuf> {
    use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Profile};
    let beside = env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_owned));
    let own = env::var_os("LOCALAPPDATA").map(|local| PathBuf::from(local).join("Tint"));
    // Where the listener has them: any of these may have been moved, to another disk or into OneDrive.
    let theirs = [FOLDERID_Downloads, FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Profile].iter().filter_map(place);
    let path = env::var_os("PATH").map(|path| env::split_paths(&path).collect::<Vec<_>>()).unwrap_or_default();
    among(beside.into_iter().chain(own).chain(theirs).chain(path)).into_iter().find(|program| by_spotify(program))
}

#[cfg(windows)]
fn place(folder: &windows::core::GUID) -> Option<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    // SAFETY: what it returns is a string of its own that ends in a zero, read before it is given back.
    unsafe {
        let written = SHGetKnownFolderPath(folder, KF_FLAG_DEFAULT, None).ok()?;
        let path = written.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(written.0.cast()));
        path
    }
}

/// Whether Windows finds the program whole, signed with a certificate it trusts, and that is Spotify's.
#[cfg(windows)]
fn by_spotify(program: &Path) -> bool {
    signer(program).as_deref() == Some("Spotify AB")
}

/// Who signed a program, where the signature holds.
#[cfg(windows)]
fn signer(program: &Path) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Security::Cryptography::{CERT_NAME_SIMPLE_DISPLAY_TYPE, CertGetNameStringW};
    use windows_sys::Win32::Security::WinTrust::*;
    let path: Vec<u16> = program.as_os_str().encode_wide().chain([0]).collect();
    let mut file = WINTRUST_FILE_INFO { cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32, pcwszFilePath: path.as_ptr(), ..Default::default() };
    let mut asked = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut file },
        dwStateAction: WTD_STATEACTION_VERIFY,
        ..Default::default()
    };
    let mut way = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: `path`, `file` and `asked` outlive both calls. What the first one keeps is read, each
    // pointer only where it isn't null, before the second gives it back, which is due whatever came of it.
    unsafe {
        let holds = WinVerifyTrust(null_mut(), &mut way, (&raw mut asked).cast()) == 0;
        let mut name = [0_u16; 128];
        let mut length = 0;
        let kept = WTHelperProvDataFromStateData(asked.hWVTStateData);
        if holds && !kept.is_null() {
            let signer = WTHelperGetProvSignerFromChain(kept, 0, 0, 0);
            let certificate = if signer.is_null() { null_mut() } else { WTHelperGetProvCertFromChain(signer, 0) };
            if !certificate.is_null() {
                length = CertGetNameStringW((*certificate).pCert, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, null(), name.as_mut_ptr(), name.len() as u32);
            }
        }
        asked.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(null_mut(), &mut way, (&raw mut asked).cast());
        // The zero at its end is counted.
        (length > 1).then(|| String::from_utf16_lossy(&name[..length as usize - 1]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_soloist_is_found_where_a_zip_was_extracted_and_the_newest_first() {
        let home = env::temp_dir().join(format!("tint-rune-unpacked-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        let put = |place: &str, age: u64| {
            let program = home.join(place);
            fs::create_dir_all(program.parent().unwrap()).unwrap();
            fs::write(&program, "made up").unwrap();
            fs::File::options().write(true).open(&program).unwrap().set_modified(SystemTime::now() - Duration::from_secs(age * 86_400)).unwrap();
            program
        };
        let loose = put("Desktop/soloist.exe", 80);
        let extracted = put("Downloads/soloist_release_windows_x86_64 (1)/soloist.exe", 1);
        let twice = put("Downloads/Soloist/soloist_release_windows_x86_64/soloist.exe", 40);
        // Not looked for in all there is, and a folder by that name is no program.
        put("Downloads/Games/soloist.exe", 0);
        put("Downloads/soloist.exe/read me.txt", 0);
        let folders = || ["Downloads", "Desktop", "Downloads", "Nowhere"].map(|folder| home.join(folder));
        assert_eq!(among(folders()), [extracted, twice, loose]);
        assert_eq!(among([PathBuf::from("Downloads")]), Vec::<PathBuf>::new(), "another folder from wherever Tint was started");
        fs::remove_dir_all(&home).unwrap();
    }

    /// This test's own program is signed by nobody, and Windows' own by someone who isn't Spotify.
    #[cfg(windows)]
    #[test]
    fn only_what_spotify_signed_is_taken() {
        assert_eq!(signer(&env::current_exe().unwrap()), None);
        assert_eq!(signer(Path::new(r"C:\nowhere\soloist.exe")), None);
        let edge = [r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe", r"C:\Windows\explorer.exe"].into_iter().map(Path::new).find_map(signer);
        assert!(edge.as_deref().is_some_and(|name| name.starts_with("Microsoft")), "{edge:?}");
    }

    /// Spotify's own, in the folder `TINT_TEST_SOLOIST` names.
    #[cfg(windows)]
    #[test]
    #[ignore = "wants Spotify's Soloist, which has to be downloaded"]
    fn spotify_s_own_is_taken_until_one_byte_of_it_is_another() {
        let program = PathBuf::from(env::var_os("TINT_TEST_SOLOIST").expect("a folder")).join(PROGRAM);
        assert!(by_spotify(&program), "{:?}", signer(&program));
        let mut bytes = fs::read(&program).unwrap();
        let middle = bytes.len() / 2;
        bytes[middle] ^= 1;
        let changed = env::temp_dir().join(format!("tint-rune-changed-{}.exe", std::process::id()));
        fs::write(&changed, bytes).unwrap();
        let taken = by_spotify(&changed);
        fs::remove_file(&changed).unwrap();
        assert!(!taken);
    }
}
