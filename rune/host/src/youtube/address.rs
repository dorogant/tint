//! Which pages the site's web view may show (`YouTubePage` on the Mac). It is a
//! player with a sign-in in it, not a browser: what leaves the site opens in the
//! listener's own.

use url::Url;

pub const HOME: &str = "https://music.youtube.com/";

/// Where Microsoft offers the web view a Windows computer may lack: its page for
/// whoever an app sent there, with one button on it.
pub const WEBVIEW2: &str = "https://developer.microsoft.com/microsoft-edge/webview2/consumer/";

pub const PLAYER: &str = "music.youtube.com";

/// Google's page for signing in to the site, from where it leads on to the site itself: where the site's
/// own button for it goes. Whoever is signed in already is sent on without seeing it.
pub fn sign_in(ukrainian: bool) -> String {
    let language = if ukrainian { "uk" } else { "en" };
    let back = format!("https%3A%2F%2Fwww.youtube.com%2Fsignin%3Faction_handle_signin%3Dtrue%26app%3Ddesktop%26hl%3D{language}%26next%3Dhttps%253A%252F%252Fmusic.youtube.com%252F");
    format!("https://accounts.google.com/ServiceLogin?ltmpl=music&service=youtube&uilel=3&passive=true&continue={back}&hl={language}")
}

/// Google's page that waits for a passkey or for a key in a USB port.
#[cfg_attr(windows, allow(dead_code))]
pub fn passkey(url: &str) -> bool {
    Url::parse(url).is_ok_and(|url| {
        let mut steps = url.path().split('/').skip_while(|step| *step != "challenge").skip(1);
        google(&url) && matches!(steps.next(), Some("pk" | "sk"))
    })
}

/// The pages a sign-in and Google's consent form open on.
const SIGN_IN: [&str; 4] = ["accounts.google.com", "accounts.youtube.com", "consent.youtube.com", "consent.google.com"];

/// The two pages of www.youtube.com that belong to it. The rest of that site has a
/// player of its own, which Tint can neither hear nor stop: a link there would put
/// it in the place of the one that plays.
const VIDEO_SITE: [&str; 2] = ["/signin", "/channel_switcher"];

/// Whose page an address is of, when it is one a page may be loaded from at all.
fn host(url: &Url) -> Option<&str> {
    let plain = url.scheme() == "https" && url.username().is_empty() && url.password().is_none() && url.port().is_none();
    url.host_str().filter(|_| plain)
}

/// The site itself: the one page whose player is heard and pressed.
pub fn is_player(url: &str) -> bool {
    Url::parse(url).is_ok_and(|url| host(&url) == Some(PLAYER))
}

fn allowed(url: &Url) -> bool {
    host(url).is_some_and(|host| match host {
        "www.youtube.com" => VIDEO_SITE.contains(&url.path()),
        _ => host == PLAYER || SIGN_IN.contains(&host),
    })
}

/// Google's own pages, which a sign-in passes through on its way back to the
/// player: a recovery or security prompt on `gds.google.com` or
/// `myaccount.google.com`, a country's `accounts.google.de`. The list above
/// stopped the sign-in there with nothing on screen. Only a redirect or a form
/// may land on these; a link to them opens in the browser.
fn google(url: &Url) -> bool {
    let Some(host) = host(url) else { return false };
    if host == "google.com" || host.ends_with(".google.com") || host.ends_with(".youtube.com") {
        return true;
    }
    // accounts.google.<country>: one label, or com.xx and co.xx. Anything longer
    // could be somebody else's domain.
    let Some(country) = host.strip_prefix("accounts.google.") else { return false };
    let two = |label: &str| label.len() == 2 && label.bytes().all(|letter| letter.is_ascii_lowercase());
    match country.split_once('.') {
        None => two(country),
        Some((kind, country)) => ["com", "co"].contains(&kind) && two(country),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Destination {
    Here,
    /// The listener's own, for a link that leaves the site.
    Browser,
    Nowhere,
}

/// Where a page the player is asked for opens. `link`: the listener pressed a
/// link, and wasn't sent on by a page.
pub fn destination(url: &str, link: bool) -> Destination {
    let Ok(url) = Url::parse(url) else { return Destination::Nowhere };
    if allowed(&url) || !link && google(&url) {
        return Destination::Here;
    }
    if link && url.scheme() == "https" { Destination::Browser } else { Destination::Nowhere }
}

/// The same, where all a system says is that the listener pressed something. On
/// the site that is a link, when it leads away. A sign-in's own buttons lead on as
/// well, through Google's pages, and what they lead to is let in as if sent there.
#[cfg(any(windows, test))]
pub fn pressed(url: &str, on_the_site: bool) -> Destination {
    match destination(url, on_the_site) {
        Destination::Nowhere => destination(url, true),
        known => known,
    }
}

/// A song's cover, from the places the site keeps them and from nowhere else.
pub fn cover(value: &str) -> Option<String> {
    if value.len() > 2048 {
        return None;
    }
    let url = Url::parse(value).ok()?;
    let host = host(&url)?;
    if !(host.ends_with(".ytimg.com") || host.ends_with(".googleusercontent.com") || host == "yt3.ggpht.com") {
        return None;
    }
    // A video's still as WebP, which nothing here decodes. Every video has this
    // one as well, and it is the one without black bars above and below.
    let still = url.path().strip_prefix("/vi_webp/").and_then(|path| path.split_once('/')).map(|(id, _)| id).filter(|id| is_video(id));
    Some(still.map_or_else(|| url.to_string(), |id| format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg")))
}

/// The shape of a video's name, which is also a song's.
pub fn is_video(id: &str) -> bool {
    id.len() == 11 && id.bytes().all(|letter| letter.is_ascii_alphanumeric() || letter == b'-' || letter == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sign_in_is_googles_page_in_the_windows_language_and_leads_to_the_site() {
        for (ukrainian, language) in [(false, "en"), (true, "uk")] {
            let url = Url::parse(&sign_in(ukrainian)).unwrap();
            assert_eq!((host(&url), url.path(), destination(url.as_str(), false)), (Some("accounts.google.com"), "/ServiceLogin", Destination::Here));
            let named = |url: &Url, name: &str| url.query_pairs().find(|(key, _)| key == name).map(|(_, value)| value.into_owned()).unwrap_or_default();
            assert_eq!(named(&url, "hl"), language);
            // What Google sends the listener on to is one of the two pages that may show, and it ends at the site.
            let back = Url::parse(&named(&url, "continue")).unwrap();
            assert_eq!((back.path(), destination(back.as_str(), false)), ("/signin", Destination::Here));
            assert_eq!((named(&back, "next").as_str(), named(&back, "hl").as_str()), (HOME, language));
        }
    }

    #[test]
    fn a_page_that_waits_for_a_passkey_is_told_from_the_others_of_a_sign_in() {
        for waits in ["https://accounts.google.com/v3/signin/challenge/pk?TL=a", "https://accounts.google.com/signin/v2/challenge/sk/webauthn", "https://accounts.google.de/v3/signin/challenge/pk/presend"] {
            assert!(passkey(waits), "{waits}");
        }
        for other in [
            "https://accounts.google.com/v3/signin/identifier",
            "https://accounts.google.com/v3/signin/challenge/pwd",
            "https://accounts.google.com/v3/signin/challenge/pkx",
            "https://accounts.google.com/v3/signin/challenge",
            "https://accounts.google.com/v3/signin/pk",
            "https://example.com/v3/signin/challenge/pk",
            "",
        ] {
            assert!(!passkey(other), "{other}");
        }
    }

    #[test]
    fn the_player_is_one_host_over_https_with_nothing_added() {
        assert!(is_player(HOME) && is_player("https://MUSIC.youtube.com:443/watch?v=01234abc-_Z"));
        for other in [
            "http://music.youtube.com/",
            "https://music.youtube.com:444/",
            "https://name@music.youtube.com/",
            "https://name:word@music.youtube.com/",
            "https://music.youtube.com.example/",
            "https://example.com/music.youtube.com",
            "https://accounts.google.com/",
            "https://www.youtube.com/",
            "about:blank",
            "file:///music.youtube.com",
            "",
        ] {
            assert!(!is_player(other), "{other}");
        }
    }

    #[test]
    fn a_sign_in_stays_here_a_link_out_goes_to_the_browser_and_the_rest_nowhere() {
        use Destination::{Browser, Here, Nowhere};
        for here in ["https://music.youtube.com/library", "https://www.youtube.com/channel_switcher?next=%2F", "https://accounts.google.com/signin", "https://accounts.youtube.com/", "https://consent.youtube.com/m", "https://consent.google.com/", "https://www.youtube.com/signin"] {
            assert_eq!((destination(here, true), destination(here, false)), (Here, Here), "{here}");
        }
        // Google's own pages, when a sign-in is sent through them and not by a link.
        for passed in ["https://www.youtube.com/watch?v=01234abc-_Z", "https://www.youtube.com/", "https://gds.google.com/web/chip", "https://myaccount.google.com/", "https://google.com/", "https://accounts.google.de/", "https://accounts.google.com.ua/", "https://accounts.google.co.uk/"] {
            assert_eq!((destination(passed, true), destination(passed, false)), (Browser, Here), "{passed}");
        }
        // Names that only look like Google's.
        for posing in ["https://accounts.google.evil.com/", "https://accounts.google.com.evil.com/", "https://accounts.google.co.uk.evil.de/", "https://accounts.google.deu/", "https://accounts.google.d1/", "https://accounts.google./", "https://notgoogle.com/", "https://google.com.example/"] {
            assert_eq!((destination(posing, true), destination(posing, false)), (Browser, Nowhere), "{posing}");
        }
        for never in ["http://music.youtube.com/", "javascript:alert(1)", "file:///etc/passwd", "tint://open", "about:blank", "not an address"] {
            assert_eq!((destination(never, true), destination(never, false)), (Nowhere, Nowhere), "{never}");
        }
    }

    #[test]
    fn a_press_on_a_sign_in_goes_on_through_googles_pages_and_one_on_the_site_leaves_it() {
        use Destination::{Browser, Here, Nowhere};
        for (url, on_the_site, on_a_sign_in) in [
            ("https://accounts.google.com/signin", Here, Here),
            ("https://music.youtube.com/library", Here, Here),
            ("https://gds.google.com/web/chip", Browser, Here),
            ("https://www.youtube.com/watch?v=01234abc-_Z", Browser, Here),
            ("https://accounts.google.de/", Browser, Here),
            ("https://example.com/", Browser, Browser),
            ("https://accounts.google.com.evil.com/", Browser, Browser),
            ("http://music.youtube.com/", Nowhere, Nowhere),
            ("javascript:alert(1)", Nowhere, Nowhere),
        ] {
            assert_eq!((pressed(url, true), pressed(url, false)), (on_the_site, on_a_sign_in), "{url}");
        }
    }

    #[test]
    fn a_cover_comes_from_the_sites_own_pictures() {
        for kept in ["https://lh3.googleusercontent.com/abc=w544-h544-l90-rj", "https://i.ytimg.com/vi/01234abc-_Z/hqdefault.jpg?sqp=x", "https://yt3.ggpht.com/a"] {
            assert_eq!(cover(kept).as_deref(), Some(kept));
        }
        assert_eq!(cover("https://i.ytimg.com/vi_webp/01234abc-_Z/maxresdefault.webp").as_deref(), Some("https://i.ytimg.com/vi/01234abc-_Z/mqdefault.jpg"));
        let long = format!("https://i.ytimg.com/{}", "a".repeat(2048));
        for refused in ["", "http://i.ytimg.com/a.jpg", "https://example.com/a.jpg", "https://ytimg.com.example/a.jpg", "https://name@i.ytimg.com/a.jpg", "https://i.ytimg.com:8443/a.jpg", "data:image/png;base64,AA", long.as_str()] {
            assert_eq!(cover(refused), None, "{refused}");
        }
    }
}
