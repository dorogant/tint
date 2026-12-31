//! A new copy put in the old one's place, on stand-in bundles in a throwaway folder,
//! zipped and signed here the way a release is. Each way an archive can be wrong has to
//! leave the installed copy exactly as it was.

use super::*;
use crate::updates::KEY;
use crate::updates::bundle::{Bundle, NAMES, clear_after};
use crate::updates::feed::Web;
use rune_update::trust::{public_key_from_secret, sign_message};
use std::os::unix::fs::PermissionsExt;
use std::process::Command;

/// The private half of a made-up update key.
const SECRET: [u8; 32] = [41; 32];

fn ran(tool: &str, arguments: &[&str]) -> bool {
    Command::new(tool).args(arguments).output().is_ok_and(|done| done.status.success())
}

fn text(path: &Path) -> &str {
    path.to_str().expect("a path of the test's own")
}

/// A stand-in for Tint: a real sealed bundle around a copy of /usr/bin/true.
struct Made {
    id: &'static str,
    version: &'static str,
    /// The least macOS it says it needs.
    system: &'static str,
    /// What tells one from the other.
    note: &'static str,
}

const OLD: Made = Made { id: "com.example.tint", version: "0.4.0", system: "11.0", note: "old" };
const NEW: Made = Made { version: "0.4.1", note: "new", ..OLD };

impl Made {
    fn at(&self, app: &Path) {
        let contents = app.join("Contents");
        for folder in ["MacOS", "Resources"] {
            fs::create_dir_all(contents.join(folder)).unwrap();
        }
        fs::copy("/usr/bin/true", contents.join("MacOS/Tint")).unwrap();
        fs::write(contents.join("Resources/note.txt"), self.note).unwrap();
        let list = [
            ("CFBundleIdentifier", self.id),
            ("CFBundleShortVersionString", self.version),
            ("CFBundleExecutable", "Tint"),
            ("CFBundlePackageType", "APPL"),
            ("LSMinimumSystemVersion", self.system),
        ];
        let list: String = list.iter().map(|(key, value)| format!("<key>{key}</key><string>{value}</string>")).collect();
        fs::write(contents.join("Info.plist"), format!("<plist version=\"1.0\"><dict>{list}</dict></plist>")).unwrap();
        let sealed = ran("/usr/bin/codesign", &["--force", "--sign", "-", "--timestamp=none", text(app)]);
        assert!(sealed, "the stand-in wasn't sealed");
    }

    /// It stands at `app` whole: its version, what is in it, and its seal.
    fn stands_at(&self, app: &Path) -> bool {
        let read = |file: &str| fs::read_to_string(app.join("Contents").join(file)).unwrap_or_default();
        read("Info.plist").contains(&format!("<string>{}</string>", self.version))
            && read("Resources/note.txt") == self.note
            && ran("/usr/bin/codesign", &["--verify", "--strict", text(app)])
    }
}

/// An installed copy, and a folder beside it to make releases in.
struct Bench {
    folder: Folder,
    installed: Bundle,
}

impl Bench {
    fn new(name: &str) -> Bench {
        let folder = Folder::new(name);
        let app = folder.0.join("Applications/Tint.app");
        OLD.at(&app);
        let key = BASE64_STANDARD.encode(public_key_from_secret(&SECRET));
        Bench { installed: Bundle { app, id: OLD.id.into(), running: v(OLD.version), key }, folder }
    }

    /// Zips a bundle after something was done to it, and signs the zip.
    fn release(&self, made: &Made, change: Change) -> (PathBuf, String) {
        let sources = self.folder.0.join("Sources");
        let _ = fs::remove_dir_all(&sources);
        let app = sources.join("Tint.app");
        made.at(&app);
        change(&app);
        let archive = self.folder.0.join("Tint.zip");
        let _ = fs::remove_file(&archive);
        // As `scripts/release-rune.sh` does it.
        assert!(ran("/usr/bin/ditto", &["-c", "-k", "--keepParent", text(&app), text(&archive)]));
        self.sign(archive)
    }

    fn sign(&self, archive: PathBuf) -> (PathBuf, String) {
        let signature = sign_message(&SECRET, &fs::read(&archive).unwrap());
        (archive, signature)
    }

    /// What is in the folder the app is in.
    fn applications(&self) -> Vec<String> {
        let applications = fs::read_dir(self.installed.app.parent().unwrap()).unwrap();
        applications.map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect()
    }

    fn refuses(&self, copy: &Bundle, (archive, signature): (&Path, &str), problem: Problem) {
        assert_eq!(copy.replace(archive, signature), Err(problem));
        let untouched = OLD.stands_at(&self.installed.app) && self.applications() == ["Tint.app"];
        assert!(untouched, "{problem:?} left something changed");
    }
}

/// What is done to a bundle before it is zipped.
type Change = fn(&Path);

fn as_it_is(_: &Path) {}

#[test]
fn an_archive_nobody_signed_with_tint_s_key_changes_nothing() {
    let bench = Bench::new("unsigned");
    let copy = &bench.installed;
    let (archive, signature) = bench.release(&NEW, as_it_is);
    let zip = fs::read(&archive).unwrap();
    // Somebody else's key, another archive's signature, and none at all.
    bench.refuses(copy, (&archive, &sign_message(&[42; 32], &zip)), Problem::BadSignature);
    bench.refuses(copy, (&archive, &sign_message(&SECRET, b"another")), Problem::BadSignature);
    bench.refuses(copy, (&archive, ""), Problem::BadSignature);
    let longer = bench.folder.0.join("longer.zip");
    fs::write(&longer, [&zip[..], b"\0"].concat()).unwrap();
    bench.refuses(copy, (&longer, &signature), Problem::BadSignature);
    // The key built into Tint is a real one, and isn't the test's.
    bench.refuses(&Bundle { key: KEY.into(), ..copy.clone() }, (&archive, &signature), Problem::BadSignature);
    bench.refuses(&Bundle { key: "nonsense".into(), ..copy.clone() }, (&archive, &signature), Problem::Damaged);
}

#[test]
fn a_signed_archive_that_holds_no_newer_tint_changes_nothing() {
    let bench = Bench::new("unfit");
    let releases: [(Made, Change, Problem); 7] = [
        (Made { note: "new", ..OLD }, as_it_is, Problem::NotNewer),
        // An old release can't be published again to go back to it.
        (Made { version: "0.3.9", ..NEW }, as_it_is, Problem::NotNewer),
        (Made { version: "nightly", ..NEW }, as_it_is, Problem::Damaged),
        (Made { id: "com.example.other", ..NEW }, as_it_is, Problem::Damaged),
        (Made { system: "99.0", ..NEW }, as_it_is, Problem::NewerSystem),
        // What macOS wouldn't start.
        (NEW, |app| fs::write(app.join("Contents/Resources/note.txt"), "changed").unwrap(), Problem::Damaged),
        (NEW, |app| fs::remove_file(app.join("Contents/MacOS/Tint")).unwrap(), Problem::Damaged),
    ];
    for (made, change, problem) in releases {
        let (archive, signature) = bench.release(&made, change);
        bench.refuses(&bench.installed, (&archive, &signature), problem);
    }
    // A zip with no app in it, and a file that is no zip.
    let (letter, zip) = (bench.folder.0.join("letter.txt"), bench.folder.0.join("letter.zip"));
    fs::write(&letter, "no app here").unwrap();
    assert!(ran("/usr/bin/ditto", &["-c", "-k", text(&letter), text(&zip)]));
    for archive in [zip, letter] {
        let (archive, signature) = bench.sign(archive);
        bench.refuses(&bench.installed, (&archive, &signature), Problem::Damaged);
    }
}

#[test]
fn a_copy_that_cant_be_replaced_where_it_is_says_so_first() {
    let bench = Bench::new("fixed");
    let (archive, signature) = bench.release(&NEW, as_it_is);
    assert_eq!(bench.installed.preflight(), Ok(()));
    let elsewhere = |app: &Path| Bundle { app: app.to_owned(), ..bench.installed.clone() };
    let translocated = Path::new("/private/var/folders/zz/T/AppTranslocation/0F2C/d/Tint.app");
    assert_eq!(elsewhere(translocated).preflight(), Err(Problem::Translocated));
    assert_eq!(elsewhere(&bench.folder.0.join("Tint")).preflight(), Err(Problem::NotWritable));
    let applications = bench.installed.app.parent().unwrap();
    fs::set_permissions(applications, fs::Permissions::from_mode(0o555)).unwrap();
    assert_eq!(bench.installed.preflight(), Err(Problem::NotWritable));
    bench.refuses(&bench.installed, (&archive, &signature), Problem::NotWritable);
    fs::set_permissions(applications, fs::Permissions::from_mode(0o755)).unwrap();
    // Somebody else's app in a folder that is everybody's.
    fs::set_permissions(&bench.installed.app, fs::Permissions::from_mode(0o555)).unwrap();
    assert_eq!(bench.installed.preflight(), Err(Problem::NotWritable), "it would be fetched and then refused");
    fs::set_permissions(&bench.installed.app, fs::Permissions::from_mode(0o755)).unwrap();
    // The program of a test isn't in a bundle.
    assert!(Bundle::this(v("0.4.0")).is_none());
}

#[test]
fn a_newer_tint_takes_the_old_one_s_place_and_the_old_one_is_kept_until_it_ends() {
    let bench = Bench::new("replaced");
    let (archive, signature) = bench.release(&NEW, as_it_is);
    let staging = bench.installed.replace(&archive, &signature).expect("a good release");
    assert!(NEW.stands_at(&bench.installed.app) && bench.applications() == ["Tint.app"]);
    assert!(OLD.stands_at(&staging.join("Unpacked/Tint.app")));

    // Something that takes its time to end stands in for the old Tint.
    let mut old = Command::new("/bin/sleep").arg("0.6").spawn().unwrap();
    clear_after(old.id(), &staging);
    std::thread::sleep(Duration::from_millis(300));
    assert!(OLD.stands_at(&staging.join("Unpacked/Tint.app")), "it was cleared away while it still ran");
    old.wait().unwrap();
    wait("the old copy cleared away", || !staging.exists());
    assert!(NEW.stands_at(&bench.installed.app));
}

/// The Swift app's copies are given one with its bundle ID, and those of this app one with its own.
#[test]
fn either_of_tint_s_two_names_takes_the_other_s_place_and_no_third_does() {
    let [swift, rune] = NAMES;
    let list = include_str!("../../../../../Support/Info.plist");
    assert!(list.contains(&format!("<string>{swift}</string>")), "it isn't what the Swift app goes by");
    for (running, released, fits) in [(swift, rune, true), (rune, swift, true), (swift, swift, true), (rune, OLD.id, false), (OLD.id, swift, false)] {
        let bench = Bench::new("names");
        let copy = Bundle { id: running.into(), ..bench.installed.clone() };
        let made = Made { id: released, ..NEW };
        let (archive, signature) = bench.release(&made, as_it_is);
        if fits {
            fs::remove_dir_all(copy.replace(&archive, &signature).expect("Tint's own")).unwrap();
            assert!(made.stands_at(&copy.app));
        } else {
            bench.refuses(&copy, (&archive, &signature), Problem::Damaged);
        }
    }
}

/// The whole of it, from GitHub's answer to the new copy in place.
#[test]
fn an_offer_that_is_taken_ends_with_the_new_copy_in_place() {
    let _alone = alone();
    thread_local! {
        static INSTALLED: RefCell<Option<Bundle>> = const { RefCell::new(None) };
    }
    let bench = Bench::new("whole");
    INSTALLED.set(Some(bench.installed.clone()));
    let (archive, signature) = bench.release(&NEW, as_it_is);
    let zip = fs::read(archive).unwrap();
    let github = GitHub::with_a_release(zip.clone(), sign_message(&[42; 32], &zip));
    let install = || Box::new(INSTALLED.take().expect("one run")) as Box<dyn Install>;
    let here = Here { running: "0.4.0", github: github.clone(), install: Some(install), browsed: Mutex::default() };
    let mut run = Run::start(Arc::new(here), &Vault::default(), NOW);
    run.settle();
    run.send(Action::Install);
    assert_eq!(run.settle().last(), Some(&Activity::Idle));
    assert_eq!(run.problem(), "The download doesn't carry Tint's signature, so it wasn't installed.");
    assert!(OLD.stands_at(&bench.installed.app));

    github.answers(move |address| said(200, if address == ZIP[1] { zip.clone() } else { signature.clone().into_bytes() }));
    run.send(Action::Install);
    assert_eq!(run.settle().last(), Some(&Activity::Reopening));
    assert_eq!(run.problem(), "");
    assert!(NEW.stands_at(&bench.installed.app) && bench.applications() == ["Tint.app"]);
    // The old copy goes when this program does.
    assert!(run.updates.quit(&run.state).is_none());
}

#[test]
fn the_key_and_the_signatures_are_the_swift_app_s() {
    let swift = include_str!("../../../../../Sources/Floe/Updates/UpdateInstaller.swift");
    assert!(swift.contains(&format!("static let publicKey = \"{KEY}\"")), "the two apps trust different keys");
    // Made with `scripts/update-signature.swift` and a key thrown away since.
    let key = "2NSQEbuz2fPhr1v2m6A9uuh5zn08aJCGgb0MUizWDiM=";
    let signature = "99VQOnzj3ENOxCRkU+3I7qvAkMMcg+KGqwM+Bu5MU0VCUtKxb8TXG2OsOPSE6KWBxrUb19P0zUCdlor3K57uBg==";
    let bench = Bench::new("script");
    let signed = Bundle { key: key.into(), ..bench.installed.clone() };
    let file = bench.folder.0.join("signed.zip");
    // It proves whose it is, and then that it isn't a zip.
    fs::write(&file, "Tint (made up)").unwrap();
    bench.refuses(&signed, (&file, signature), Problem::Damaged);
    fs::write(&file, "Tint (made up!)").unwrap();
    bench.refuses(&signed, (&file, signature), Problem::BadSignature);
}

/// The release that is out, through all that a copy in use does with it: what it is told, the
/// download, the signature, and an older copy's place. Run it after `scripts/release-rune.sh`. It
/// and its neighbour in `programs` are the only tests that ask anybody outside this computer, and
/// GitHub is all they ask.
#[test]
#[ignore = "downloads the newest release from GitHub"]
fn the_release_that_is_out_takes_an_older_copy_s_place() {
    let folder = Folder::new("released");
    let older = Made { id: crate::ID, version: "0.4.99", note: "older", ..OLD };
    let app = folder.0.join("Applications/Tint Rune.app");
    older.at(&app);
    let copy = Bundle { app, id: older.id.into(), running: v(older.version), key: KEY.into() };

    let feed = Feed::new(&released(), Web::new(&copy.running));
    let release = feed.latest().expect("an answer").expect("a release with a version");
    let files = release.files.expect("its zip and that zip's signature");
    let (archive, signature) = (folder.0.join("Tint.zip"), feed.signature(&files.signature).expect("a signature"));
    feed.download(&files.archive, &archive, &mut |_, _| true).expect("the zip");
    let staging = copy.replace(&archive, &signature).expect("a release this app installs");

    let list = fs::read_to_string(copy.app.join("Contents/Info.plist")).unwrap();
    assert!(list.contains(&format!("<string>{}</string>", release.version)), "it isn't {}", release.version);
    // Copies up to 0.5.5 take no other.
    assert!(list.contains(&format!("<string>{}</string>", crate::ID)), "it has another name");
    assert!(older.stands_at(&staging.join("Unpacked/Tint Rune.app")));
    fs::remove_dir_all(staging).unwrap();
}
