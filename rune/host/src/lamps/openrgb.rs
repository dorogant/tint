//! A keyboard's lights through OpenRGB, a free program that knows the USB language of many
//! keyboards Windows itself can't light. The listener runs it beside Tint and starts its SDK
//! server, which other programs on this computer hand colours to (`Documentation/OpenRGBSDK.md`
//! in its sources). Nothing leaves the computer.

use std::io::{Error, ErrorKind, Read, Result, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::thread;
use std::time::Duration;

/// Where the server is unless somebody has moved it.
pub const ADDRESS: SocketAddr = SocketAddr::new(std::net::IpAddr::V4(Ipv4Addr::LOCALHOST), 6742);

/// The version of the language spoken here: OpenRGB 0.7's of 2021, which the newer ones still
/// understand. Later ones say more of a device, and nothing that is needed.
const VERSION: u32 = 3;

const REQUEST_COUNT: u32 = 0;
const REQUEST_DEVICE: u32 = 1;
const REQUEST_VERSION: u32 = 40;
const SET_NAME: u32 = 50;
const UPDATE_LEDS: u32 = 1050;
/// The device goes by the colours it is sent, and no longer by an effect of its own.
const SET_CUSTOM_MODE: u32 = 1100;
const UPDATE_MODE: u32 = 1101;

/// A device's `type`, of a keyboard.
const KEYBOARD: u32 = 5;
/// A mode's `color_mode`, where each lamp has a colour of its own.
const PER_LED: u32 = 1;

/// Windows takes two seconds to say that nobody listens at a port.
const TO_CONNECT: Duration = Duration::from_millis(250);
const TO_ANSWER: Duration = Duration::from_millis(1500);

/// What the devices of a computer take at most. A program that isn't OpenRGB may be at the port.
const LARGEST: u32 = 8 << 20;
const MOST: u32 = 256;

/// How a keyboard shone before Tint had it.
#[derive(Clone, Debug, PartialEq)]
struct Before {
    mode: u32,
    /// As the server wrote it, for it to be handed back in the same words.
    written: Vec<u8>,
    /// The lamps' own colours, where the mode goes by them.
    colors: Vec<u32>,
}

#[derive(Debug, PartialEq)]
struct Keyboard {
    device: u32,
    /// Its name and where it is plugged in: its number may be another one's the next time.
    known: [String; 2],
    lamps: u16,
    before: Option<Before>,
}

/// OpenRGB with a keyboard.
pub struct Link {
    server: TcpStream,
    keyboards: Vec<Keyboard>,
}

/// What there is at OpenRGB's port.
pub enum Found {
    Nobody,
    /// It runs, and knows no keyboard.
    NoKeyboard,
    Keyboard(Link),
}

impl Found {
    /// `last` is the connection there was until now, whose keyboards may be among these again. It is kept
    /// until they are: OpenRGB forgets them for as long as it looks through the devices.
    pub fn at(address: SocketAddr, last: &mut Option<Link>) -> Found {
        match Link::open(address, last.as_ref()) {
            Ok(link) if link.keyboards.is_empty() => Found::NoKeyboard,
            Ok(link) => {
                *last = None;
                Found::Keyboard(link)
            }
            Err(_) => Found::Nobody,
        }
    }
}

impl Link {
    fn open(address: SocketAddr, last: Option<&Link>) -> Result<Link> {
        let mut server = TcpStream::connect_timeout(&address, TO_CONNECT)?;
        server.set_read_timeout(Some(TO_ANSWER))?;
        server.set_write_timeout(Some(TO_ANSWER))?;
        server.set_nodelay(true)?;
        let theirs = number(&ask(&mut server, 0, REQUEST_VERSION, &VERSION.to_le_bytes())?)?;
        if theirs < VERSION {
            return Err(strange());
        }
        say(&mut server, 0, SET_NAME, b"Tint\0")?;
        let count = number(&ask(&mut server, 0, REQUEST_COUNT, &[])?)?;
        if count > MOST {
            return Err(strange());
        }
        let mut link = Link { server, keyboards: Vec::new() };
        for device in 0..count {
            let written = ask(&mut link.server, device, REQUEST_DEVICE, &VERSION.to_le_bytes())?;
            link.keyboards.extend(keyboard(device, &written).ok_or_else(strange)?);
        }
        let last = last.map(|last| &last.keyboards[..]).unwrap_or_default();
        for keyboard in &mut link.keyboards {
            // It shines in Tint's own colour by now.
            if let Some(same) = last.iter().find(|last| last.known == keyboard.known) {
                keyboard.before = same.before.clone().or(keyboard.before.take());
            }
            say(&mut link.server, keyboard.device, SET_CUSTOM_MODE, &[])?;
        }
        Ok(link)
    }

    /// Whether the server is there still, with the devices it had. It says so when there are others,
    /// as it does several times while it starts, and nothing else by itself in this version.
    pub fn stands(&self) -> bool {
        let quiet = || -> Result<bool> {
            self.server.set_nonblocking(true)?;
            let heard = (&self.server).read(&mut [0]);
            self.server.set_nonblocking(false)?;
            Ok(matches!(heard, Err(error) if error.kind() == ErrorKind::WouldBlock))
        };
        quiet().unwrap_or(false)
    }

    /// Every lamp of every keyboard in one colour.
    pub fn show(&mut self, color: [u8; 3]) -> Result<()> {
        let color = u32::from_le_bytes([color[0], color[1], color[2], 0]);
        for keyboard in &self.keyboards {
            say(&mut self.server, keyboard.device, UPDATE_LEDS, &lamps(&vec![color; keyboard.lamps.into()]))?;
        }
        Ok(())
    }

    /// Has the keyboards shine as they did before, as far as OpenRGB knew how that was.
    pub fn give_back(mut self) {
        // The numbers may be other devices' by now.
        if !self.stands() {
            return;
        }
        for Keyboard { device, before, .. } in &self.keyboards {
            let Some(Before { mode, written, colors }) = before else { continue };
            let mut told = said(&[&mode.to_le_bytes(), written]);
            let mut sent = say(&mut self.server, *device, UPDATE_MODE, &told);
            if !colors.is_empty() {
                told = lamps(colors);
                sent = sent.and_then(|()| say(&mut self.server, *device, UPDATE_LEDS, &told));
            }
            if sent.is_err() {
                return;
            }
        }
        // It works through what it was sent on a thread of its own, and may drop that with the connection.
        thread::sleep(Duration::from_millis(150));
    }
}

fn strange() -> Error {
    Error::from(ErrorKind::InvalidData)
}

fn number(written: &[u8]) -> Result<u32> {
    Reader(written).long().ok_or_else(strange)
}

/// What a device is told in begins with how long it is, those four bytes counted.
fn said(parts: &[&[u8]]) -> Vec<u8> {
    let length = 4 + parts.iter().map(|part| part.len()).sum::<usize>();
    let mut all = (length as u32).to_le_bytes().to_vec();
    parts.iter().for_each(|part| all.extend_from_slice(part));
    all
}

fn lamps(colors: &[u32]) -> Vec<u8> {
    let written: Vec<u8> = colors.iter().flat_map(|color| color.to_le_bytes()).collect();
    said(&[&(colors.len() as u16).to_le_bytes(), &written])
}

fn say(server: &mut TcpStream, device: u32, what: u32, data: &[u8]) -> Result<()> {
    let mut packet = b"ORGB".to_vec();
    [device, what, data.len() as u32].iter().for_each(|number| packet.extend_from_slice(&number.to_le_bytes()));
    packet.extend_from_slice(data);
    server.write_all(&packet)
}

fn ask(server: &mut TcpStream, device: u32, what: u32, data: &[u8]) -> Result<Vec<u8>> {
    say(server, device, what, data)?;
    // Others come between: that the devices have changed is said without being asked.
    for _ in 0..MOST {
        let mut header = [0; 16];
        server.read_exact(&mut header)?;
        let mut numbers = Reader(&header[4..]);
        let (_, answers, length) = (numbers.long(), numbers.long(), numbers.long().unwrap_or(u32::MAX));
        if header[..4] != *b"ORGB" || length > LARGEST {
            return Err(strange());
        }
        let mut data = vec![0; length as usize];
        server.read_exact(&mut data)?;
        if answers == Some(what) {
            return Ok(data);
        }
    }
    Err(strange())
}

/// What is left of something the server wrote. Nothing is taken from one that is too short.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, length: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        Some(taken)
    }

    fn short(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }

    fn long(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    /// After its own length, which counts the zero at its end.
    fn words(&mut self) -> Option<String> {
        let length = self.short()?;
        let words = self.take(length.into())?;
        Some(String::from_utf8_lossy(words).trim_end_matches('\0').to_owned())
    }

    fn colors(&mut self) -> Option<Vec<u32>> {
        let count = self.short()?;
        (0..count).map(|_| self.long()).collect()
    }
}

/// A device, if it is a keyboard with lamps. No answer where what was written makes no sense.
fn keyboard(device: u32, written: &[u8]) -> Option<Option<Keyboard>> {
    let mut from = Reader(written);
    let (_length, kind) = (from.long()?, from.long()?);
    if kind != KEYBOARD {
        return Some(None);
    }
    let [name, _vendor, _description, _version, _serial, place] =
        [from.words()?, from.words()?, from.words()?, from.words()?, from.words()?, from.words()?];
    let (modes, active) = (from.short()?, from.long()?);
    let mut before = None;
    for mode in 0..modes {
        let start = from.0;
        from.words()?;
        // Its number, what it can do, how fast, how bright, how many colours, which way.
        from.take(11 * 4)?;
        let per_led = from.long()? == PER_LED;
        from.colors()?;
        if u32::from(mode) == active {
            before = Some((per_led, start[..start.len() - from.0.len()].to_vec()));
        }
    }
    for _ in 0..from.short()? {
        from.words()?;
        // What kind of zone, and how many lamps it has and could have.
        from.take(4 * 4)?;
        let map = from.short()?;
        from.take(map.into())?;
    }
    for _ in 0..from.short()? {
        from.words()?;
        from.long()?;
    }
    let colors = from.colors()?;
    let lamps = colors.len() as u16;
    let before = before.map(|(per_led, written)| Before { mode: active, written, colors: if per_led { colors } else { Vec::new() } });
    Some((lamps > 0).then_some(Keyboard { device, known: [name, place], lamps, before }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::mpsc::{self, Receiver};

    fn words(text: &str) -> Vec<u8> {
        [&(text.len() as u16 + 1).to_le_bytes()[..], text.as_bytes(), &[0]].concat()
    }

    fn mode(name: &str, color_mode: u32, colors: &[u32]) -> Vec<u8> {
        let mut mode = words(name);
        mode.extend([7_u32; 11].iter().flat_map(|number| number.to_le_bytes()));
        mode.extend(color_mode.to_le_bytes());
        mode.extend((colors.len() as u16).to_le_bytes());
        mode.extend(colors.iter().flat_map(|color| color.to_le_bytes()));
        mode
    }

    /// A device of three lamps with two modes, the way OpenRGB writes it in version 3.
    fn device(kind: u32, name: &str, active: u32) -> Vec<u8> {
        let mut all = kind.to_le_bytes().to_vec();
        for text in [name, "Dark Project", "A keyboard", "", "", "HID: here"] {
            all.extend(words(text));
        }
        all.extend(2_u16.to_le_bytes());
        all.extend(active.to_le_bytes());
        all.extend(mode("Direct", PER_LED, &[]));
        all.extend(mode("Wave", 2, &[0x11, 0x22]));
        // One zone, with a map of where its lamps are, a row of three.
        all.extend(1_u16.to_le_bytes());
        all.extend(words("Keys"));
        all.extend([2_u32, 3, 3, 3].iter().flat_map(|number| number.to_le_bytes()));
        all.extend(20_u16.to_le_bytes());
        all.extend([1_u32, 3, 0, 1, 2].iter().flat_map(|number| number.to_le_bytes()));
        all.extend(3_u16.to_le_bytes());
        for lamp in ["Q", "W", "E"] {
            all.extend(words(lamp));
            all.extend(0_u32.to_le_bytes());
        }
        all.extend(3_u16.to_le_bytes());
        all.extend([1_u32, 2, 3].iter().flat_map(|color| color.to_le_bytes()));
        said(&[&all])
    }

    /// Stands in for OpenRGB for one connection, and hands on what it was told and gave no answer to.
    fn server(devices: Vec<Vec<u8>>) -> (SocketAddr, Receiver<(u32, u32, Vec<u8>)>) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let (sender, told) = mpsc::channel();
        thread::spawn(move || {
            let (mut client, _) = listener.accept().unwrap();
            let mut header = [0; 16];
            while client.read_exact(&mut header).is_ok() {
                assert_eq!(&header[..4], b"ORGB");
                let mut numbers = Reader(&header[4..]);
                let (device, what, length) = (numbers.long().unwrap(), numbers.long().unwrap(), numbers.long().unwrap());
                let mut data = vec![0; length as usize];
                client.read_exact(&mut data).unwrap();
                let answer = match what {
                    REQUEST_VERSION => 6_u32.to_le_bytes().to_vec(),
                    REQUEST_COUNT => (devices.len() as u32).to_le_bytes().to_vec(),
                    REQUEST_DEVICE => {
                        assert_eq!(data, VERSION.to_le_bytes());
                        // It has just found another device, and says so first.
                        say(&mut client, 0, 100, &[]).unwrap();
                        devices[device as usize].clone()
                    }
                    _ => {
                        sender.send((device, what, data)).unwrap();
                        continue;
                    }
                };
                say(&mut client, device, what, &answer).unwrap();
            }
        });
        (address, told)
    }

    fn next(told: &Receiver<(u32, u32, Vec<u8>)>) -> (u32, u32, Vec<u8>) {
        told.recv_timeout(Duration::from_secs(5)).unwrap()
    }

    #[test]
    fn every_lamp_of_the_keyboard_takes_the_colour_and_gives_it_back() {
        let (address, told) = server(vec![device(6, "A mouse", 0), device(KEYBOARD, "KD3B", 1)]);
        let Found::Keyboard(mut link) = Found::at(address, &mut None) else { panic!("the keyboard wasn't found") };
        assert!(link.stands());
        link.show([0x10, 0x20, 0x30]).unwrap();
        link.give_back();
        assert_eq!(next(&told), (0, SET_NAME, b"Tint\0".to_vec()));
        assert_eq!(next(&told), (1, SET_CUSTOM_MODE, Vec::new()));
        // Red first, and the length of all of it before.
        let lit = [&[18, 0, 0, 0, 3, 0][..], &[0x10, 0x20, 0x30, 0].repeat(3)].concat();
        assert_eq!(next(&told), (1, UPDATE_LEDS, lit));
        assert_eq!(next(&told), (1, UPDATE_MODE, said(&[&1_u32.to_le_bytes(), &mode("Wave", 2, &[0x11, 0x22])])));
        assert!(told.recv_timeout(Duration::from_secs(5)).is_err(), "an effect has no colours of its lamps to go back to");
    }

    #[test]
    fn a_keyboard_that_is_found_again_goes_back_to_what_it_was_at_first() {
        let (address, _told) = server(vec![device(KEYBOARD, "KD3B", 1)]);
        let Found::Keyboard(first) = Found::at(address, &mut None) else { panic!("the keyboard wasn't found") };
        let was = first.keyboards[0].before.clone();
        let mut last = Some(first);
        // OpenRGB looks through its devices again and hasn't come to the keyboard yet. Then it is closed for a moment.
        let (address, _told) = server(vec![device(6, "A mouse", 0)]);
        assert!(matches!(Found::at(address, &mut last), Found::NoKeyboard));
        let nobody = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap().local_addr().unwrap();
        assert!(matches!(Found::at(nobody, &mut last), Found::Nobody));
        let (address, _told) = server(vec![device(KEYBOARD, "Another", 0), device(KEYBOARD, "KD3B", 0)]);
        let Found::Keyboard(again) = Found::at(address, &mut last) else { panic!("the keyboard wasn't found") };
        assert_eq!(again.keyboards[1].before, was);
        assert_eq!(again.keyboards[0].before.as_ref().map(|before| (before.mode, before.colors.len())), Some((0, 3)));
    }

    #[test]
    fn openrgb_without_a_keyboard_is_told_from_no_openrgb() {
        let (address, _told) = server(vec![device(6, "A mouse", 0)]);
        assert!(matches!(Found::at(address, &mut None), Found::NoKeyboard));
        let nobody = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap().local_addr().unwrap();
        assert!(matches!(Found::at(nobody, &mut None), Found::Nobody));
        // Cut short, as by a program that isn't OpenRGB.
        let whole = device(KEYBOARD, "KD3B", 1);
        assert!((0..whole.len()).all(|length| keyboard(0, &whole[..length]).is_none_or(|found| found.is_none())));
    }

    /// With OpenRGB itself, by hand: `cargo test -p tint-rune the_openrgb_that_runs -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs OpenRGB with its server started and a keyboard, which may be one of its debug devices"]
    fn the_openrgb_that_runs_lights_a_keyboard_and_gives_it_back() {
        let Found::Keyboard(mut link) = Found::at(ADDRESS, &mut None) else { panic!("no OpenRGB with a keyboard") };
        println!("{:?}", link.keyboards);
        let was: Vec<_> = link.keyboards.iter().map(|keyboard| keyboard.before.clone()).collect();
        for step in 0..60_u8 {
            link.show([255 - step * 4, 0, step * 4]).unwrap();
            thread::sleep(Duration::from_millis(33));
        }
        assert!(link.stands());
        thread::sleep(Duration::from_millis(500));
        let Found::Keyboard(lit) = Found::at(ADDRESS, &mut None) else { panic!("OpenRGB went away") };
        // The last colour of all, which was 19 of red and 236 of blue.
        assert!(lit.keyboards.iter().all(|keyboard| keyboard.before.as_ref().is_some_and(|now| now.colors.iter().all(|color| *color == 0xec_00_13))));
        link.give_back();
        thread::sleep(Duration::from_millis(500));
        let Found::Keyboard(after) = Found::at(ADDRESS, &mut None) else { panic!("OpenRGB went away") };
        // `SET_CUSTOM_MODE` of the last look is said after the device was read.
        assert_eq!(after.keyboards.iter().map(|keyboard| keyboard.before.as_ref().map(|now| now.mode)).collect::<Vec<_>>(), was.iter().map(|was| was.as_ref().map(|was| was.mode)).collect::<Vec<_>>());
    }
}
