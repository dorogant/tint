use serde_json::Value;
use std::time::{Duration, Instant};
use url::Url;
use crate::catalog_auth::{Account, Result};

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Kind { Track, Album, Artist, Playlist }

impl Kind {
    pub fn name(self) -> &'static str { match self { Self::Track => "track", Self::Album => "album", Self::Artist => "artist", Self::Playlist => "playlist" } }
    pub fn from_index(index: i32) -> Self { match index { 1 => Self::Album, 2 => Self::Artist, 3 => Self::Playlist, _ => Self::Track } }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Row { pub kind: Kind, pub id: String, pub title: String, pub detail: String }
impl Row { pub fn uri(&self) -> String { format!("spotify:{}:{}", self.kind.name(), self.id) } }

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Route { #[default] Liked, Albums, Playlists, Recent, TopArtists, Pinned, Search(String, Kind), Detail(Row) }

impl Route {
    pub fn title(&self) -> String { match self {
        Self::Liked => "Liked Songs".into(), Self::Albums => "Saved albums".into(), Self::Playlists => "Your playlists".into(),
        Self::Recent => "Recently played".into(), Self::TopArtists => "Your top artists".into(),
        Self::Pinned => "Pinned on this PC".into(),
        Self::Detail(row) => row.title.clone(), Self::Search(text, kind) => format!("Search {}s · {text}", kind.name()),
    } }
    fn endpoint(&self, offset: usize) -> Result<(Url, Kind)> {
        let (path, kind) = match self {
            Self::Liked => ("me/tracks".into(), Kind::Track), Self::Albums => ("me/albums".into(), Kind::Album), Self::Playlists => ("me/playlists".into(), Kind::Playlist),
            Self::Search(_, kind) => ("search".into(), *kind),
            Self::Recent => ("me/player/recently-played".into(), Kind::Track), Self::TopArtists => ("me/top/artists".into(), Kind::Artist),
            Self::Detail(row) if valid_id(&row.id) => match row.kind {
                Kind::Album => (format!("albums/{}/tracks", row.id), Kind::Track), Kind::Artist => (format!("artists/{}/albums", row.id), Kind::Album),
                Kind::Playlist => (format!("playlists/{}/items", row.id), Kind::Track), _ => return Err("This song has no collection.".into()),
            }, _ => return Err("Invalid Spotify collection.".into()),
        };
        let mut url = Url::parse(&format!("https://api.spotify.com/v1/{path}")).unwrap();
        let limit = if matches!(self, Self::Search(..) | Self::Detail(Row { kind: Kind::Artist, .. })) { "10" } else { "50" };
        url.query_pairs_mut().append_pair("limit", limit);
        if *self == Self::Recent {
            if offset != 0 { url.query_pairs_mut().append_pair("before", &offset.to_string()); }
        } else { url.query_pairs_mut().append_pair("offset", &offset.to_string()); }
        if let Self::Search(query, _) = self { url.query_pairs_mut().append_pair("q", query).append_pair("type", kind.name()); }
        Ok((url, kind))
    }
}

fn valid_id(id: &str) -> bool { id.len() == 22 && id.bytes().all(|byte| byte.is_ascii_alphanumeric()) }

#[derive(Default)]
pub struct Batch { pub rows: Vec<Row>, pub next: Option<usize> }

fn decode(route: &Route, kind: Kind, offset: usize, json: &Value) -> Result<Batch> {
    let page = if matches!(route, Route::Search(..)) { &json[format!("{}s", kind.name())] } else { json };
    let items = page["items"].as_array().ok_or("Spotify didn't return a list of items.")?;
    let rows = items.iter().filter_map(|entry| {
        let item = match route { Route::Liked | Route::Recent => &entry["track"], Route::Albums => &entry["album"], Route::Detail(row) if row.kind == Kind::Playlist => entry.get("item").or_else(|| entry.get("track"))?, _ => entry };
        let id = item["id"].as_str().filter(|id| valid_id(id))?;
        if item["type"].as_str().is_some_and(|label| label != kind.name()) || item["is_local"] == true || item["is_playable"] == false { return None; }
        let detail = item["artists"].as_array().map(|artists| artists.iter().filter_map(|artist| artist["name"].as_str()).collect::<Vec<_>>().join(", "))
            .or_else(|| item["owner"]["display_name"].as_str().map(str::to_owned)).unwrap_or_else(|| kind.name().into());
        Some(Row { id: id.into(), kind, title: item["name"].as_str()?.into(), detail })
    }).collect();
    let next = page["next"].as_str().and_then(|next| Url::parse(next).ok()).and_then(|url| {
        let cursor = *route == Route::Recent;
        url.query_pairs().find(|(key, _)| key == if cursor { "before" } else { "offset" }).and_then(|(_, value)| value.parse::<usize>().ok())
            .filter(|next| if cursor { *next > 0 && (offset == 0 || *next < offset) } else { *next > offset })
    });
    Ok(Batch { rows, next })
}

pub enum Operation { Browse(Route, usize), Save(Row, bool) }

pub fn execute(client: &ureq::Agent, account: &mut Account, operation: &Operation, retry_at: &mut Option<Instant>) -> Result<Batch> {
    if let Some(wait) = retry_at.and_then(|retry| retry.checked_duration_since(Instant::now())) {
        return Err(format!("Spotify is rate limiting requests. Retry in {} seconds.", wait.as_secs() + 1));
    }
    for force in [false, true] {
        let token = format!("Bearer {}", account.bearer(client, force)?);
        let mut response = match operation {
            Operation::Browse(route, offset) => {
                let (url, _) = route.endpoint(*offset)?;
                client.get(url.as_str()).header("Authorization", &token).call()
            }
            Operation::Save(row, save) => {
                if !valid_id(&row.id) { return Err("Invalid Spotify item.".into()); }
                let uri = row.uri();
                let endpoint = "https://api.spotify.com/v1/me/library";
                if *save { client.put(endpoint).query("uris", uri).header("Authorization", &token).send_empty() }
                else { client.delete(endpoint).query("uris", uri).header("Authorization", &token).call() }
            }
        }.map_err(|_| "Couldn't reach Spotify. Check your connection and retry.")?;
        match response.status().as_u16() {
            200..=299 => match operation {
                Operation::Browse(route, offset) => {
                    let (_, kind) = route.endpoint(*offset)?;
                    let bytes = response.body_mut().with_config().limit(4 * 1024 * 1024).read_to_vec().map_err(|_| "Spotify's response was too large or incomplete.")?;
                    return decode(route, kind, *offset, &serde_json::from_slice(&bytes).map_err(|_| "Invalid Spotify response.")?);
                }, Operation::Save(..) => return Ok(Batch::default()),
            },
            401 if !force => continue,
            401 => return Err(crate::catalog_auth::EXPIRED.into()),
            403 | 404 => return Err("Spotify didn't allow access. Check your developer app's allowed users. In Development Mode, playlist contents require an owned or collaborative playlist.".into()),
            429 => {
                let seconds = response.headers().get("Retry-After").and_then(|value| value.to_str().ok()?.parse::<u64>().ok()).unwrap_or(60).max(1);
                let now = Instant::now();
                *retry_at = now.checked_add(Duration::from_secs(seconds)).or_else(|| now.checked_add(Duration::from_secs(86_400)));
                return Err(format!("Spotify is rate limiting requests. Retry in {seconds} seconds."));
            }
            _ => return Err(format!("Spotify returned HTTP {}. Try again later.", response.status().as_u16())),
        }
    }
    Err(crate::catalog_auth::EXPIRED.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn search_encodes_the_query_and_builds_each_page_locally() {
        let route = Route::Search("A & B/#歌".into(), Kind::Artist);
        let (url, kind) = route.endpoint(10).unwrap();
        assert_eq!(url.host_str(), Some("api.spotify.com"));
        assert!(url.query_pairs().any(|(key, value)| key == "q" && value == "A & B/#歌"));
        let batch = decode(&route, kind, 10, &json!({"artists":{"items":[],"next":"https://outside.invalid/?offset=20"}})).unwrap();
        assert_eq!(batch.next, Some(20));
        assert_eq!(route.endpoint(20).unwrap().0.host_str(), Some("api.spotify.com"));
    }

    #[test]
    fn playlist_skips_missing_local_and_non_track_entries() {
        let id = "1234567890123456789012";
        let route = Route::Detail(Row { id: id.into(), title: "Mix".into(), detail: String::new(), kind: Kind::Playlist });
        let item = json!({"id":id,"name":"Song","artists":[{"name":"One"},{"name":"Two"}]});
        let batch = decode(&route, Kind::Track, 0, &json!({"items":[{"item":null},{"track":item},{"item":item},{"item":{"type":"episode","id":id,"name":"Talk"}}]})).unwrap();
        assert_eq!(batch.rows.len(), 2);
        assert_eq!(batch.rows[0].detail, "One, Two");
    }

    #[test]
    fn history_uses_a_backwards_cursor_not_an_offset() {
        let page = json!({"items":[],"next":"https://api.spotify.com/v1/me/player/recently-played?before=12345678"});
        let cursor = decode(&Route::Recent, Kind::Track, 0, &page).unwrap().next.unwrap();
        let (url, _) = Route::Recent.endpoint(cursor).unwrap();
        assert!(url.query_pairs().any(|(key, value)| key == "before" && value == "12345678"));
        assert_eq!(decode(&Route::Recent, Kind::Track, cursor, &page).unwrap().next, None);
        assert!(decode(&Route::Liked, Kind::Track, 0, &json!({"error":"access denied"})).is_err());
    }
}
