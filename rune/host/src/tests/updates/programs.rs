//! A new Tint.exe put in the old one's place, on made-up programs in a throwaway folder,
//! packed and signed here the way a release is. Each way an archive can be wrong has to leave
//! the old one exactly as it was. All of this runs on the Mac too, but whether a program may be
//! replaced while it runs is Windows' to say, and one of these tests asks it.

use super::*;
use crate::updates::KEY;
use crate::updates::feed::Web;
use crate::updates::program::{NAME, Program, unpacked, version};
use rune_update::trust::{public_key_from_secret, sign_message};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

/// The private half of a made-up update key.
const SECRET: [u8; 32] = [43; 32];

/// The least a program can be: its headers, one part before its resources, and in those the
/// numbers of its version, behind what else is there.
fn made(numbers: [u16; 4], note: &str) -> Vec<u8> {
    let mut program = vec![0; 0x400];
    let mut put = |at: usize, bytes: &[u8]| program[at..at + bytes.len()].copy_from_slice(bytes);
    let half = |number: usize| (number as u16).to_le_bytes();
    let whole = |number: usize| (number as u32).to_le_bytes();
    put(0, b"MZ");
    put(0x3c, &whole(0x80));
    // For a 64-bit PC, with two parts, and 240 bytes of the header whose length isn't fixed.
    put(0x80, b"PE\0\0\x64\x86");
    put(0x86, &half(2));
    put(0x94, &half(0xf0));
    for (at, name, start) in [(0x188, b".text\0\0\0", 0x400), (0x1b0, b".rsrc\0\0\0", 0x600)] {
        put(at, name);
        put(at + 16, &whole(0x200));
        put(at + 20, &whole(start));
    }
    // What looks like a version outside of the resources isn't one.
    program.extend([&fixed([9, 9, 9, 9])[..], note.as_bytes()].concat());
    program.resize(0x600, 0);
    program.extend([&[7; 36][..], &fixed(numbers)].concat());
    program.resize(0x800, 0);
    program
}

fn fixed([major, minor, patch, build]: [u16; 4]) -> Vec<u8> {
    let start = [0xbd, 0x04, 0xef, 0xfe, 0, 0, 1, 0];
    start.into_iter().chain([minor, major, build, patch].into_iter().flat_map(u16::to_le_bytes)).collect()
}

fn old() -> Vec<u8> {
    made([0, 4, 0, 0], "old")
}

fn new() -> Vec<u8> {
    made([0, 4, 1, 0], "new")
}

/// A zip of these files, the way one is written: a header before each, and all of them again
/// in the list at the end. The first is packed and the rest are laid in as they are.
pub fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let (mut body, mut list) = (Vec::new(), Vec::new());
    for (index, (name, file)) in files.iter().enumerate() {
        let (method, packed) = if index == 0 { (8u16, rune_deflate::compress_raw(file, 6)) } else { (0, file.to_vec()) };
        let start = body.len() as u32;
        let about = [&method.to_le_bytes()[..], &[0; 4], &rune_deflate::crc32(file).to_le_bytes()].concat();
        let sizes = [packed.len() as u32, file.len() as u32].map(u32::to_le_bytes).concat();
        let named = (name.len() as u16).to_le_bytes();
        // Five bytes of extras before the file, and three in the list, as the two needn't agree.
        let ahead = &b"PK\x03\x04\x14\0\0\0"[..];
        body.extend([ahead, &about, &sizes, &named, &[5, 0], name.as_bytes(), &[1; 5], &packed].concat());
        let place = [&[0; 8][..], &start.to_le_bytes(), name.as_bytes(), &[1; 3], b"ok"].concat();
        let ahead = &b"PK\x01\x02\x14\0\x14\0\0\0"[..];
        list.extend([ahead, &about, &sizes, &named, &[3, 0, 2, 0], &place].concat());
    }
    let count = (files.len() as u16).to_le_bytes();
    let [length, start] = [list.len(), body.len()].map(|number| (number as u32).to_le_bytes());
    [&body[..], &list, b"PK\x05\x06\0\0\0\0", &count, &count, &length, &start, &[6, 0], b"remark"].concat()
}

/// A copy in a folder of the listener's, and a folder beside it to make releases in.
struct Bench {
    folder: Folder,
    copy: Program,
}

impl Bench {
    fn new(name: &str) -> Bench {
        let folder = Folder::new(name);
        let home = folder.0.join("Музика");
        fs::create_dir(&home).unwrap();
        let exe = home.join("Tint for me.exe");
        fs::write(&exe, old()).unwrap();
        let key = BASE64_STANDARD.encode(public_key_from_secret(&SECRET));
        Bench { copy: Program { exe, running: v("0.4.0"), key, passing: folder.0.join("Temp") }, folder }
    }

    fn release(&self, archive: &[u8]) -> (PathBuf, String) {
        let file = self.folder.0.join("release.zip");
        fs::write(&file, archive).unwrap();
        (file, sign_message(&SECRET, archive))
    }

    /// Every file in the folder the copy is in, by name.
    fn there(&self) -> Vec<String> {
        let folder = fs::read_dir(self.copy.exe.parent().unwrap()).unwrap();
        let mut there: Vec<_> = folder.map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
        there.sort();
        there
    }

    fn refuses(&self, copy: &Program, (archive, signature): (&Path, &str), problem: Problem, what: &str) {
        assert_eq!(copy.replace(archive, signature), Err(problem), "{what}");
        let untouched = fs::read(&self.copy.exe).unwrap() == old() && self.there() == ["Tint for me.exe"];
        assert!(untouched, "{what} left something changed");
    }
}

#[test]
fn a_program_nobody_signed_with_tint_s_key_changes_nothing() {
    let bench = Bench::new("unsigned-program");
    let copy = &bench.copy;
    let archive = zip(&[(NAME, &new())]);
    let (file, signature) = bench.release(&archive);
    let bad = Problem::BadSignature;
    bench.refuses(copy, (&file, &sign_message(&[44; 32], &archive)), bad, "somebody else's key");
    bench.refuses(copy, (&file, &sign_message(&SECRET, b"another")), bad, "another archive's signature");
    bench.refuses(copy, (&file, ""), bad, "no signature");
    // The key built into Tint is a real one, and isn't the test's.
    bench.refuses(&Program { key: KEY.into(), ..copy.clone() }, (&file, &signature), bad, "Tint's own key");
    bench.refuses(&Program { key: "nonsense".into(), ..copy.clone() }, (&file, &signature), Problem::Damaged, "no key");
    fs::write(&file, [&archive[..], b"\0"].concat()).unwrap();
    bench.refuses(copy, (&file, &signature), bad, "an archive that was changed");
    fs::remove_file(&file).unwrap();
    bench.refuses(copy, (&file, &signature), Problem::Damaged, "no archive");
}

#[test]
fn a_signed_archive_without_a_newer_program_changes_nothing() {
    let bench = Bench::new("unfit-program");
    let one = |file: &[u8]| zip(&[(NAME, file)]);
    let changed = |at: usize, to: u8| {
        let mut program = new();
        program[at] = to;
        one(&program)
    };
    let sound = one(&new());
    let mut spoiled = sound.clone();
    // Behind the first header, the name and the extras: in the packed program itself.
    spoiled[30 + NAME.len() + 5 + 20] ^= 0xff;
    let mut odd = sound.clone();
    let list = odd.windows(4).position(|bytes| bytes == b"PK\x01\x02").unwrap();
    odd[list + 10] = 12;
    let archives = [
        (one(&old()), Problem::NotNewer, "the version there is"),
        // An old release can't be published again to go back to it.
        (one(&made([0, 3, 9, 0], "older")), Problem::NotNewer, "an older one"),
        (one(b"no program"), Problem::Damaged, "a file that is no program"),
        (changed(0, b'X'), Problem::Damaged, "a program without its first letters"),
        (changed(0x84, 0x4c), Problem::Damaged, "one for another processor"),
        (changed(0x1b1, b'x'), Problem::Damaged, "one without resources"),
        (changed(0x600 + 36, 0), Problem::Damaged, "one without a version"),
        (one(&new()[..0x700]), Problem::Damaged, "half of one"),
        (zip(&[("tint.exe", &new()), ("Old/Tint.exe", &new()), ("Tint.exe.txt", b"")]), Problem::Damaged, "none of that name"),
        (zip(&[]), Problem::Damaged, "an empty zip"),
        (spoiled, Problem::Damaged, "a program that isn't what was packed"),
        (odd, Problem::Damaged, "one packed in a way nobody here knows"),
        (sound[..sound.len() - 40].to_vec(), Problem::Damaged, "the beginning of a zip"),
        (b"Tint".to_vec(), Problem::Damaged, "a file that is no zip"),
        (Vec::new(), Problem::Damaged, "an empty file"),
    ];
    for (archive, problem, what) in archives {
        let (file, signature) = bench.release(&archive);
        bench.refuses(&bench.copy, (&file, &signature), problem, what);
    }
    // Wherever a zip or a program ends too soon, that is said, and nothing else happens. Only the
    // remark at the end of a zip isn't missed.
    let program = new();
    assert!((0..sound.len() - "remark".len()).all(|end| unpacked(&sound[..end], NAME).is_none()));
    assert!((0..0x600 + 36 + 16).all(|end| version(&program[..end]).is_none()));
    assert_eq!((unpacked(&sound, NAME), version(&program)), (Some(program), Some(v("0.4.1"))));
}

#[test]
fn a_program_that_cant_be_replaced_where_it_is_says_so_first() {
    let bench = Bench::new("fixed-program");
    let (file, signature) = bench.release(&zip(&[(NAME, &new())]));
    assert_eq!((bench.copy.preflight(), bench.there()), (Ok(()), vec!["Tint for me.exe".to_owned()]));
    // The Explorer unpacks what is opened inside a zip into a folder of the system's.
    let passing = Program { passing: bench.copy.exe.parent().unwrap().to_owned(), ..bench.copy.clone() };
    bench.refuses(&passing, (&file, &signature), Problem::Translocated, "one opened inside its zip");
    // It was moved while it ran.
    let moved = Program { exe: bench.folder.0.join("Tint.exe"), ..bench.copy.clone() };
    bench.refuses(&moved, (&file, &signature), Problem::Translocated, "one that isn't there any more");
    // A test's own program is in the folder of what is built, and is where it says it is.
    assert_eq!(Program::this(v("0.4.0")).map(|this| (this.exe.is_file(), this.key)), Some((true, KEY.to_owned())));
}

#[cfg(unix)]
#[test]
fn a_program_in_a_folder_that_isnt_the_listeners_says_so_first() {
    use std::os::unix::fs::PermissionsExt;
    let bench = Bench::new("guarded-program");
    let (file, signature) = bench.release(&zip(&[(NAME, &new())]));
    let folder = bench.copy.exe.parent().unwrap();
    fs::set_permissions(folder, fs::Permissions::from_mode(0o555)).unwrap();
    bench.refuses(&bench.copy, (&file, &signature), Problem::NotWritable, "a folder that is somebody else's");
    fs::set_permissions(folder, fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn a_newer_program_takes_the_old_one_s_name_and_the_next_start_clears_up() {
    let bench = Bench::new("replaced-program");
    // The licences come with it, and stay in the archive.
    let archive = zip(&[("LICENSE", b"free"), (NAME, &new())]);
    let (file, signature) = bench.release(&archive);
    bench.copy.install(&file, &signature).expect("a good release")();
    let (aside, home) = (bench.copy.beside("old"), bench.copy.exe.parent().unwrap());
    let number = std::process::id();
    assert_eq!(bench.there(), ["Tint for me.exe".to_owned(), format!("Tint for me.exe.old-{number}")]);
    assert!(fs::read(&bench.copy.exe).unwrap() == new() && fs::read(&aside).unwrap() == old());

    // This process's own may be in use. Those of others are from copies that have ended, and what
    // the listener named themselves is theirs.
    let theirs = ["Tint for me.exe.old", "Tint for me.exe.old-", "Tint for me.exe.old-2 copy", "Tint.exe.old-7", "notes.txt"];
    for name in theirs.into_iter().chain(["Tint for me.exe.old-7", "Tint for me.exe.new-12345"]) {
        fs::write(home.join(name), name).unwrap();
    }
    assert_eq!(bench.copy.clear(), 0);
    let mut left = theirs.map(str::to_owned).to_vec();
    left.extend(["Tint for me.exe".to_owned(), format!("Tint for me.exe.old-{number}")]);
    left.sort();
    assert_eq!(bench.there(), left);
    // By itself as it starts, and on a thread of its own.
    fs::rename(&aside, home.join("Tint for me.exe.old-7")).unwrap();
    bench.copy.tidy();
    wait("the old copy to go", || !home.join("Tint for me.exe.old-7").exists());
    assert!(fs::read(&bench.copy.exe).unwrap() == new());
}

#[test]
fn whatever_stops_it_halfway_the_old_program_is_back_in_its_place() {
    let bench = Bench::new("stopped-program");
    fs::write(bench.copy.beside("new"), new()).unwrap();
    for stops_at in [0, 1] {
        let step = std::cell::Cell::new(0);
        let done = bench.copy.exchange(|from, to| {
            let now = step.replace(step.get() + 1);
            if now == stops_at { Err(ErrorKind::Other.into()) } else { fs::rename(from, to) }
        });
        assert_eq!(done, Err(Problem::Refused));
        assert!(fs::read(&bench.copy.exe).unwrap() == old() && !bench.copy.beside("old").exists(), "stopped at {stops_at}");
    }
    assert_eq!(bench.copy.exchange(|from, to| fs::rename(from, to)), Ok(()));
    assert!(fs::read(&bench.copy.exe).unwrap() == new());
}

/// A virus scanner read the new file for some seconds, and no file had Tint's name for as long. Whoever closed Tint then
/// had none any more.
#[test]
fn while_the_new_program_is_held_the_old_one_has_its_name() {
    let bench = Bench::new("held-program");
    let [old, new] = ["old", "new"].map(|what| bench.copy.beside(what));
    fs::write(&new, self::new()).unwrap();
    let steps = RefCell::new(Vec::new());
    let done = bench.copy.exchange(|from, to| {
        let held = from == new && steps.borrow().iter().filter(|step| **step == new).count() < 2;
        steps.borrow_mut().push(from.to_owned());
        if held { Err(ErrorKind::PermissionDenied.into()) } else { fs::rename(from, to) }
    });
    assert_eq!(done, Ok(()));
    let exe = &bench.copy.exe;
    assert_eq!(steps.into_inner(), [exe, &new, &old, exe, &new, &old, exe, &new].map(|step| step.to_owned()));
    assert!(fs::read(exe).unwrap() == self::new());
}

/// The same with a file that is truly held: Windows gives it no other name while somebody reads it who doesn't allow that.
/// Whoever opens Tint meanwhile finds the old one.
#[cfg(windows)]
#[test]
fn there_is_a_program_to_open_while_something_reads_the_new_one() {
    use std::os::windows::fs::OpenOptionsExt;
    let bench = Bench::new("read-program");
    let (file, signature) = bench.release(&zip(&[(NAME, &new())]));
    let (exe, fresh) = (bench.copy.exe.clone(), bench.copy.beside("new"));
    // An empty file under that name, so that the reader is never too late. The new program is written into it.
    fs::write(&fresh, "").unwrap();
    // FILE_SHARE_READ and FILE_SHARE_WRITE, and not FILE_SHARE_DELETE, which another name takes.
    let reading = fs::OpenOptions::new().read(true).share_mode(3).open(&fresh).unwrap();
    let reader = std::thread::spawn(move || {
        let (began, mut gone, mut longest) = (Instant::now(), None, Duration::ZERO);
        while began.elapsed() < Duration::from_millis(2500) {
            if exe.exists() {
                gone = None;
            } else {
                longest = longest.max(gone.get_or_insert_with(Instant::now).elapsed());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        drop(reading);
        longest
    });
    bench.copy.install(&file, &signature).expect("a good release")();
    let longest = reader.join().unwrap();
    assert!(longest < Duration::from_secs(1), "nothing to open for {longest:?}");
    assert!(fs::read(&bench.copy.exe).unwrap() == new());
}

/// The whole of it, from GitHub's answer to the new program in place.
#[test]
fn an_offer_that_is_taken_ends_with_the_new_program_in_place() {
    thread_local! {
        static COPY: RefCell<Option<Program>> = const { RefCell::new(None) };
    }
    let _alone = alone();
    let bench = Bench::new("whole-program");
    COPY.set(Some(bench.copy.clone()));
    let archive = zip(&[(NAME, &new()), ("LICENSE", b"free")]);
    let github = GitHub::with_a_release(archive.clone(), sign_message(&[44; 32], &archive));
    let install = || Box::new(COPY.take().expect("one run")) as Box<dyn Install>;
    let here = Here { running: "0.4.0", github: github.clone(), install: Some(install), browsed: Mutex::default() };
    let mut run = Run::start(Arc::new(here), &Vault::default(), NOW);
    run.settle();
    assert_eq!(run.offer(), Some(&offer("0.4.1", true)));
    run.send(Action::Install);
    assert_eq!(run.settle().last(), Some(&Activity::Idle));
    assert_eq!(run.problem(), "The download doesn't carry Tint's signature, so it wasn't installed.");
    assert!(fs::read(&bench.copy.exe).unwrap() == old());

    let signature = sign_message(&SECRET, &archive);
    github.answers(move |address| said(200, if address == ZIP[1] { archive.clone() } else { signature.clone().into_bytes() }));
    run.send(Action::Install);
    assert_eq!((run.settle().last(), run.problem()), (Some(&Activity::Reopening), ""));
    assert!(fs::read(&bench.copy.exe).unwrap() == new());
    assert!(run.updates.quit(&run.state).is_none());
}

/// What the test below hands to the copy of this program it starts.
const HANDED: [&str; 2] = ["TINT_TEST_ARCHIVE", "TINT_TEST_SIGNATURE"];

/// The one thing that is the system's to say: whether a program may be replaced while it runs,
/// and which file it takes itself for afterwards, since that is the one it opens again.
#[test]
fn a_program_that_runs_is_replaced_and_finds_the_new_one_where_it_was() {
    let bench = Bench::new("running-program");
    let (file, signature) = bench.release(&zip(&[(NAME, &new())]));
    // This test program itself, in a folder of its own.
    fs::copy(std::env::current_exe().unwrap(), &bench.copy.exe).unwrap();
    let test = concat!(module_path!(), "::replaces_itself").split_once("::").unwrap().1;
    let mut program = Command::new(&bench.copy.exe);
    program.args(["--exact", test, "--ignored", "--nocapture"]).env(HANDED[0], file).env(HANDED[1], signature);
    let mut program = program.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let mut said = String::new();
    let mut lines = BufReader::new(program.stdout.take().unwrap());
    while !said.contains("replaced") && lines.read_line(&mut said).unwrap() > 0 {}
    assert!(said.contains("replaced"), "{said}");

    // The new one is there, and the old one goes on beside it for as long as it runs.
    assert!(fs::read(&bench.copy.exe).unwrap() == new());
    let aside = bench.there().into_iter().find(|name| name.contains(".old-"));
    assert_eq!(aside, Some(format!("Tint for me.exe.old-{}", program.id())));
    let held = bench.copy.clear();
    assert!(held == 0 || cfg!(windows));
    writeln!(program.stdin.take().unwrap()).unwrap();
    assert!(program.wait().unwrap().success());
    wait("the old copy to go", || bench.copy.clear() == 0);
    assert_eq!(bench.there(), ["Tint for me.exe"]);
}

#[test]
#[ignore = "the test above starts it, in a copy of this program"]
fn replaces_itself() {
    let (Some(archive), Ok(signature)) = (std::env::var_os(HANDED[0]), std::env::var(HANDED[1])) else { return };
    let this = std::env::current_exe().unwrap();
    let key = BASE64_STANDARD.encode(public_key_from_secret(&SECRET));
    let copy = Program { key, passing: "nowhere".into(), ..Program::this(v("0.4.0")).unwrap() };
    copy.install(Path::new(&archive), &signature).unwrap_or_else(|problem| panic!("{problem:?}"))();
    assert_eq!(std::env::current_exe().unwrap(), this);
    assert!(fs::read(&this).unwrap() == new(), "it would open the old copy again");
    println!("replaced");
    std::io::stdin().read_line(&mut String::new()).unwrap();
}

/// The Windows part of the release that is out, on whatever this runs on. As its neighbour in
/// `bundles`, for after `scripts/release-rune.sh`.
#[test]
#[ignore = "downloads the newest release from GitHub"]
fn the_release_that_is_out_takes_an_older_program_s_place() {
    let bench = Bench::new("released-program");
    let copy = Program { key: KEY.into(), ..bench.copy.clone() };
    let feed = Feed::new(&released(), Web::new(&copy.running));
    let release = feed.latest().expect("an answer").expect("a release with a version");
    let files = release.files.expect("this system's zip and that zip's signature");
    // Beside those for this system, whose own name there needn't be the one they are asked for by.
    let theirs = |file: Address| {
        let (folder, name) = file.as_str().rsplit_once('/').unwrap();
        https(&format!("{folder}/Tint-Windows.zip{}", if name.ends_with(".sig") { ".sig" } else { "" }))
    };
    let archive = bench.folder.0.join("release.zip");
    let signature = feed.signature(&theirs(files.signature)).expect("a signature");
    feed.download(&theirs(files.archive), &archive, &mut |_, _| true).expect("the zip");
    copy.replace(&archive, &signature).expect("a release this app installs");
    assert_eq!(version(&fs::read(&copy.exe).unwrap()), Some(release.version));
}
