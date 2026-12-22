//! Keeps what Windows' own compiler makes of the window's shaders, for the next start.
//!
//! Rune brings its shaders compiled. Tint's go through Direct3D's compiler, which takes its
//! time over each, and for as long the window has flat plates where its glass will be. The
//! driver keeps what it makes of a compiled shader by itself, but it has to be given one.
//!
//! On a laptop with Intel's graphics the glass begins 700 ms after the start with these and 1000
//! without, and is whole after 950 and 1310 (three starts each). The first start of a version gains
//! nothing. Home needs 22 files, 171 KB in all, and an evening on every page about fifty.

use std::fs::{self, File};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Once;
use std::time::{Duration, SystemTime};

/// How long one stays that no start has asked for: those of a version that is gone.
const FORGOTTEN: Duration = Duration::from_secs(60 * 24 * 60 * 60);
/// How old a file may be before a start that uses it says so on it.
const FRESH: Duration = Duration::from_secs(24 * 60 * 60);

/// Has Direct3D ask here first. Before anything is drawn: whoever is first is asked from then on.
#[cfg(windows)]
pub fn keep() {
    use rune::gpu::dx12::shader::{self, Dx12WgslCompilerHooks, RootSignatureBindings, ShaderStageKind};
    use rune::gpu::wgsl_hooks::{self, HlslEmitRequest};
    use std::sync::OnceLock;

    static SHELF: OnceLock<Shelf> = OnceLock::new();

    /// What Rune does itself for an app that keeps nothing.
    fn compile(
        source: &str,
        entry: &str,
        stage: ShaderStageKind,
        bindings: &RootSignatureBindings,
        constants: &[(&str, f64)],
    ) -> Result<Vec<u8>, String> {
        rune::gpu::register_wgsl_compiler();
        let translator = wgsl_hooks::get().ok_or("there is nothing to translate a shader with")?;
        let text = (translator.emit_hlsl)(&HlslEmitRequest {
            source,
            entry_point: Some(entry),
            resource_map: &bindings.resource_map,
            sampler_index_buffers: &bindings.sampler_index_buffers,
            immediates_register: bindings.immediates.map(|(space, register, _)| (space, register)),
            special_constants_register: bindings.special_constants,
            constants,
        })?
        .source;
        let profile = match stage {
            ShaderStageKind::Vertex => "vs_5_1",
            ShaderStageKind::Fragment => "ps_5_1",
            ShaderStageKind::Compute => "cs_5_1",
        };
        let make = || shader::compile_hlsl_fxc(&text, entry, profile).map_err(|error| error.to_string());
        match SHELF.get() {
            Some(shelf) => shelf.get(&format!("{profile} {entry}\n{text}"), make),
            None => make(),
        }
    }

    let Some(local) = std::env::var_os("LOCALAPPDATA") else { return };
    SHELF.set(Shelf::new(PathBuf::from(local).join("Tint/Rune/Shaders"))).ok();
    shader::register_wgsl_compiler(Dx12WgslCompilerHooks { compile });
}

/// A file for each shader, which holds the text it was made from too: nothing else could tell
/// that it is still what the compiler would make.
struct Shelf {
    folder: PathBuf,
    swept: Once,
}

impl Shelf {
    fn new(folder: PathBuf) -> Self {
        Self { folder, swept: Once::new() }
    }

    /// What was made of `text` once, or what `make` makes of it now.
    fn get(&self, text: &str, make: impl FnOnce() -> Result<Vec<u8>, String>) -> Result<Vec<u8>, String> {
        let path = self.folder.join(format!("{:016x}", digest(text.as_bytes())));
        if let Some(made) = fs::read(&path).ok().and_then(|file| open(file, text)) {
            still_used(&path);
            return Ok(made);
        }
        let made = make()?;
        // One that can't be kept is made again.
        self.put(&path, text, &made).ok();
        Ok(made)
    }

    /// Written beside and renamed over, as two threads can be at the same one.
    fn put(&self, path: &Path, text: &str, made: &[u8]) -> std::io::Result<()> {
        fs::create_dir_all(&self.folder)?;
        self.swept.call_once(|| sweep(&self.folder));
        let beside = path.with_extension(format!("{:x}", digest(&std::thread::current().id())));
        let length = (text.len() as u64).to_le_bytes();
        fs::write(&beside, [&length[..], text.as_bytes(), &digest(made).to_le_bytes(), made].concat())?;
        fs::rename(&beside, path)
    }
}

/// What a file has for `text`, if it is whole.
fn open(mut file: Vec<u8>, text: &str) -> Option<Vec<u8>> {
    let length = u64::from_le_bytes(*file.first_chunk()?);
    let begins = 8 + text.len();
    if length != text.len() as u64 || file.get(8..begins)? != text.as_bytes() {
        return None;
    }
    let sum = u64::from_le_bytes(*file.get(begins..)?.first_chunk()?);
    let made = file.split_off(begins + 8);
    (digest(&made[..]) == sum).then_some(made)
}

fn digest(of: &(impl Hash + ?Sized)) -> u64 {
    let mut hasher = DefaultHasher::new();
    of.hash(&mut hasher);
    hasher.finish()
}

fn age(path: &Path) -> Option<Duration> {
    SystemTime::now().duration_since(fs::metadata(path).ok()?.modified().ok()?).ok()
}

fn still_used(path: &Path) {
    if age(path).is_some_and(|age| age > FRESH)
        && let Ok(file) = File::options().append(true).open(path)
    {
        file.set_modified(SystemTime::now()).ok();
    }
}

fn sweep(folder: &Path) {
    for file in fs::read_dir(folder).into_iter().flatten().flatten() {
        if age(&file.path()).is_some_and(|age| age > FORGOTTEN) {
            fs::remove_file(file.path()).ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// A folder of its own under the system's for such things, gone with it.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let folder = Self(std::env::temp_dir().join(format!("tint-shaders-{name}-{}", std::process::id())));
            fs::remove_dir_all(&folder.0).ok();
            folder
        }

        fn files(&self) -> Vec<PathBuf> {
            fs::read_dir(&self.0).into_iter().flatten().map(|file| file.unwrap().path()).collect()
        }

        fn dated(&self, path: &Path, days: u64) {
            let then = SystemTime::now() - Duration::from_secs(days * 24 * 60 * 60);
            File::options().append(true).open(path).unwrap().set_modified(then).unwrap();
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).ok();
        }
    }

    #[test]
    fn a_shader_is_compiled_once_and_again_only_when_its_text_changes() {
        let (folder, made) = (Folder::new("once"), Cell::new(0));
        let get = |text: &str| {
            // A shelf of its own each time, as each start has.
            Shelf::new(folder.0.clone()).get(text, || {
                made.set(made.get() + 1);
                Ok(format!("compiled: {text}").into_bytes())
            })
        };
        for (text, times) in [("a", 1), ("a", 1), ("a longer one", 2), ("a", 2), ("a longer one", 2)] {
            assert_eq!(get(text).unwrap(), format!("compiled: {text}").as_bytes());
            assert_eq!(made.get(), times, "after {text}");
        }
        assert_eq!(folder.files().len(), 2, "something is left beside them");
    }

    #[test]
    fn a_file_that_is_not_whole_or_not_of_this_text_is_made_again() {
        let folder = Folder::new("whole");
        let shelf = Shelf::new(folder.0.clone());
        let get = |fresh: &str| shelf.get("text", || Ok(fresh.as_bytes().to_vec())).unwrap();
        assert_eq!(get("first"), b"first");
        let path = folder.files().remove(0);
        let whole = fs::read(&path).unwrap();
        let mut other = whole.clone();
        other[8] = b'n';
        let mut damaged = whole.clone();
        *damaged.last_mut().unwrap() ^= 1;
        let cut = |length: usize| whole[..length].to_vec();
        for broken in [cut(0), cut(5), cut(14), cut(whole.len() - 1), other, damaged] {
            fs::write(&path, &broken).unwrap();
            assert_eq!(get("again"), b"again", "{broken:?} was taken");
            assert_eq!(get("never"), b"again", "it wasn't kept in place of {broken:?}");
        }
    }

    #[test]
    fn a_shader_that_fails_or_cannot_be_kept_is_handed_on_as_it_is() {
        let folder = Folder::new("fails");
        let shelf = Shelf::new(folder.0.clone());
        assert_eq!(shelf.get("text", || Err("line 3".to_owned())), Err("line 3".to_owned()));
        assert!(folder.files().is_empty());
        // A file where the folder would be.
        fs::write(&folder.0, "").unwrap();
        assert_eq!(shelf.get("text", || Ok(vec![1])), Ok(vec![1]));
        fs::remove_file(&folder.0).unwrap();
    }

    #[test]
    fn those_no_start_asks_for_go_after_two_months() {
        let folder = Folder::new("old");
        let shelf = |text: &str| Shelf::new(folder.0.clone()).get(text, || Ok(vec![1])).unwrap();
        let after = |text: &str, before: &[PathBuf]| {
            shelf(text);
            folder.files().into_iter().find(|path| !before.contains(path)).expect("it wasn't kept")
        };
        let used = after("used", &[]);
        let unused = after("unused", std::slice::from_ref(&used));
        for path in [&used, &unused] {
            folder.dated(path, 70);
        }
        shelf("used");
        assert!(age(&used).unwrap() < FRESH, "a start used it and it doesn't say so");
        shelf("one of a new version");
        assert!(used.exists() && !unused.exists());
    }
}
