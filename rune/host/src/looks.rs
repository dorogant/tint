//! What looks that pick themselves (`tint_ui::looks`) need from outside the window: what
//! Spotify calls the music of a song's artists, and two files. One keeps the looks the
//! listener chose for songs, the other the genres of the artists heard so far.
//!
//! Spotify is asked on a thread of its own, about one artist a song at the most, and
//! about an artist it has answered for again only after weeks (`ArtistGenres`). A song
//! that is only skipped through isn't asked about at all.

use crate::vault::Vault;
use rune::Waker;
use std::fs;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;
use tint_ui::app::State;
use tint_ui::looks::Question;
use tint_web::uri::{self, Kind};
use tint_web::{ApiError, ArtistGenres, Client};

const CHOICES: &str = "looks.json";
const GENRES: &str = "genres.json";

/// How long a song has to be on before Spotify is asked about its artist.
const STAYS: Duration = Duration::from_millis(900);
/// The choices are written this long after the last one: a slider makes one every frame.
const KEEP_AFTER: f64 = 0.8;

struct Job {
    question: Question,
    client: Client,
}

struct Answer {
    song: String,
    genres: Vec<String>,
}

pub struct Looks {
    vault: Vault,
    /// The thread that asks, started by the first question. It ends with this.
    desk: Option<(Sender<Job>, Receiver<Answer>)>,
    keep_at: Option<f64>,
}

/// Takes up the choices of earlier runs.
pub fn restore(vault: &Vault, state: &mut State) {
    if let Some(kept) = vault.load(CHOICES) {
        state.looks.restore(kept);
    }
}

impl Looks {
    pub fn new(vault: Vault) -> Looks {
        Looks { vault, desk: None, keep_at: None }
    }

    /// Looks up what the interface asks for, through the account that is signed in. With
    /// none there is nobody to ask, and the song is listened to without waiting for it.
    pub fn ask(&mut self, state: &mut State, question: Question, client: Option<&Client>, wake: Option<&Waker>) {
        let (Some(client), Some(wake)) = (client, wake) else {
            return state.looks.answer(&question.song, Vec::new());
        };
        let (questions, _) = self.desk.get_or_insert_with(|| open(self.vault.clone(), wake.clone()));
        let _ = questions.send(Job { question, client: client.clone() });
    }

    /// Hands over what was found out, and writes the choices down a moment after the last one.
    /// Nothing here is read by a view: the interface makes a look of it, and says so itself.
    pub fn poll(&mut self, state: &mut State) {
        if let Some((_, answers)) = &self.desk {
            for Answer { song, genres } in answers.try_iter() {
                state.looks.answer(&song, genres);
            }
        }
        if state.looks.take_changed() {
            self.keep_at = Some(state.now + KEEP_AFTER);
        }
        if self.keep_at.is_some_and(|due| state.now >= due) {
            self.keep(state);
        }
    }

    pub fn wake_at(&self) -> Option<f64> {
        self.keep_at
    }

    /// Writes the choices down, if there are any that aren't.
    pub fn keep(&mut self, state: &mut State) {
        if state.looks.take_changed() | self.keep_at.take().is_some() {
            self.vault.save_later(CHOICES, state.looks.kept());
        }
    }
}

fn open(vault: Vault, wake: Waker) -> (Sender<Job>, Receiver<Answer>) {
    let ((questions, asked), (answers, answered)) = (mpsc::channel(), mpsc::channel());
    thread::spawn(move || {
        look_up(&asked, &vault, |answer| {
            let heard = answers.send(answer).is_ok();
            wake();
            heard
        })
    });
    (questions, answered)
}

/// Answers questions until nobody asks or listens any more.
fn look_up(asked: &Receiver<Job>, vault: &Vault, tell: impl Fn(Answer) -> bool) {
    let now = || tint_history::now() as u64;
    let file = vault.path(GENRES).and_then(|path| fs::read_to_string(path).ok());
    let mut known = ArtistGenres::from_json(&file.unwrap_or_default(), now());
    let mut next = asked.recv().ok();
    while let Some(job) = next.take() {
        // Only the song that is on counts, which is the last one asked about.
        let Job { question, client } = asked.try_iter().last().unwrap_or(job);
        let artists: Vec<&str> = question.artists.iter().filter_map(|artist| uri::id(artist, Kind::Artist)).collect();
        let mut stranger = false;
        let mut found = known.genres(&artists, now(), |_| {
            stranger = true;
            Err(ApiError::Cancelled)
        });
        if stranger {
            match asked.recv_timeout(STAYS) {
                Ok(later) => {
                    next = Some(later);
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => {}
            }
            found = known.genres(&artists, now(), |id| client.artist(id).map(|artist| artist.genres));
            if known.take_changed() {
                vault.put(GENRES, known.to_json().as_bytes());
            }
        }
        if !tell(Answer { song: question.song, genres: found.genres }) {
            return;
        }
        next = asked.recv().ok();
    }
}
