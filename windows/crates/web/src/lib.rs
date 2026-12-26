//! Spotify's Web API for Tint on Windows: everything the app needs to show the
//! Mac app's library pages, with no interface code. The Mac's Swift stays the
//! reference:
//!
//! | here       | Mac app (Sources/Floe)                                              |
//! |------------|---------------------------------------------------------------------|
//! | `auth`     | Auth/SpotifyOAuth.swift, Auth/SpotifyClientID.swift                 |
//! | `redirect` | Auth/LoopbackRedirectServer.swift                                   |
//! | `tokens`   | Auth/TokenProviders.swift; what Auth/CredentialStore.swift is asked |
//! | `client`   | API/WebAPI.swift and the `WebAPI` half of API/PlaybackAPI.swift     |
//! | `models`   | API/Models.swift                                                    |
//! | `playback` | API/PlaybackAPI.swift                                               |
//! | `library`  | Library/LibraryModel.swift                                          |
//! | `home`     | what `HomeView` in Views/DiscoverPages.swift works out              |
//! | `search`   | Library/SearchModel.swift                                           |
//! | `tracks`   | `TrackSort`, and what the lists in Views/CollectionPages.swift do   |
//! | `connect`  | Playback/ConnectModel.swift                                         |
//! | `editing`  | playlist edits, recency, the Add to playlist sheet (LibraryModel)   |
//! | `genres`   | Library/ArtistGenres.swift                                          |
//! | `uri`, `format` | the small helpers kept beside those                            |
//!
//! # Two kinds of thing
//!
//! **What talks to Spotify blocks.** `Tokens`, `SignIn::finish` and every
//! `Client` call return when Spotify has answered. They are `Send + Sync`;
//! call them from `tokio::task::spawn_blocking` or a thread of your own, never
//! from the interface's. No more than six requests are on the wire at a time,
//! however many calls are waiting. There is no async runtime in here.
//!
//! **What holds state doesn't.** `Library`, `Search`, `TrackList` and `Connect`
//! are plain values with one owner (the interface's thread, most likely). They
//! never block and keep no clock: a step that needs Spotify hands out a small
//! request, the app runs it on a blocking thread, and its answer is handed
//! back. An answer that arrives after the question stopped mattering (another
//! search text, a sign-out) is recognised and dropped.
//!
//! ```no_run
//! use std::time::Instant;
//! use tint_web::{Access, Client, ClientId, Endpoints, Library, LibraryPrefs, MemoryGrantStore, SIGN_IN_TIMEOUT, Tokens};
//!
//! // The app's store seals the grant with DPAPI; this one forgets.
//! let tokens = Tokens::new(Endpoints::spotify(), MemoryGrantStore::new());
//! let client = Client::new(&tokens);
//! let mut library = Library::new(LibraryPrefs::default());
//!
//! // All of this off the interface thread:
//! if !tokens.is_authorized() {
//!     let id = ClientId::parse("the 32 characters the listener typed").expect("a Client ID");
//!     let sign_in = tokens.begin_sign_in(&id, Access::Library).expect("port 8898 is free");
//!     // open sign_in.url() in the browser, then:
//!     sign_in.finish(SIGN_IN_TIMEOUT).expect("consent");
//! }
//! for load in library.start(tokens.is_authorized()) {
//!     let loaded = load.run(&client); // each on its own blocking thread
//!     let changed = library.apply(loaded); // back on the library's thread
//!     let _ = changed;
//! }
//! let home = library.home(tint_web::home::columns(1100.0));
//! # let _ = (home, Instant::now());
//! ```
//!
//! # Development Mode
//!
//! Spotify's Development Mode restricts which endpoints answer and how much
//! comes back (docs/REFERENCE.md, "Web API limits"). The Mac's way around each
//! limit is kept, and nothing here calls an endpoint the Mac avoids:
//!
//! - a playlist's songs are only listed for playlists the account owns or
//!   collaborates on (`Library::can_list_items`); Spotify-made playlists answer
//!   404 to `Client::playlist`, and can still be played;
//! - an artist's top tracks are refused, so Popular is what search ranks first
//!   for `artist:"<name>"`, paged by offset until nothing new comes
//!   (`PopularSongs`, `Client::songs_by`, `Client::more_popular`);
//! - search and an artist's albums give ten a request (`Client::search`,
//!   `Client::artist_albums`);
//! - liked state goes through the 2026 library endpoints, forty URIs a call
//!   (`Client::library_contains`, `save_to_library`, `remove_from_library`).
//!
//! # Privacy
//!
//! Access tokens live in memory only. The grant (Client ID and refresh token)
//! leaves this crate only through the app's `GrantStore`. Neither is ever
//! logged or put in an error, and the `Debug` of a `Grant` leaves the token out.

#![forbid(unsafe_code)]

pub mod auth;
pub mod client;
pub mod connect;
pub mod editing;
pub mod error;
pub mod format;
pub mod genres;
pub mod home;
mod http;
pub mod library;
pub mod models;
pub mod playback;
mod redirect;
pub mod search;
pub mod tokens;
pub mod tracks;
pub mod uri;

pub use auth::{Access, BadRedirect, ClientId, Endpoints, authorize_url, code_challenge};
pub use client::{AlbumPage, ArtistPage, Client, PopularSongs, Shelf, TopRange};
pub use editing::{Membership, Recents, Reorder, SaveSheet, SaveTarget, new_playlist_name};
pub use connect::{Connect, ConnectError, ConnectLoaded, ConnectRequest, ConnectSection, TransferRequest};
pub use error::{ApiError, SignInError, TokenError};
pub use genres::{ArtistGenres, GenreAnswer};
pub use home::{Greeting, Home, HomeShelf, Shortcut, ShortcutKind};
pub use library::{Connection, ConnectionFailure, Library, LibraryChanges, LibraryLoad, LibraryLoaded, LibraryPrefs, LikeChange, LikedCheck, SavedAlbumsState};
pub use models::{
    Album, AlbumRef, Artist, ArtistRef, FollowedArtists, HiddenArtist, Image, Paging, PlayContext, PlayHistory, PlaylistItem, PlaylistOwner, PlaylistRef, SavedAlbum, SavedTrack,
    SearchResults, Timestamp, Track, UserProfile, best_image,
};
pub use playback::{ConnectDevice, Offset, PlaybackQueue, PlaybackStart, PlaybackStarter, StartError};
pub use redirect::Cancel;
pub use search::{Search, SearchRequest};
pub use tokens::{Grant, GrantStore, MemoryGrantStore, SIGN_IN_TIMEOUT, SignIn, Tokens};
pub use tracks::{PageRequest, RowsPlayback, ShownTracks, TrackEntry, TrackList, TrackListCheckpoint, TrackSort, matches_filter, natural_order, play_rows};
