//! Where soloist is installed and where it keeps its files. The Windows half of
//! `findBinary`, `dataDirectory` and `cacheDirectory` in
//! Sources/Floe/Core/SoloistBackend.swift.
//!
//! Both layouts are compiled on every platform, and the one for this machine is
//! picked at run time, because the Windows build only ever runs on GitHub's
//! machines: the Windows rules have to be testable on a Mac.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Names a `soloist` binary, or the folder it is in. Looked at before every
/// standard place.
pub const PATH_VARIABLE: &str = "TINT_SOLOIST_PATH";

/// The environment variables the lookups read.
#[derive(Clone, Debug, Default)]
pub enum Environment {
    /// This process's own.
    #[default]
    Process,
    /// Only these. Tests use it so a lookup can never reach the real soloist that
    /// is installed on the machine and playing the owner's music.
    Fixed(HashMap<String, OsString>),
}

impl Environment {
    pub fn fixed<K: Into<String>, V: Into<OsString>>(variables: impl IntoIterator<Item = (K, V)>) -> Environment {
        Environment::Fixed(variables.into_iter().map(|(name, value)| (name.into(), value.into())).collect())
    }

    /// An empty value counts as unset, as it does in the Mac app.
    fn get(&self, name: &str) -> Option<OsString> {
        let value = match self {
            Environment::Process => std::env::var_os(name),
            Environment::Fixed(variables) => variables.get(name).cloned(),
        };
        value.filter(|value| !value.is_empty())
    }

    fn path(&self, name: &str) -> Option<PathBuf> {
        self.get(name).map(PathBuf::from)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Layout {
    Windows,
    Unix,
}

impl Layout {
    pub(crate) const HOST: Layout = if cfg!(windows) { Layout::Windows } else { Layout::Unix };

    fn binary_name(self) -> &'static str {
        match self {
            Layout::Windows => "soloist.exe",
            Layout::Unix => "soloist",
        }
    }
}

/// Every place soloist may be, best first: the path the caller named,
/// `TINT_SOLOIST_PATH`, Tint's own copy, then `PATH`. A named path may be the
/// binary or the folder holding it.
pub(crate) fn binary_candidates(layout: Layout, explicit: Option<&Path>, environment: &Environment) -> Vec<PathBuf> {
    let name = layout.binary_name();
    let mut candidates = Vec::new();
    let named = explicit.map(Path::to_path_buf).into_iter().chain(environment.path(PATH_VARIABLE));
    for path in named {
        candidates.push(path.join(name));
        candidates.push(path);
    }
    match layout {
        Layout::Windows => candidates.extend(local_app_data(environment).map(|local| local.join("Tint").join("Soloist").join(name))),
        Layout::Unix => candidates.extend(environment.path("HOME").map(|home| home.join(".local").join("bin").join(name))),
    }
    if let Some(search) = environment.get("PATH") {
        // Split by this machine's rule (`;` on Windows), whatever the layout.
        candidates.extend(std::env::split_paths(&search).filter(|dir| !dir.as_os_str().is_empty()).map(|dir| dir.join(name)));
    }
    candidates
}

/// Soloist's login and settings: `%APPDATA%\Tint\Soloist`. Logging out deletes it.
pub(crate) fn data_directory(layout: Layout, environment: &Environment) -> Option<PathBuf> {
    match layout {
        Layout::Windows => {
            let roaming = environment
                .path("APPDATA")
                .or_else(|| environment.path("USERPROFILE").map(|profile| profile.join("AppData").join("Roaming")))?;
            Some(roaming.join("Tint").join("Soloist"))
        }
        // Not the Mac app's `Application Support/Floe/Soloist`: this crate on a Mac
        // is a test or a developer's run, and must not log the real Tint out.
        Layout::Unix => {
            let data = environment
                .path("XDG_DATA_HOME")
                .or_else(|| environment.path("HOME").map(|home| home.join(".local").join("share")))?;
            Some(data.join("tint").join("soloist"))
        }
    }
}

/// Soloist's downloaded audio: `%LOCALAPPDATA%\Tint\Cache\Soloist`.
pub(crate) fn cache_directory(layout: Layout, environment: &Environment) -> Option<PathBuf> {
    match layout {
        Layout::Windows => Some(local_app_data(environment)?.join("Tint").join("Cache").join("Soloist")),
        Layout::Unix => {
            let cache =
                environment.path("XDG_CACHE_HOME").or_else(|| environment.path("HOME").map(|home| home.join(".cache")))?;
            Some(cache.join("tint").join("soloist"))
        }
    }
}

fn local_app_data(environment: &Environment) -> Option<PathBuf> {
    environment
        .path("LOCALAPPDATA")
        .or_else(|| environment.path("USERPROFILE").map(|profile| profile.join("AppData").join("Local")))
}

/// The first candidate that is there to be run.
pub(crate) fn find_binary(explicit: Option<&Path>, environment: &Environment) -> Option<PathBuf> {
    binary_candidates(Layout::HOST, explicit, environment).into_iter().find(|path| is_executable_file(path))
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else { return false };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        metadata.is_file()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(list: &[&Path]) -> OsString {
        std::env::join_paths(list).unwrap()
    }

    #[test]
    fn windows_looks_in_the_named_path_the_variable_tints_own_copy_then_path() {
        let search = paths(&[Path::new("first"), Path::new("second")]);
        let environment = Environment::fixed([
            (PATH_VARIABLE, OsString::from("from-variable")),
            ("LOCALAPPDATA", OsString::from("local")),
            ("PATH", search),
        ]);
        assert_eq!(
            binary_candidates(Layout::Windows, Some(Path::new("named")), &environment),
            [
                Path::new("named").join("soloist.exe"),
                PathBuf::from("named"),
                Path::new("from-variable").join("soloist.exe"),
                PathBuf::from("from-variable"),
                Path::new("local").join("Tint").join("Soloist").join("soloist.exe"),
                Path::new("first").join("soloist.exe"),
                Path::new("second").join("soloist.exe"),
            ]
        );
    }

    #[test]
    fn windows_folders() {
        let environment = Environment::fixed([("APPDATA", "roaming"), ("LOCALAPPDATA", "local")]);
        assert_eq!(
            data_directory(Layout::Windows, &environment),
            Some(Path::new("roaming").join("Tint").join("Soloist"))
        );
        assert_eq!(
            cache_directory(Layout::Windows, &environment),
            Some(Path::new("local").join("Tint").join("Cache").join("Soloist"))
        );

        let profile_only = Environment::fixed([("USERPROFILE", "profile"), ("APPDATA", "")]);
        assert_eq!(
            data_directory(Layout::Windows, &profile_only),
            Some(Path::new("profile").join("AppData").join("Roaming").join("Tint").join("Soloist")),
            "an empty variable is an unset one"
        );
        assert_eq!(
            cache_directory(Layout::Windows, &profile_only),
            Some(Path::new("profile").join("AppData").join("Local").join("Tint").join("Cache").join("Soloist"))
        );
        assert_eq!(
            binary_candidates(Layout::Windows, None, &profile_only),
            [Path::new("profile").join("AppData").join("Local").join("Tint").join("Soloist").join("soloist.exe")]
        );

        let nothing = Environment::fixed::<&str, &str>([]);
        assert_eq!(data_directory(Layout::Windows, &nothing), None);
        assert_eq!(cache_directory(Layout::Windows, &nothing), None);
        assert!(binary_candidates(Layout::Windows, None, &nothing).is_empty());
    }

    #[test]
    fn unix_keeps_clear_of_the_mac_app() {
        let home = Environment::fixed([("HOME", "home")]);
        assert_eq!(
            data_directory(Layout::Unix, &home),
            Some(Path::new("home").join(".local").join("share").join("tint").join("soloist"))
        );
        assert_eq!(cache_directory(Layout::Unix, &home), Some(Path::new("home").join(".cache").join("tint").join("soloist")));
        assert_eq!(
            binary_candidates(Layout::Unix, None, &home),
            [Path::new("home").join(".local").join("bin").join("soloist")]
        );

        let xdg = Environment::fixed([("HOME", "home"), ("XDG_DATA_HOME", "data"), ("XDG_CACHE_HOME", "cache")]);
        assert_eq!(data_directory(Layout::Unix, &xdg), Some(Path::new("data").join("tint").join("soloist")));
        assert_eq!(cache_directory(Layout::Unix, &xdg), Some(Path::new("cache").join("tint").join("soloist")));
    }

    #[test]
    fn find_binary_takes_the_first_candidate_that_can_run() {
        let dir = std::env::temp_dir().join(format!("tint-soloist-paths-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (named, on_path) = (dir.join("named"), dir.join("on-path"));
        std::fs::create_dir_all(&named).unwrap();
        std::fs::create_dir_all(&on_path).unwrap();
        let name = Layout::HOST.binary_name();
        let environment = Environment::fixed([("PATH", paths(&[&on_path]))]);

        assert_eq!(find_binary(Some(&named), &environment), None, "a folder is not a binary");

        let fallback = on_path.join(name);
        write_executable(&fallback);
        assert_eq!(find_binary(Some(&named), &environment), Some(fallback.clone()));
        assert_eq!(find_binary(Some(&dir.join("missing")), &environment), Some(fallback.clone()));

        let preferred = named.join(name);
        write_executable(&preferred);
        assert_eq!(find_binary(Some(&named), &environment), Some(preferred.clone()), "the named folder comes first");
        assert_eq!(find_binary(Some(&preferred), &environment), Some(preferred.clone()), "the binary can be named itself");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&preferred, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert_eq!(find_binary(Some(&named), &environment), Some(fallback), "a file that can't be run is passed over");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn write_executable(path: &Path) {
        std::fs::write(path, b"").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
}
