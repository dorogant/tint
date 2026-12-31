//! Whether a program is Spotify's own. Tint runs what it has downloaded without a question, so that has to carry
//! Spotify's signature and be as it was when it was signed, and the system is asked for both.

use std::path::Path;

/// Whether macOS finds the program whole, signed with a certificate of Apple's, and that is Spotify's team there.
#[cfg(target_os = "macos")]
pub fn by_spotify(program: &Path) -> bool {
    use std::process::{Command, Stdio};
    let theirs = r#"=anchor apple generic and certificate leaf[subject.OU] = "2FNC3A47ZF""#;
    let mut codesign = Command::new("/usr/bin/codesign");
    let asked = codesign.args(["--verify", "--strict", "-R", theirs]).arg(program).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    asked.status().is_ok_and(|status| status.success())
}

/// Whether Windows finds the program whole, signed with a certificate it trusts, and that is Spotify's.
#[cfg(windows)]
pub fn by_spotify(program: &Path) -> bool {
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
    use std::{env, fs};

    /// Apple's own is signed, by somebody who isn't Spotify, and this test's own program by nobody in particular.
    #[cfg(target_os = "macos")]
    #[test]
    fn only_what_spotify_signed_is_taken() {
        for other in [Path::new("/bin/ls"), Path::new("/nowhere/soloist"), &env::current_exe().unwrap()] {
            assert!(!by_spotify(other), "{}", other.display());
        }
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

    /// Spotify's own, the program `TINT_TEST_SOLOIST` names.
    #[test]
    #[ignore = "wants Spotify's Soloist, which has to be downloaded"]
    fn spotify_s_own_is_taken_until_one_byte_of_it_is_another() {
        let program = std::path::PathBuf::from(env::var_os("TINT_TEST_SOLOIST").expect("a program"));
        assert!(by_spotify(&program));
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
