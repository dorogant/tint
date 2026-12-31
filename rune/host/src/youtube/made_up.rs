//! The site's page as the tests of both systems' web views have it, made up: enough of it for the script to hear and
//! press, and a player that only pretends.

pub const SONG: &str = "https://music.youtube.com/watch?v=01234abc-_Z";

/// The site's page as far as the script knows it.
pub const PAGE: &str = r#"
    <meta http-equiv="Content-Security-Policy" content="default-src 'none'">
    <ytmusic-app-layout><i id="content" class="ytmusic-app"></i></ytmusic-app-layout>
    <ytmusic-nav-bar><ytmusic-search-box><input></ytmusic-search-box></ytmusic-nav-bar>
    <i id="guide"><ytmusic-guide-entry-renderer active>Home</ytmusic-guide-entry-renderer>
      <ytmusic-guide-entry-renderer>Explore</ytmusic-guide-entry-renderer><ytmusic-guide-entry-renderer>Library</ytmusic-guide-entry-renderer></i>
    <ytmusic-player-bar repeat-mode="NONE"><span class="title">Test song</span><span class="byline"><a>Singer</a></span>
      <button class="next-button"></button><button class="previous-button"></button>
      <yt-icon-button class="repeat"></yt-icon-button><yt-icon-button class="shuffle"></yt-icon-button>
      <i id="like-button-renderer" like-status="INDIFFERENT"><i id="button-shape-like"><button></button></i></i>
      <i class="toggle-player-page-button"></i>
      <i id="progress-bar" value="0"></i><i id="volume-slider" value="100"></i></ytmusic-player-bar>
    <a id="out" href="https://example.com/elsewhere">Out</a>
    <i id="movie_player"><a class="ytp-title-link"></a></i>
    <script>ytcfg.set({"LOGGED_IN": false, "DEVICE": ""});</script>
    <video></video>
"#;

/// A player in the page that only pretends: it changes its marks and says so, as the site's does.
pub const PLAYER: &str = r"
    const video = document.querySelector('video');
    Object.defineProperties(video, {
        paused: {value: true, writable: true}, ended: {value: false, writable: true}, duration: {value: 240, writable: true},
        currentTime: {value: 1.25, writable: true}, volume: {value: 1, writable: true}, readyState: {value: 4, writable: true}
    });
    const fire = name => video.dispatchEvent(new Event(name));
    video.pause = () => { video.paused = true; fire('pause'); };
    video.play = () => { video.paused = false; video.ended = false; fire(video.readyState ? 'playing' : 'waiting'); };
    const bar = document.querySelector('ytmusic-player-bar'), like = bar.querySelector('#like-button-renderer');
    const title = text => bar.querySelector('.title').textContent = text;
    const advertise = on => { document.querySelector('#movie_player').classList.toggle('ad-showing', on); bar.toggleAttribute('is-advertisement', on); };
    bar.querySelector('.next-button').onclick = () => document.title = 'next';
    bar.querySelector('.previous-button').onclick = () => document.title = 'previous';
    // Repeat steps its mode, the others flip a mark.
    bar.querySelector('.repeat').onclick = () => bar.setAttribute('repeat-mode', {NONE: 'ALL', ALL: 'ONE', ONE: 'NONE'}[bar.getAttribute('repeat-mode')]);
    bar.querySelector('.shuffle').onclick = () => bar.dataset.shuffled = (Number(bar.dataset.shuffled) || 0) + 1;
    like.querySelector('button').onclick = () => like.setAttribute('like-status', like.getAttribute('like-status') === 'LIKE' ? 'INDIFFERENT' : 'LIKE');
    // A volume of the site's own, in whole hundredths, which it gives its player again with every song. The slider's steps
    // aren't even ones, and its mute leaves the volume where it was.
    const knob = bar.querySelector('#volume-slider'), site = {volume: 100, step: 100};
    const sound = () => { video.volume = site.volume / 100; setTimeout(() => fire('volumechange')); };
    const slide = step => {
        Object.assign(site, {step, volume: Math.floor(Math.max(0, 2 ** (0.03917 * step + 2.82823) - 7.13431))});
        video.muted = !step;
        sound();
        knob.setAttribute('value', step);
    };
    const mute = on => { video.muted = on; if (!on) sound(); knob.setAttribute('value', on ? 0 : site.step); };
    knob.addEventListener('change', () => slide(Number(knob.getAttribute('value'))));
    video.pause();
    typeof window.tintControl;
";

/// The site's newer bar, which some accounts have in the other's place since December 2026: read off the site, with
/// the numbers it finds its own buttons by. None of the older one's names are in it.
pub const NEWER: &str = r#"
    bar.remove();
    const layout = document.querySelector('ytmusic-app-layout'), film = document.querySelector('#movie_player');
    layout.insertAdjacentHTML('beforeend', `<ytmusic-miniplayer slot="player-bar" class="ytMusicMiniPlayerHost">
        <div class="ytMusicMiniPlayerProgressBarWrapper"><input type="range" class="ytMusicMiniPlayerProgressBar" aria-valuetext="0:09 of 3:34"></div>
        <div class="ytmusicTrackInfoTitle"><span>Test song</span></div><div class="ytmusicTrackInfoByline"><a>Singer</a></div>
        <div client-ve-type="45468"><button aria-pressed="false" aria-label="Losowo"></button></div>
        <div client-ve-type="36840"><button aria-label="Wstecz"></button></div>
        <div client-ve-type="54213"><button aria-label="Pauza"></button></div>
        <div client-ve-type="36841"><button aria-label="Dalej"></button></div>
        <div client-ve-type="51548"><button aria-pressed="false" aria-label="Bez powtarzania" aria-disabled="false"></button></div>
        <like-button-view-model><button aria-pressed="false"></button></like-button-view-model>
        <dislike-button-view-model><button aria-pressed="false"></button></dislike-button-view-model>
        <div class="ytMusicMiniPlayerVolumePopup"><input type="range" value="100" aria-valuenow="100"></div></ytmusic-miniplayer>`);
    const mini = layout.querySelector('ytmusic-miniplayer'), at = number => mini.querySelector(`[client-ve-type="${number}"] button`);
    at(36841).onclick = () => document.title = 'next';
    at(36840).onclick = () => document.title = 'previous';
    at(45468).onclick = () => at(45468).ariaPressed = String(at(45468).ariaPressed !== 'true');
    const modes = ['Bez powtarzania', 'Powtarzaj wszystko', 'Powtarzaj jeden'];
    at(51548).onclick = () => {
        const next = (modes.indexOf(at(51548).ariaLabel) + 1) % 3;
        Object.assign(at(51548), {ariaLabel: modes[next], ariaPressed: String(next > 0)});
    };
    const heart = mini.querySelector('like-button-view-model button');
    heart.onclick = () => heart.ariaPressed = String(heart.ariaPressed !== 'true');
    const range = mini.querySelector('.ytMusicMiniPlayerVolumePopup input');
    range.addEventListener('input', () => {
        site.volume = Number(range.value);
        sound();
        range.setAttribute('aria-valuenow', range.value);
    });
    // The bar itself opens the song's page, wherever none of its buttons is.
    mini.onclick = event => { if (!event.target.closest('button, input')) layout.toggleAttribute('player-page-open'); };
"#;
