//! Where Tint's releases are (`UpdateFeed.swift`): which is the latest, and its files.
//!
//! The answers are GitHub's, about a repository's latest release. Whatever comes over
//! the network is only read as far as such an answer can go, and an address in it is
//! only followed when it is an https one.

use super::{Problem, is_full};
use base64::prelude::{BASE64_STANDARD, Engine};
use serde::{Deserialize, Serialize};
use std::fmt::{self, Display, Formatter};
use std::fs::File;
use std::io::{self, ErrorKind, Read, Write};
use std::path::Path;
use std::time::Duration;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use url::Url;

/// What a release calls the zipped app for this system, and the signature of that zip. The
/// Mac's have no system in their names: copies from before Windows had any look for these.
pub const ARCHIVE: &str = if cfg!(windows) { "Tint-Windows.zip" } else { "Tint.zip" };
pub const SIGNATURE: &str = if cfg!(windows) { "Tint-Windows.zip.sig" } else { "Tint.zip.sig" };

/// An answer about a release is mostly what its author wrote of it.
pub const LONGEST_ANSWER: u64 = 1 << 20;
/// A signature is 88 characters.
pub const LONGEST_SIGNATURE: u64 = 1024;
/// The Swift app's limit too.
pub const LARGEST_ARCHIVE: u64 = 150_000_000;
/// How much of an archive is written at a time.
const PIECE: usize = 64 * 1024;
/// How long a server may say nothing at all before it counts as gone.
const PATIENCE: Duration = Duration::from_secs(30);

/// A dotted version as releases are numbered: "0.4.1", or the tag "v0.4.1".
/// Anything else ("0.5.0-beta", "nightly") is not a version Tint moves to.
///
/// Kept without trailing zeros, so that 0.4 and 0.4.0 are the same version, and a longer
/// one that starts the same is always the newer.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Version(Vec<u32>);

impl Version {
    pub fn parse(text: &str) -> Option<Version> {
        let text = text.trim();
        let mut parts = Vec::new();
        for field in text.strip_prefix(['v', 'V']).unwrap_or(text).split('.') {
            // `u32` would take a sign as well.
            if field.len() > 6 || !field.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            parts.push(field.parse().ok()?);
        }
        if parts.len() > 4 {
            return None;
        }
        while parts.len() > 1 && parts.last() == Some(&0) {
            parts.pop();
        }
        Some(Version(parts))
    }
}

/// At least three numbers, as in Settings › About.
impl Display for Version {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let parts = self.0.iter().chain([&0; 3]).take(self.0.len().max(3));
        f.write_str(&parts.map(u32::to_string).collect::<Vec<_>>().join("."))
    }
}

impl TryFrom<String> for Version {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Version, &'static str> {
        Version::parse(&text).ok_or("not a version")
    }
}

impl From<Version> for String {
    fn from(version: Version) -> String {
        version.to_string()
    }
}

/// An https address, and never another kind: a release can't point a download, or the
/// listener's browser, at a file here or at something anybody on the way could change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Address(String);

impl Address {
    pub fn parse(text: &str) -> Option<Address> {
        let url = Url::parse(text).ok()?;
        (url.scheme() == "https" && url.has_host()).then(|| Address(url.into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Address {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Address, &'static str> {
        Address::parse(&text).ok_or("not an https address")
    }
}

impl From<Address> for String {
    fn from(address: Address) -> String {
        address.0
    }
}

/// The two files it takes to install a release from here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Files {
    pub archive: Address,
    pub signature: Address,
}

/// A published release, as far as updating is concerned.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    pub version: Version,
    /// Its page, for reading what changed and for downloading by hand.
    pub page: Address,
    /// None for one without both: it can only be downloaded by hand.
    pub files: Option<Files>,
}

/// What a server has at an address.
pub struct Reply {
    pub status: u16,
    /// How long the body is, where the server says so.
    pub length: Option<u64>,
    /// The server's name for this body: another body has another.
    pub tag: Option<String>,
    pub body: Box<dyn Read>,
}

/// How a download reaches the network. A test has one that doesn't.
pub trait Transport: Send + Sync {
    fn open(&self, address: &str, accept: &str) -> io::Result<Reply>;
}

/// The network itself.
pub struct Web(ureq::Agent);

impl Web {
    /// GitHub turns away a question from nobody. The version says nothing of the person.
    pub fn new(version: impl Display) -> Web {
        // The system says whom to trust, as for all else Tint asks the network for.
        let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
        let config = ureq::Agent::config_builder()
            .tls_config(tls)
            // Wherever it is sent on to as well: GitHub's files come from another address.
            .https_only(true)
            .http_status_as_error(false)
            // Nothing says that a file may come packed. One that did would come without its length, which
            // the progress is counted by and too large an archive refused by, and a zip is packed already.
            .accept_encoding("")
            .user_agent(format!("Tint/{version}"))
            .timeout_connect(Some(PATIENCE))
            .timeout_recv_response(Some(PATIENCE))
            // No limit for the whole: an archive takes as long as the connection needs.
            .timeout_per_read(Some(PATIENCE));
        Web(config.build().into())
    }
}

impl Transport for Web {
    fn open(&self, address: &str, accept: &str) -> io::Result<Reply> {
        let answer = self.0.get(address).header("Accept", accept).call().map_err(ureq::Error::into_io)?;
        let tag = answer.headers().get("etag").and_then(|tag| tag.to_str().ok()).map(str::to_owned);
        let (status, body) = (answer.status().as_u16(), answer.into_body());
        // A body that ends before its length is an error there, and no short file here.
        Ok(Reply { status, length: body.content_length(), tag, body: Box::new(body.into_reader()) })
    }
}

/// Tint's releases, at the address a build was given.
pub struct Feed {
    address: String,
    transport: Box<dyn Transport>,
}

impl Feed {
    pub fn new(address: &str, transport: impl Transport + 'static) -> Feed {
        Feed { address: address.to_owned(), transport: Box::new(transport) }
    }

    /// The latest release. None when there is none that carries a version.
    pub fn latest(&self) -> Result<Option<Release>, Problem> {
        let reply = self.open(&self.address, "application/vnd.github+json")?;
        match reply.status {
            200 => release(&whole(reply.body, LONGEST_ANSWER)?),
            // A repository with no releases yet.
            404 => Ok(None),
            403 | 429 => Err(Problem::Busy),
            status => Err(refusal(status)),
        }
    }

    /// The signature of a release's archive, as it is written.
    pub fn signature(&self, address: &Address) -> Result<String, Problem> {
        let written = whole(self.file(address)?.body, LONGEST_SIGNATURE)?;
        let signature = String::from_utf8(written).map_err(|_| Problem::BadSignature)?.trim().to_owned();
        // Found out before the archive is fetched, which is the larger of the two.
        let bytes = BASE64_STANDARD.decode(&signature).map_err(|_| Problem::BadSignature)?;
        if bytes.len() == 64 { Ok(signature) } else { Err(Problem::BadSignature) }
    }

    /// Saves a release's archive as a new file.
    pub fn download(&self, address: &Address, file: &Path, heard: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<(), Problem> {
        save(self.file(address)?, file, heard)
    }

    fn file(&self, address: &Address) -> Result<Reply, Problem> {
        let reply = self.open(address.as_str(), "*/*")?;
        if reply.status == 200 { Ok(reply) } else { Err(refusal(reply.status)) }
    }

    fn open(&self, address: &str, accept: &str) -> Result<Reply, Problem> {
        self.transport.open(address, accept).map_err(|_| Problem::Unreachable)
    }
}

/// Saves what a server sends as a new file. `heard` is told how much of it is here after every piece, and
/// of how much where that is known, and ends it by answering false.
pub fn save(Reply { mut body, length, .. }: Reply, file: &Path, heard: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<(), Problem> {
    let mut file = File::create_new(file).map_err(Problem::writing)?;
    let stopped = |error: io::Error| if is_full(&error) { Problem::NoRoom } else { Problem::Stopped };
    let mut piece = vec![0; PIECE];
    let mut here = 0;
    // What is larger is not what was asked for, whether the server says so or just goes on sending.
    while here.max(length.unwrap_or(0)) <= LARGEST_ARCHIVE {
        if !heard(here, length) {
            return Err(Problem::Stopped);
        }
        let read = match body.read(&mut piece) {
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            read => read.map_err(stopped)?,
        };
        if read == 0 {
            return if here > 0 { Ok(()) } else { Err(Problem::Damaged) };
        }
        file.write_all(&piece[..read]).map_err(stopped)?;
        here += read as u64;
    }
    Err(Problem::Damaged)
}

fn refusal(status: u16) -> Problem {
    if status >= 500 { Problem::Unreachable } else { Problem::Unexpected }
}

fn whole(body: impl Read, longest: u64) -> Result<Vec<u8>, Problem> {
    let mut bytes = Vec::new();
    let length = body.take(longest + 1).read_to_end(&mut bytes).map_err(|_| Problem::Unreachable)?;
    if length as u64 <= longest { Ok(bytes) } else { Err(Problem::Unexpected) }
}

/// GitHub's "release" object.
fn release(answer: &[u8]) -> Result<Option<Release>, Problem> {
    #[derive(Deserialize)]
    struct Answer {
        tag_name: String,
        html_url: Address,
        assets: Option<Vec<Asset>>,
    }
    #[derive(Deserialize)]
    struct Asset {
        name: String,
        browser_download_url: String,
    }
    let answer: Answer = serde_json::from_slice(answer).map_err(|_| Problem::Unexpected)?;
    let Some(version) = Version::parse(&answer.tag_name) else { return Ok(None) };
    let assets = answer.assets.unwrap_or_default();
    let at = |name| Address::parse(&assets.iter().find(|asset| asset.name == name)?.browser_download_url);
    let files = at(ARCHIVE).zip(at(SIGNATURE)).map(|(archive, signature)| Files { archive, signature });
    Ok(Some(Release { version, page: answer.html_url, files }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_release_is_asked_for_as_it_is() {
        let web = Web::new(Version::parse("0.5.24").unwrap());
        let packing = crate::tests::packing_of(|address| {
            // The agent every copy uses, let through to a server on this machine.
            let answer = web.0.get(address).config().https_only(false).proxy(None).build().call().unwrap();
            // How far a download has come is told by it, and one too large is refused by it.
            assert_eq!(answer.body().content_length(), Some(2));
        });
        assert_eq!(packing, None);
    }
}
