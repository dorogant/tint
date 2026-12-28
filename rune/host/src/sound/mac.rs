//! Core Audio, as far as Tint needs it: a tap on one process, and an output
//! that plays the sound the tap took (`SoloistAudioTap` and `EqualizerOutput`
//! in the Mac app). The declarations are the system's headers', by hand:
//! CoreAudio/AudioHardware.h, CATapDescription.h and AudioToolbox/AUComponent.h.
//!
//! The two callbacks run on the system's real-time threads. They allocate
//! nothing, wait for nothing and can't panic.

use super::{Desk, Filter, Reader, Refused, Ring, Tap};
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::msg_send;
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString};
use std::any::Any;
use std::ffi::{CStr, c_void};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tint_audio::{Feed, Resampler};

type Object = u32;
type Status = i32;
type Unit = *mut c_void;

#[repr(C)]
struct Address {
    selector: u32,
    scope: u32,
    element: u32,
}

/// `AudioStreamBasicDescription`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Format {
    rate: f64,
    id: u32,
    flags: u32,
    bytes_per_packet: u32,
    frames_per_packet: u32,
    bytes_per_frame: u32,
    channels: u32,
    bits: u32,
    reserved: u32,
}

#[repr(C)]
struct Buffer {
    channels: u32,
    bytes: u32,
    data: *mut c_void,
}

/// `AudioBufferList`: `count` buffers, of which the type names the first.
#[repr(C)]
struct Buffers {
    count: u32,
    first: [Buffer; 1],
}

/// `AudioComponentDescription`.
#[repr(C)]
struct Component {
    kind: u32,
    subtype: u32,
    maker: u32,
    flags: u32,
    mask: u32,
}

type Deliver = unsafe extern "C" fn(Object, *const c_void, *const Buffers, *const c_void, *mut Buffers, *const c_void, *mut c_void) -> Status;
type Render = unsafe extern "C" fn(*mut c_void, *mut u32, *const c_void, u32, u32, *mut Buffers) -> Status;

/// `AURenderCallbackStruct`.
#[repr(C)]
struct RenderCallback {
    render: Render,
    context: *mut c_void,
}

const SYSTEM: Object = 1;
const GLOBAL: u32 = code(b"glob");
const INPUT: u32 = code(b"inpt");
const NONINTERLEAVED: u32 = 1 << 5;
const NATIVE_FLOAT_PACKED: u32 = 1 | 1 << 3;
const LINEAR_PCM: u32 = code(b"lpcm");
/// `CATapMutedWhenTapped`: the process is quiet for as long as the tap is read.
const MUTED_WHEN_TAPPED: isize = 2;
const UNIT_STREAM_FORMAT: u32 = 8;
const UNIT_RENDER_CALLBACK: u32 = 23;
const UNIT_INPUT: u32 = 1;
const SILENCE: u32 = 1 << 4;

const fn code(name: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*name)
}

#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    fn AudioObjectGetPropertyData(object: Object, address: *const Address, qualifier_size: u32, qualifier: *const c_void, size: *mut u32, data: *mut c_void) -> Status;
    fn AudioObjectGetPropertyDataSize(object: Object, address: *const Address, qualifier_size: u32, qualifier: *const c_void, size: *mut u32) -> Status;
    fn AudioHardwareCreateProcessTap(description: *mut AnyObject, tap: *mut Object) -> Status;
    fn AudioHardwareDestroyProcessTap(tap: Object) -> Status;
    fn AudioHardwareCreateAggregateDevice(description: *const c_void, device: *mut Object) -> Status;
    fn AudioHardwareDestroyAggregateDevice(device: Object) -> Status;
    fn AudioDeviceCreateIOProcID(device: Object, deliver: Deliver, context: *mut c_void, id: *mut *mut c_void) -> Status;
    fn AudioDeviceDestroyIOProcID(device: Object, id: *mut c_void) -> Status;
    fn AudioDeviceStart(device: Object, id: *mut c_void) -> Status;
    fn AudioDeviceStop(device: Object, id: *mut c_void) -> Status;
}

#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C" {
    fn AudioComponentFindNext(after: *mut c_void, description: *const Component) -> *mut c_void;
    fn AudioComponentInstanceNew(component: *mut c_void, unit: *mut Unit) -> Status;
    fn AudioComponentInstanceDispose(unit: Unit) -> Status;
    fn AudioUnitSetProperty(unit: Unit, property: u32, scope: u32, element: u32, data: *const c_void, size: u32) -> Status;
    fn AudioUnitInitialize(unit: Unit) -> Status;
    fn AudioUnitUninitialize(unit: Unit) -> Status;
    fn AudioOutputUnitStart(unit: Unit) -> Status;
    fn AudioOutputUnitStop(unit: Unit) -> Status;
}

pub struct Mac;

impl Desk for Mac {
    fn tap(&self, process: u32, feed: &Arc<Feed>, taken: Option<&Arc<Ring>>) -> Result<Box<dyn Tap>, Refused> {
        let object = process_object(process).ok_or(Refused::NotYet)?;
        ProcessTap::new(object, feed.clone(), taken.cloned()).map(|tap| Box::new(tap) as Box<dyn Tap>).ok_or(Refused::Failed)
    }

    fn takes_over(&self) -> bool {
        true
    }

    fn play(&self, sound: Reader, filter: Filter, rate: f64) -> Option<Box<dyn Any>> {
        Speaker::start(sound, filter, rate).map(|speaker| Box::new(speaker) as Box<dyn Any>)
    }

    /// The default output and the rate it runs at.
    fn place(&self) -> u64 {
        let device: Object = read(SYSTEM, code(b"dOut"), GLOBAL).unwrap_or(0);
        let rate: f64 = read(device, code(b"nsrt"), GLOBAL).unwrap_or(0.0);
        u64::from(device) << 32 | rate as u64
    }

    // The sound's thread has no pool of its own, and these looks go on while the music does.
    fn output(&self) -> Option<super::Output> {
        let device: Object = read(SYSTEM, code(b"dOut"), GLOBAL)?;
        autoreleasepool(|_| Some(super::Output { id: text(device, code(b"uid "))?, name: text(device, code(b"lnam"))? }))
    }

    fn web_player(&self) -> Option<u32> {
        autoreleasepool(|_| web_player())
    }

    fn spotify(&self) -> Option<u32> {
        autoreleasepool(|_| spotify(&outputs(|process| process)))
    }
}

// MARK: Reading properties

/// One property of a plain type.
fn read<T: Copy + Default>(object: Object, selector: u32, scope: u32) -> Option<T> {
    ask(object, selector, scope, &[])
}

/// The same with something to go by: a process ID, for the object that stands for it.
fn ask<T: Copy + Default>(object: Object, selector: u32, scope: u32, qualifier: &[u32]) -> Option<T> {
    let (mut value, mut size) = (T::default(), size_of::<T>() as u32);
    let address = Address { selector, scope, element: 0 };
    // SAFETY: the system writes at most `size` bytes into `value`, which is that large and of a plain type.
    let status = unsafe {
        AudioObjectGetPropertyData(object, &address, size_of_val(qualifier) as u32, qualifier.as_ptr().cast(), &mut size, (&raw mut value).cast())
    };
    (status == 0 && size as usize == size_of::<T>()).then_some(value)
}

/// A property that is a string, which the caller is given to keep.
fn text(object: Object, selector: u32) -> Option<String> {
    let address: usize = read(object, selector, GLOBAL)?;
    // SAFETY: a CFString is an NSString, and the reader of such a property owns what it was given.
    let string = unsafe { Retained::from_raw(address as *mut NSString) }?;
    Some(string.to_string())
}

fn processes() -> Vec<Object> {
    let address = Address { selector: code(b"prs#"), scope: GLOBAL, element: 0 };
    let mut size = 0u32;
    // SAFETY: asks only for a size.
    if unsafe { AudioObjectGetPropertyDataSize(SYSTEM, &address, 0, null(), &mut size) } != 0 {
        return Vec::new();
    }
    let mut found = vec![0 as Object; size as usize / size_of::<Object>()];
    // SAFETY: at most `size` bytes are written, which is what the list holds.
    if unsafe { AudioObjectGetPropertyData(SYSTEM, &address, 0, null(), &mut size, found.as_mut_ptr().cast()) } != 0 {
        return Vec::new();
    }
    found.truncate(size as usize / size_of::<Object>());
    found
}

fn process_object(process: u32) -> Option<Object> {
    ask::<Object>(SYSTEM, code(b"id2p"), GLOBAL, &[process]).filter(|object| *object != 0)
}

/// A process that has sound going out.
#[derive(Clone)]
struct Output {
    process: libc::pid_t,
    bundle: String,
    /// The program that answers for it.
    owner: libc::pid_t,
}

/// WebKit's one that plays for the program `host` (`YouTubeAudio.select` in the Mac app).
/// Other programs have helpers of the same name, and Safari's must never be taken for
/// Tint's. With two of Tint's own there is no telling which has the music, and it is
/// better to hear neither.
fn select(outputs: &[Output], host: libc::pid_t) -> Option<u32> {
    let helper = |output: &&Output| matches!(output.bundle.as_str(), "com.apple.WebKit.GPU" | "com.apple.WebKit.WebContent");
    let ours = |output: &&Output| output.process > 0 && output.process != host && output.owner == host;
    let mut owned = outputs.iter().filter(helper).filter(ours);
    let found = owned.next()?;
    if owned.next().is_some() { None } else { u32::try_from(found.process).ok() }
}

/// Spotify's own app, whose helpers are named after it. Soloist is Spotify's as well, and
/// goes by another name.
fn spotify(outputs: &[Output]) -> Option<u32> {
    let app = outputs.iter().find(|output| output.bundle.starts_with("com.spotify.client"))?;
    u32::try_from(app.process).ok()
}

/// Every process with sound going out. `owner` says which program answers for one.
fn outputs(owner: impl Fn(libc::pid_t) -> libc::pid_t) -> Vec<Output> {
    let output = |object| {
        read::<u32>(object, code(b"piro"), GLOBAL).filter(|sounding| *sounding != 0)?;
        let bundle = text(object, code(b"pbid"))?;
        let process = read(object, code(b"ppid"), GLOBAL)?;
        Some(Output { process, bundle, owner: owner(process) })
    };
    processes().into_iter().filter_map(output).collect()
}

/// The process that plays for this window's web view, which WebKit doesn't name. None as
/// well when the system answers for this program with another: started from a terminal,
/// its helpers are the terminal's.
fn web_player() -> Option<u32> {
    type Responsible = unsafe extern "C" fn(libc::pid_t) -> libc::pid_t;
    const NAME: &CStr = c"responsibility_get_pid_responsible_for_pid";
    // SAFETY: only looks a name up.
    let symbol = unsafe { libc::dlsym(libc::RTLD_DEFAULT, NAME.as_ptr()) };
    if symbol.is_null() {
        return None;
    }
    // SAFETY: the function under that name takes a process ID and gives one back.
    let responsible = unsafe { std::mem::transmute::<*mut c_void, Responsible>(symbol) };
    // SAFETY: as above; an ID that names nobody is answered with an error value.
    let owner = |process| unsafe { responsible(process) };
    let host = libc::pid_t::try_from(std::process::id()).ok()?;
    if owner(host) != host {
        return None;
    }
    select(&outputs(owner), host)
}

// MARK: The tap

/// Stereo frames taken in at a time.
const BLOCK: usize = 1024;

/// What the tap's callback works with. Its fields that change are its alone:
/// the system calls it on one thread, one delivery after another.
struct Context {
    feed: Arc<Feed>,
    ring: Option<Arc<Ring>>,
    /// Shared with the tap, which counts by it.
    heard: Arc<AtomicU64>,
    interleaved: bool,
    /// None at 44.1 kHz, the rate the analysis is tuned to.
    resampler: Option<Resampler>,
    block: Box<[f32; BLOCK * 2]>,
}

impl Context {
    fn expect(&self, frames: usize) {
        if let Some(ring) = &self.ring {
            ring.expect(frames);
        }
    }

    /// To the equalizer if it has the sound, and to the analysis, which takes
    /// it as it left the player.
    fn take(&mut self, frames: usize) {
        let sound = &self.block[..(frames * 2).min(BLOCK * 2)];
        if sound.iter().any(|sample| sample.abs() > 1e-5) {
            self.heard.fetch_add(1, Ordering::Relaxed);
        }
        if let Some(ring) = &self.ring {
            ring.write(sound);
        }
        if self.feed.is_enabled() {
            match &mut self.resampler {
                Some(resampler) => resampler.process(sound, |sound| self.feed.capture_interleaved(sound)),
                None => self.feed.capture_interleaved(sound),
            }
        }
    }
}

/// `AudioDeviceIOProc`: one delivery of the process's sound.
unsafe extern "C" fn deliver(_: Object, _: *const c_void, input: *const Buffers, _: *const c_void, _: *mut Buffers, _: *const c_void, context: *mut c_void) -> Status {
    if input.is_null() || context.is_null() {
        return 0;
    }
    // SAFETY: the context outlives the callback (`RETIRED`) and nothing else
    // touches it. The buffers are as many and as long as the system says for
    // the time of this call.
    unsafe {
        let context = &mut *context.cast::<Context>();
        let buffers = std::slice::from_raw_parts((&raw const (*input).first).cast::<Buffer>(), (*input).count as usize);
        let sound = |buffer: &Buffer| {
            if buffer.data.is_null() { &[][..] } else { std::slice::from_raw_parts(buffer.data.cast::<f32>().cast_const(), buffer.bytes as usize / size_of::<f32>()) }
        };
        match buffers {
            [left, right, ..] if !context.interleaved => {
                let (left, right) = (sound(left), sound(right));
                context.expect(left.len().min(right.len()));
                for (left, right) in left.chunks(BLOCK).zip(right.chunks(BLOCK)) {
                    for (slot, (left, right)) in context.block.as_chunks_mut::<2>().0.iter_mut().zip(left.iter().zip(right)) {
                        slot[0] = *left;
                        slot[1] = *right;
                    }
                    context.take(left.len().min(right.len()));
                }
            }
            [first, ..] => {
                let channels = (first.channels as usize).max(1);
                context.expect(sound(first).len() / channels);
                for part in sound(first).chunks(BLOCK * channels) {
                    for (slot, frame) in context.block.as_chunks_mut::<2>().0.iter_mut().zip(part.chunks_exact(channels)) {
                        slot[0] = frame[0];
                        slot[1] = *frame.get(1).unwrap_or(&frame[0]);
                    }
                    context.take(part.len() / channels);
                }
            }
            [] => {}
        }
    }
    0
}

/// Contexts of taps that have ended. The headers don't say that no delivery is
/// under way once a tap was stopped, so each is kept for a while after that.
static RETIRED: Mutex<Vec<(Instant, Box<Context>)>> = Mutex::new(Vec::new());

struct ProcessTap {
    tap: Object,
    device: Object,
    id: *mut c_void,
    rate: f64,
    heard: Arc<AtomicU64>,
    context: *mut Context,
}

impl ProcessTap {
    /// All but started. A tap that nobody reads leaves its process as loud as it was.
    fn new(process: Object, feed: Arc<Feed>, ring: Option<Arc<Ring>>) -> Option<ProcessTap> {
        let tap = make_tap(process, ring.is_some())?;
        // From here on dropping `made` undoes what was done so far.
        let mut made = ProcessTap { tap, device: 0, id: null_mut(), rate: 0.0, heard: Arc::default(), context: null_mut() };
        made.device = make_device(&text(tap, code(b"tuid"))?)?;
        let format: Format = read(made.device, code(b"sfmt"), INPUT).filter(|format: &Format| format.channels > 0)?;
        // Without a rate there is nothing to play the sound back at.
        made.rate = Some(format.rate).filter(|rate| *rate > 0.0)?;
        let rate = made.rate.round() as u32;
        let resampler = if rate == tint_audio::analyzer::SAMPLE_RATE { None } else { Some(Resampler::new(rate)?) };
        made.context = Box::into_raw(Box::new(Context {
            feed,
            ring,
            heard: made.heard.clone(),
            interleaved: format.flags & NONINTERLEAVED == 0,
            resampler,
            block: Box::new([0.0; BLOCK * 2]),
        }));
        // SAFETY: the device is ours, the callback has the type the header gives, and the context lives until long after it was stopped.
        let ready = unsafe { AudioDeviceCreateIOProcID(made.device, deliver, made.context.cast(), &mut made.id) == 0 && !made.id.is_null() };
        ready.then_some(made)
    }
}

impl Tap for ProcessTap {
    fn start(&mut self) -> bool {
        // SAFETY: the device and its callback are this tap's own, and are there until it is dropped.
        unsafe { AudioDeviceStart(self.device, self.id) == 0 }
    }

    fn rate(&self) -> f64 {
        self.rate
    }

    fn heard(&self) -> u64 {
        self.heard.load(Ordering::Relaxed)
    }
}

impl Drop for ProcessTap {
    fn drop(&mut self) {
        // SAFETY: each is undone once, in the order the headers ask for.
        unsafe {
            if !self.id.is_null() {
                AudioDeviceStop(self.device, self.id);
                AudioDeviceDestroyIOProcID(self.device, self.id);
            }
            if self.device != 0 {
                AudioHardwareDestroyAggregateDevice(self.device);
            }
            AudioHardwareDestroyProcessTap(self.tap);
            if !self.context.is_null() {
                let mut retired = RETIRED.lock().unwrap_or_else(PoisonError::into_inner);
                retired.retain(|(since, _)| since.elapsed() < Duration::from_secs(5));
                retired.push((Instant::now(), Box::from_raw(self.context)));
            }
        }
    }
}

/// A `CATapDescription`: a private tap on what `process` plays, mixed down to stereo.
fn describe_tap(process: Object, quiet: bool) -> Option<Retained<AnyObject>> {
    let class = AnyClass::get(c"CATapDescription")?;
    let processes = NSArray::from_retained_slice(&[NSNumber::new_u32(process)]);
    // SAFETY: the selectors and their types are CATapDescription.h's.
    unsafe {
        let description: *mut AnyObject = msg_send![class, alloc];
        let description: *mut AnyObject = msg_send![description, initStereoMixdownOfProcesses: &*processes];
        let description = Retained::from_raw(description)?;
        let _: () = msg_send![&description, setMuteBehavior: if quiet { MUTED_WHEN_TAPPED } else { 0 }];
        let _: () = msg_send![&description, setPrivate: Bool::YES];
        let _: () = msg_send![&description, setName: &*NSString::from_str("Tint")];
        Some(description)
    }
}

fn make_tap(process: Object, quiet: bool) -> Option<Object> {
    let description = describe_tap(process, quiet)?;
    let mut tap = 0;
    // SAFETY: the description outlives the call.
    let status = unsafe { AudioHardwareCreateProcessTap(Retained::as_ptr(&description).cast_mut(), &mut tap) };
    (status == 0 && tap != 0).then_some(tap)
}

/// A device of this program's own with nothing in it but the tap: a tap is read through one.
fn describe_device(tap: &str) -> Retained<NSDictionary<NSString, AnyObject>> {
    let (yes, no) = (NSNumber::new_bool(true), NSNumber::new_bool(false));
    let text = NSString::from_str;
    let part = NSDictionary::<NSString, AnyObject>::from_slices(&[&*text("uid"), &*text("drift")], &[text(tap).as_ref(), yes.as_ref()]);
    let taps = NSArray::from_retained_slice(&[part]);
    // Names go by the program's process: two copies of Tint may both listen.
    let name = format!("com.antonchurchyn.floe.rune.tap.{}.{tap}", std::process::id());
    NSDictionary::from_slices(
        &[&*text("name"), &*text("uid"), &*text("private"), &*text("stacked"), &*text("tapautostart"), &*text("taps")],
        &[text("Tint").as_ref(), text(&name).as_ref(), yes.as_ref(), no.as_ref(), yes.as_ref(), taps.as_ref()],
    )
}

fn make_device(tap: &str) -> Option<Object> {
    let description = describe_device(tap);
    let mut device = 0;
    // SAFETY: an NSDictionary is a CFDictionary, and it outlives the call.
    let status = unsafe { AudioHardwareCreateAggregateDevice(Retained::as_ptr(&description).cast(), &mut device) };
    (status == 0 && device != 0).then_some(device)
}

// MARK: The output

/// The default output, playing what the tap took through the equalizer. It
/// moves with the default output by itself, and converts to its rate.
struct Speaker {
    unit: Unit,
    /// What the callback works with, for it alone while the unit exists.
    sound: *mut (Reader, Filter),
}

/// `AURenderCallback`: the output asks for its next frames.
unsafe extern "C" fn render(context: *mut c_void, flags: *mut u32, _: *const c_void, _: u32, frames: u32, output: *mut Buffers) -> Status {
    if context.is_null() || output.is_null() {
        return 0;
    }
    // SAFETY: the context is freed only after the unit was disposed of, which
    // waits for this. The one buffer is interleaved stereo, as was asked for.
    unsafe {
        let (reader, filter) = &mut *context.cast::<(Reader, Filter)>();
        let buffer = &(*output).first[0];
        if (*output).count == 0 || buffer.data.is_null() {
            return 0;
        }
        let samples = (frames as usize * 2).min(buffer.bytes as usize / size_of::<f32>());
        let sound = std::slice::from_raw_parts_mut(buffer.data.cast::<f32>(), samples);
        if reader.read(sound) {
            filter.process(sound);
        } else {
            filter.rest();
            if !flags.is_null() {
                *flags |= SILENCE;
            }
        }
    }
    0
}

impl Speaker {
    fn start(reader: Reader, filter: Filter, rate: f64) -> Option<Speaker> {
        let wanted = Component { kind: code(b"auou"), subtype: code(b"def "), maker: code(b"appl"), flags: 0, mask: 0 };
        let format = Format { rate, id: LINEAR_PCM, flags: NATIVE_FLOAT_PACKED, bytes_per_packet: 8, frames_per_packet: 1, bytes_per_frame: 8, channels: 2, bits: 32, reserved: 0 };
        let mut unit: Unit = null_mut();
        // SAFETY: only finds the system's output and makes one.
        let made = unsafe {
            let component = AudioComponentFindNext(null_mut(), &wanted);
            !component.is_null() && AudioComponentInstanceNew(component, &mut unit) == 0 && !unit.is_null()
        };
        if !made {
            return None;
        }
        // From here on dropping it undoes what was done so far.
        let speaker = Speaker { unit, sound: Box::into_raw(Box::new((reader, filter))) };
        let callback = RenderCallback { render, context: speaker.sound.cast() };
        // SAFETY: each property is given the type its header names, and the context outlives the unit.
        let started = unsafe {
            AudioUnitSetProperty(unit, UNIT_STREAM_FORMAT, UNIT_INPUT, 0, (&raw const format).cast(), size_of::<Format>() as u32) == 0
                && AudioUnitSetProperty(unit, UNIT_RENDER_CALLBACK, UNIT_INPUT, 0, (&raw const callback).cast(), size_of::<RenderCallback>() as u32) == 0
                && AudioUnitInitialize(unit) == 0
                && AudioOutputUnitStart(unit) == 0
        };
        started.then_some(speaker)
    }
}

impl Drop for Speaker {
    fn drop(&mut self) {
        // SAFETY: undone once. No callback runs after the unit is gone, so what it worked with can go too.
        unsafe {
            AudioOutputUnitStop(self.unit);
            AudioUnitUninitialize(self.unit);
            AudioComponentInstanceDispose(self.unit);
            drop(Box::from_raw(self.sound));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::offset_of;

    /// The sizes and places a C program prints for the same types from the
    /// system's headers (macOS 27 SDK). Nothing here touches a device.
    #[test]
    fn the_types_are_laid_out_as_the_headers_have_them() {
        assert_eq!((size_of::<Address>(), size_of::<Format>(), size_of::<Buffer>()), (12, 40, 16));
        assert_eq!((size_of::<Buffers>(), size_of::<Component>(), size_of::<RenderCallback>()), (24, 20, 16));
        assert_eq!((offset_of!(Format, id), offset_of!(Format, bits)), (8, 32));
        assert_eq!((offset_of!(Buffers, first), offset_of!(Buffer, data), offset_of!(RenderCallback, context)), (8, 8, 8));
        assert_eq!((code(b"id2p"), code(b"tuid"), code(b"def ")), (1_768_174_192, 1_953_851_748, 1_684_366_880));
    }

    #[test]
    fn only_a_helper_of_this_programs_own_is_taken_and_only_a_single_one() {
        let output = |process, bundle: &str, owner| Output { process, bundle: bundle.into(), owner };
        let ours = || output(501, "com.apple.WebKit.GPU", 42);
        let safari = || output(502, "com.apple.WebKit.GPU", 70);
        let other = output(503, "com.apple.WebKit.WebContent", 42);
        // What Tint itself plays, and Spotify's player that it runs.
        let itself = || output(42, "com.apple.WebKit.GPU", 42);
        let soloist = || output(504, "soloist", 42);
        assert_eq!(select(&[safari(), itself(), soloist()], 42), None);
        assert_eq!(select(&[ours(), safari(), itself(), soloist()], 42), Some(501));
        assert_eq!(select(&[ours(), other], 42), None);
        assert_eq!(select(&[], 42), None);
    }

    #[test]
    fn spotifys_app_is_known_by_its_name_and_never_taken_for_soloist() {
        let output = |process, bundle: &str| Output { process, bundle: bundle.into(), owner: process };
        let others = || vec![output(501, "com.apple.WebKit.GPU"), output(504, "soloist"), output(505, "com.spotify.soloist"), output(506, "")];
        assert_eq!(spotify(&others()), None);
        for app in ["com.spotify.client", "com.spotify.client.helper"] {
            assert_eq!(spotify(&[others(), vec![output(600, app)]].concat()), Some(600));
        }
    }

    /// What the system is asked for, read back from the descriptions. They are
    /// plain objects: no tap and no device is made of them here.
    #[test]
    fn a_tap_and_its_device_are_described_as_the_system_wants_them() {
        for (quiet, behaviour) in [(false, 0isize), (true, 2)] {
            let tap = describe_tap(77, quiet).expect("the system has process taps");
            // SAFETY: the getters of the same header.
            let (private, muted, exclusive, name, processes): (Bool, isize, Bool, Retained<NSString>, Retained<NSArray<NSNumber>>) =
                unsafe { (msg_send![&tap, isPrivate], msg_send![&tap, isMuted], msg_send![&tap, isExclusive], msg_send![&tap, name], msg_send![&tap, processes]) };
            assert_eq!((private.as_bool(), muted, exclusive.as_bool()), (true, behaviour, false));
            assert_eq!((name.to_string(), processes.len(), processes.objectAtIndex(0).as_u32()), ("Tint".into(), 1, 77));
        }
        let device = describe_device("made-up-tap");
        // SAFETY: every object has a description.
        let said: Retained<NSString> = unsafe { msg_send![&device, description] };
        let said = said.to_string();
        for part in ["private", "stacked", "tapautostart", "taps", "made-up-tap", "drift"] {
            assert!(said.contains(part), "{part} is missing from {said}");
        }
        assert_eq!(device.len(), 6);
    }

    /// Both shapes a delivery comes in, handed over as the system would.
    #[test]
    fn a_delivery_reaches_the_ring_and_the_analysis_whole() {
        for interleaved in [true, false] {
            let (feed, ring) = (Arc::new(Feed::new()), Ring::new());
            feed.set_enabled(true);
            let (mut left, mut right) = ([0.0; 2048], [0.0; 2048]);
            feed.read_latest(&mut left, &mut right);
            let mut reader = ring.reader();
            let mut context = Context {
                feed: feed.clone(),
                ring: Some(ring),
                heard: Arc::default(),
                interleaved,
                resampler: None,
                block: Box::new([0.0; BLOCK * 2]),
            };
            // Longer than a block, so it goes in pieces.
            let frames = BLOCK + 300;
            let ramp = |sign: f32| (1..=frames).map(move |frame| frame as f32 * 1e-4 * sign);
            let (mut lefts, mut rights): (Vec<f32>, Vec<f32>) = (ramp(1.0).collect(), ramp(-1.0).collect());
            let mut both: Vec<f32> = ramp(1.0).zip(ramp(-1.0)).flat_map(|(left, right)| [left, right]).collect();
            let bytes = |sound: &mut [f32]| (size_of_val(sound) as u32, sound.as_mut_ptr().cast::<c_void>());
            #[repr(C)]
            struct Two {
                count: u32,
                buffers: [Buffer; 2],
            }
            let input = if interleaved {
                let (size, data) = bytes(&mut both);
                Two { count: 1, buffers: [Buffer { channels: 2, bytes: size, data }, Buffer { channels: 0, bytes: 0, data: null_mut() }] }
            } else {
                let ((size, data), (_, other)) = (bytes(&mut lefts), bytes(&mut rights));
                Two { count: 2, buffers: [Buffer { channels: 1, bytes: size, data }, Buffer { channels: 1, bytes: size, data: other }] }
            };
            for _ in 0..2 {
                // SAFETY: the list and its sound live through the call.
                unsafe { deliver(0, null(), (&raw const input).cast(), null(), null_mut(), null(), (&raw mut context).cast()) };
            }
            assert_eq!(context.heard.load(Ordering::Relaxed), 4);
            let (read, _) = feed.read_latest(&mut left, &mut right);
            assert_eq!(read, 2048);
            assert!(left.iter().zip(&right).all(|(left, right)| *left == -*right && *left != 0.0));
            assert_eq!(left[2047], frames as f32 * 1e-4);
            let mut sound = [0.0; 1024];
            assert!(reader.read(&mut sound));
            assert_eq!(sound[..4], [1e-4, -1e-4, 2e-4, -2e-4]);
        }
    }

    /// Eight of the output's turns to a delivery, and every other one of those a turn late.
    #[test]
    fn deliveries_of_many_blocks_play_without_a_gap() {
        let ring = Ring::new();
        let mut reader = ring.reader();
        let mut context =
            Context { feed: Arc::new(Feed::new()), ring: Some(ring), heard: Arc::default(), interleaved: true, resampler: None, block: Box::new([0.0; BLOCK * 2]) };
        let (mut written, mut next) = (1, 1);
        for turn in 0..320 {
            if matches!(turn % 16, 0 | 9) {
                let mut frames: Vec<f32> = (written..written + 4 * BLOCK).flat_map(|frame| [frame as f32; 2]).collect();
                written += 4 * BLOCK;
                let input = Buffers { count: 1, first: [Buffer { channels: 2, bytes: size_of_val(&frames[..]) as u32, data: frames.as_mut_ptr().cast() }] };
                // SAFETY: the list and its sound live through the call.
                unsafe { deliver(0, null(), &input, null(), null_mut(), null(), (&raw mut context).cast()) };
            }
            let mut sound = [0.0; 1024];
            if reader.read(&mut sound) || next > 1 {
                let heard: Vec<usize> = sound.as_chunks::<2>().0.iter().map(|frame| frame[0] as usize).collect();
                assert_eq!(heard, (next..next + 512).collect::<Vec<_>>(), "turn {turn}");
                next += 512;
            }
        }
        assert!(next > 100_000);
    }
}
