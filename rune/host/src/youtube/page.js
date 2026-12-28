// The site's page as Tint hears it and presses it: the bridge in `YouTubePage.swift`,
// with what two web views and a count of songs need. It runs before anything of the
// page's own, in the main frame, on the site itself and nowhere else. `look` is
// `look.css`, which `youtube.rs` hands in with it.
(() => {
    if (location.origin !== 'https://music.youtube.com' || window !== window.top) return;
    const mac = window.webkit?.messageHandlers?.tintMusic, out = mac || window.chrome?.webview;
    if (!out) return;
    const fresh = () => Math.random().toString(36).slice(2) || 'x';
    // Which loading of the page this is, and how many songs it has started: what Tint
    // tells a late report by, and what a press names the song it is meant for by.
    let loaded = fresh(), turn = 0, known = {}, over = false;
    let active, told = -Infinity, waiting = false, yielded = false, halted = false, watched, slid;
    // What was last told of a song, with how far it has come since.
    let said;
    // The level Tint and the page agree on, what the player is held at for it, and one the listener has set on the site's bar.
    // Silent, the site is so by itself, and nothing is held: its own mute button has to bring it back.
    let agreed = NaN, held = null, chosen = null;
    const send = body => out.postMessage(JSON.stringify({document: loaded, ...body}));
    const player = () => document.querySelector('ytmusic-player video') || document.querySelector('video.html5-main-video') || document.querySelector('video, audio');
    // The site's own bar: its buttons are pressed from Tint's controls where
    // those show (Now Playing, Lyrics, Spotify's pages), and it says what they hold.
    // It is one of two: since December 2026 some accounts have 'ytmusic-miniplayer' instead, with other buttons and
    // none of the older one's marks. Whatever it is called next, it stands in the same place.
    const layout = () => document.querySelector('ytmusic-app-layout');
    const controls = () => document.querySelector('ytmusic-app-layout > [slot="player-bar"]') || document.querySelector('ytmusic-player-bar');
    const older = bar => bar?.localName === 'ytmusic-player-bar';
    // The player says it before the first thing is heard of an advertisement, and no more in the last. The older bar's own mark comes and
    // goes 30 to 130 ms later: by that one the first second of each was a song, and the song left after the last of them none.
    const advert = () => !!document.querySelector('#movie_player.ad-showing');
    // The newer bar's buttons go by the numbers the site finds them by itself: their names are in the listener's language.
    const keys = {
        play: '#play-pause-button, [client-ve-type="54213"] button',
        next: '.next-button, [client-ve-type="36841"] button',
        previous: '.previous-button, [client-ve-type="36840"] button',
        shuffle: 'yt-icon-button.shuffle, [client-ve-type="45468"] button',
        repeat: 'yt-icon-button.repeat, [client-ve-type="51548"] button',
        like: '#like-button-renderer #button-shape-like button, like-button-view-model button'};
    const press = key => controls()?.querySelector(keys[key])?.click();
    const pressed = button => button?.getAttribute('aria-pressed') === 'true';
    // The newer bar's button tells off from on, and all from one only by its name. All is what comes after off.
    let every = '', off = true;
    const repeats = bar => {
        if (older(bar)) return bar.getAttribute('repeat-mode') || '';
        const button = bar?.querySelector(keys.repeat), name = button?.getAttribute('aria-label') || '';
        if (!button || button.getAttribute('aria-disabled') === 'true') return '';
        if (!pressed(button)) { off = true; return 'NONE'; }
        if (off) { every = name; off = false; }
        return name === every ? 'ALL' : 'ONE';
    };
    const likes = bar => {
        if (older(bar)) return bar.querySelector('#like-button-renderer')?.getAttribute('like-status') || '';
        const like = bar?.querySelector(keys.like);
        return !like ? '' : pressed(like) ? 'LIKE' : pressed(bar.querySelector('dislike-button-view-model button')) ? 'DISLIKE' : 'INDIFFERENT';
    };
    // There is one volume, Tint's. The site has one of its own and gives it to its player again with every song, a little into
    // one and after a jump. So the site's slider goes where Tint's volume is, and what its hundred steps leave out is put
    // right on the player each time.
    const hold = media => { if (held !== null && media.volume !== held) media.volume = held; };
    const volume = bar => bar?.querySelector('#volume-slider, .ytMusicMiniPlayerVolumePopup input');
    const slide = level => {
        const bar = controls(), slider = volume(bar), old = older(bar);
        if (!slider) return false;
        // The newer bar's steps are hundredths of the volume, the older one's are the site's own measure. Nought is its mute.
        const step = level && Math.max(1, Math.round(old ? 25.52556 * Math.log2(100 * level + 7.13431) - 72.19224 : 100 * level));
        if (old) slider.setAttribute('value', step); else slider.value = step;
        slider.dispatchEvent(new Event(old ? 'change' : 'input', {bubbles: true}));
        return true;
    };
    // The slider moves with Tint's volume as well. The listener has moved it when the player isn't as loud as was agreed,
    // and how loud that is the player says: the site's numbers are uneven, and not always those of its volume.
    const moved = () => {
        const media = player(), level = media?.muted ? 0 : media?.volume;
        if (level === undefined || level === agreed) return;
        agreed = chosen = level;
        held = level || null;
        changed();
    };
    // An empty player is a paused one, whether the site fetches the next song for it or has come to the end, and says of itself which it is.
    const empty = (media, mode) => !media.readyState && !!document.querySelector(`#movie_player.${mode}-mode`);
    const standing = media => halted ? 'paused' : empty(media, 'buffering') ? 'waiting' : media.ended || empty(media, 'ended') ? 'ended'
        : media.paused ? 'paused' : waiting || !media.readyState ? 'waiting' : 'playing';
    const named = address => { try { return new URL(address, location.href).searchParams.get('v'); } catch { return null; } };
    const changed = () => report({type: 'controls', target: player()});
    function report(event) {
        const media = event.target;
        if (!(media instanceof HTMLMediaElement) || media !== player()) return;
        hold(media);
        const bar = controls(), slider = volume(bar);
        if (bar && bar !== watched) {
            // Repeat, a like and the open page change with no media event.
            watched = bar;
            const marks = new MutationObserver(changed);
            marks.observe(bar, {attributes: true, subtree: true,
                attributeFilter: older(bar) ? ['repeat-mode', 'like-status', 'player-page-open'] : ['aria-pressed', 'aria-label']});
            if (!older(bar) && layout()) marks.observe(layout(), {attributes: true, attributeFilter: ['player-page-open']});
        }
        if (slider && slider !== slid) {
            // On its own: the bar's other slider is the song's position, which moves all the time.
            slid = slider;
            new MutationObserver(moved).observe(slider, {attributes: true, attributeFilter: [older(bar) ? 'value' : 'aria-valuenow']});
        }
        if (yielded) {
            if (!media.paused) media.pause();
            return;
        }
        const samePlayer = media === active;
        if (event.type === 'playing') {
            active = media;
            waiting = false;
            if (halted) { halted = false; media.pause(); }
        }
        if (media !== active) return;
        if (said && media.readyState) said.seconds = media.currentTime;
        if (event.type === 'waiting') waiting = true;
        if (event.type === 'timeupdate' && performance.now() - told < 1000) return;
        if (wearing) matchBar(bar);
        told = performance.now();
        const meta = navigator.mediaSession?.metadata;
        const previous = !bar && !meta?.title && samePlayer ? known : {};
        const art = meta?.artwork?.at(-1)?.src || bar?.querySelector('img')?.src || previous.art || '';
        const title = meta?.title || bar?.querySelector('.title, .ytmusicTrackInfoTitle')?.textContent || previous.title || '';
        const artist = meta?.artist || bar?.querySelector('.byline a, .ytmusicTrackInfoByline a')?.textContent || previous.artist || '';
        const link = bar?.querySelector('a[href*="watch?v="]')?.href;
        const same = title === known.title && artist === known.artist, last = same ? known.last : known.id;
        // Between two songs the player holds nothing, and has no time and no length. Until the next is there with its name, the last
        // one stands where it was.
        if (same && !media.readyState) {
            send({...said, state: standing(media)});
            return;
        }
        // Few covers say which song it is, and the page's address does only on the song's own page. The player has it on a
        // link in itself, whatever page shows, but for an advertisement. What the last song had there is the last song's.
        const linked = advert() ? '' : named(document.querySelector('#movie_player a.ytp-title-link')?.href);
        // Leaving the song's page for the library doesn't make it another song.
        const found = art.match(/\/vi(?:_webp)?\/([\w-]{11})\//)?.[1] || (linked !== last && linked) || named(link || location.href) || (same && known.id) || '';
        // The player goes on to the next song up to a second before its name is there: one song would count as two.
        const early = same && found !== known.id && media.currentTime < 1;
        if (early && known.id) { told = -Infinity; return; }
        const id = early ? '' : found, other = !!known.id && id !== known.id;
        if (!same || other || (over && event.type === 'playing')) {
            turn += 1;
            over = false;
        } else if (event.type === 'ended') over = true;
        known = {id, title, artist, art, last};
        said = {turn, state: standing(media), id, art, title, artist, album: meta?.album || '', advert: advert(),
                seconds: media.currentTime, length: Number.isFinite(media.duration) ? media.duration : 0,
                repeat: repeats(bar), like: likes(bar), page: !!(older(bar) ? bar : layout())?.hasAttribute('player-page-open')};
        send({...said, seeked: event.type === 'seeked', volume: chosen});
        chosen = null;
    }
    for (const name of ['playing','pause','waiting','ended','emptied','seeked','timeupdate','durationchange'])
        document.addEventListener(name, report, true);
    document.addEventListener('volumechange', event => { if (event.target === player()) hold(event.target); }, true);
    // The arrows and F mean in the page what they mean in the window around it: the songs before and after, and the search.
    // By itself the site has the arrows walk from tile to tile once one was pressed. Somebody who goes about with Tab
    // still finds that, and what is typed in and what has opened keep their keys.
    const keeps = 'input, textarea, select, [contenteditable]:not([contenteditable="false"]), [role="menu"], [role="listbox"], [role="dialog"], '
        + 'tp-yt-iron-dropdown, tp-yt-paper-dialog, ytmusic-menu-popup-renderer';
    let walks = false, opened = false;
    addEventListener('pointerdown', () => { walks = false; }, true);
    addEventListener('keydown', event => {
        if (event.key === 'Tab') walks = true;
        // The F that opened the search is still down for a moment, and would write itself into it.
        opened &&= event.repeat && event.code === 'KeyF';
        if (opened) { event.stopImmediatePropagation(); event.preventDefault(); return; }
        // With ⌘, or Ctrl on Windows, the arrows are the menu's keys for the same. A Mac's web view would go to the page before.
        const [menu, other] = mac ? [event.metaKey, event.ctrlKey] : [event.ctrlKey, event.metaKey];
        if (event.altKey || other || event.shiftKey || event.isComposing || event.target.closest?.(keeps)) return;
        const skip = {ArrowRight: 'next', ArrowLeft: 'previous'}[event.key];
        if (menu && !skip) return;
        // The key and not its letter, which is another one on another keyboard.
        const search = event.code === 'KeyF';
        // Somebody who has pressed the song's time or the volume moves it on with them.
        const slides = event.target.closest?.('[role="slider"]');
        if (!search && !menu && (walks || slides || !/^Arrow/.test(event.key))) return;
        event.stopImmediatePropagation();
        // Up and down are left to the browser, which scrolls.
        if (!search && !skip) return;
        event.preventDefault();
        if (event.repeat) return;
        if (search) control('search'); else send({key: skip});
    }, true);
    // VoiceOver presses with no pointer: the first there is of it is a mouse's button going down.
    for (const name of ['pointerdown','mousedown','keydown']) document.addEventListener(name, event => {
        if (!event.isTrusted) return;
        halted = false;
        if (yielded) { yielded = false; send({ready: true}); }
    }, true);
    // Whether the site has a page before this one. Once somebody has signed in, Google's stand before its first, and
    // those are none to go back to: the song would end with the page. The Mac's web view can tell them apart, and only
    // has to hear that the listener went from one of the site's to another (`Ears::said`).
    const back = () => send(mac ? {} : {back: !!window.navigation?.canGoBack});
    if (mac) addEventListener('popstate', back); else window.navigation?.addEventListener('currententrychange', back);
    // A page the web view had kept, shown again by Back. Tint forgot it when it went.
    addEventListener('pageshow', event => { if (event.persisted) { loaded = fresh(); active = null; signed(); back(); there = undefined; placed(); } });
    // Whether somebody is signed in: the page has it in its own source, before there is a button to tell it by.
    const signed = () => {
        for (const script of document.scripts) {
            const said = script.text.match(/"LOGGED_IN":\s*(true|false)/);
            if (said) return send({signed: said[1] === 'true'});
        }
    };
    if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', signed, {once: true}); else signed();
    // Tint's look, for a listener who wants it. What it takes away has to be here to be pressed from
    // Tint's window, and what it leaves has to be what it was written for: a site without all of these
    // has changed, and is shown as it is. Its bar isn't among them: on a playlist's page there is none until
    // something plays, and it is looked for then (`report`).
    const parts = ['ytmusic-app-layout #content.ytmusic-app', 'ytmusic-nav-bar ytmusic-search-box input', '#guide ytmusic-guide-entry-renderer'];
    const root = () => document.documentElement, places = ['/', '/explore', '/library'];
    let sheet, wearing = false, looking, guide, there, siteBar = null;
    const place = () => location.pathname === '/' ? 0 : places.findIndex((path, at) => at > 0 && location.pathname.startsWith(path));
    const placed = () => { if (wearing && place() !== there) { there = place(); send({look: true, place: there, site_bar: !!siteBar}); } };
    const buttons = new MutationObserver(() => matchBar(controls()));
    function matchBar(bar) {
        // The style knows the older bar's advertisement by itself. Any bar without a Next stays in sight: Tint's would press nothing.
        const keep = active && bar && (advert() ? !older(bar) : !bar.querySelector(keys.next)) ? bar : null;
        if (keep === siteBar) return;
        siteBar = keep;
        buttons.disconnect();
        if (keep) buttons.observe(bar, {childList: true, subtree: true, attributeFilter: ['class', 'is-advertisement']});
        root().toggleAttribute('tint-site-bar', !!keep);
        there = undefined;
        placed();
    }
    // The look gives a song's own page more room in the same window. The site lays a film out for another size when it hears of one.
    const fit = () => dispatchEvent(new Event('resize'));
    const undress = () => {
        const wore = wearing;
        wearing = false;
        siteBar = null;
        buttons.disconnect();
        clearInterval(looking);
        looking = 0;
        there = undefined;
        root()?.removeAttribute('tint-site-bar');
        root()?.removeAttribute('tint-look');
        if (wore) fit();
    };
    function dress(accent) {
        if (!sheet) {
            sheet = new CSSStyleSheet();
            sheet.replaceSync(look);
            document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
        }
        root().style.setProperty('--tint-accent', '#' + accent.toString(16).padStart(6, '0'));
        // Tint asks whenever a page has come to it, and one the web view had kept wears it already.
        there = undefined;
        placed();
        if (wearing || looking) return;
        let left = 40;
        looking = setInterval(() => {
            if (parts.every(part => document.querySelector(part))) {
                clearInterval(looking);
                looking = 0;
                wearing = true;
                root().setAttribute('tint-look', mac ? 'clear' : 'solid');
                if (guide !== document.querySelector('#guide')) {
                    guide = document.querySelector('#guide');
                    new MutationObserver(placed).observe(guide, {attributes: true, subtree: true, attributeFilter: ['active']});
                }
                matchBar(controls());
                placed();
                fit();
            } else if (document.readyState === 'complete' && --left < 0) {
                undress();
                send({look: false});
            }
        }, 250);
    }
    // The site's own menu, pressed: its address changed by hand would load the page anew and stop the music.
    const go = at => {
        const entry = document.querySelectorAll('#guide ytmusic-guide-entry-renderer')[at];
        (entry?.querySelector('tp-yt-paper-item, a') || entry)?.click();
    };
    // Windows can't take a page's sound away for the equalizer, so the page plays at a thousandth of its volume
    // and Tint makes that loud again. The site goes on reading and setting the volume it means. Until the
    // equalizer is first used nothing of this is in the page.
    const native = Object.getOwnPropertyDescriptor(HTMLMediaElement.prototype, 'volume'), meant = new WeakMap();
    let share = 0, up = -Infinity;
    const level = media => meant.get(media) ?? native.get.call(media);
    const tune = (media, volume) => {
        if (native.get.call(media) > share * 1.01) up = performance.now();
        native.set.call(media, volume * share);
        meant.set(media, volume);
    };
    // Tint makes nothing loud before it is told that this is done, and waits for the change to be heard where
    // there was one. It is told of one a little earlier as well: that may not be heard yet.
    const hush = (to, question) => {
        lower(to);
        if (question) send({hushed: question, turned: performance.now() - up < 500});
    };
    // The players that were started, as long as anything else holds them: one needn't stand in the page.
    const started = new Set();
    const sounding = () => [...started].flatMap(held => held.deref() ?? (started.delete(held), []));
    const lower = to => {
        if (!share) {
            if (to === 1) return;
            Object.defineProperty(HTMLMediaElement.prototype, 'volume', {...native,
                get() { return level(this); },
                // What the browser would refuse it is given to refuse.
                set(volume) { if (volume >= 0 && volume <= 1) tune(this, +volume); else native.set.call(this, volume); }});
            // One whose volume nobody has set. The page's events don't tell of one that was never put into it, and
            // heard at its own volume it would come out a thousandfold: so it is turned down before it starts, and
            // remembered to be turned up again. Not known is one that sounded already when this began.
            const play = HTMLMediaElement.prototype.play;
            HTMLMediaElement.prototype.play = function(...rest) {
                if (this instanceof HTMLMediaElement) {
                    if (!sounding().includes(this)) started.add(new WeakRef(this));
                    tune(this, level(this));
                }
                return play.apply(this, rest);
            };
            document.addEventListener('play', event => { if (event.target instanceof HTMLMediaElement) tune(event.target, level(event.target)); }, true);
        }
        share = to;
        for (const media of new Set([...document.querySelectorAll('video, audio'), ...sounding()])) tune(media, level(media));
    };
    // The site stops a page that nobody has touched for a while, 40 minutes signed out, and asks in it whether anybody still
    // listens. It goes by the mouse and the keys, and Tint's buttons are neither: so a press of one is told as a key let go,
    // and as none in particular, for that does nothing else there.
    const here = () => document.dispatchEvent(new KeyboardEvent('keyup'));
    const control = (action, value, of) => {
        if (action === 'look') { if (value < 0) undress(); else dress(value); return; }
        if (action === 'hush') { hush(value, of); return; }
        if (action === 'go') { go(value); return; }
        if (action === 'yield') { yielded = true; active = null; player()?.pause(); return; }
        if (action === 'search') {
            const field = document.querySelector('ytmusic-search-box input');
            // What was looked for last gives way to what is typed now. Here and not where the key is heard: it may
            // have been pressed in Tint's window, and the web view got the keyboard while it was still down.
            field?.focus();
            field?.select();
            opened = true;
            return;
        }
        const media = player();
        if (!media || yielded) return;
        // The volume is told by Tint itself as well.
        if (action !== 'volume') here();
        // Meant for a song that has since given way to another.
        if (of !== turn && ['seek', 'next', 'previous', 'like'].includes(action)) return;
        // Between two songs there is nothing to pause yet, and the site starts the next one whatever it was told before.
        halted = action === 'pause' ? !media.readyState || media.ended : halted && !['play', 'next', 'previous'].includes(action);
        switch (action) {
            case 'play':
                // An advertisement after the last song of the queue leaves the player empty, with nothing to start. The site's own button
                // has it filled again, and by itself would go on after three seconds from where the song was last moved to.
                if (empty(media, 'ended')) press('play');
                return media.play();
            case 'pause': media.pause(); if (halted) changed(); break;
            // An advertisement plays to its end: Tint's bar must not be a way past it.
            case 'seek': if (!advert() && Number.isFinite(media.duration)) media.currentTime = value; break;
            case 'volume':
                // Told again with the next song it is the same: the slider may stand where the listener has put it.
                if (!(Math.abs(value - agreed) < 1e-6)) {
                    here();
                    const slides = slide(value);
                    agreed = slides ? value : NaN;
                    held = slides ? value || null : value;
                }
                hold(media);
                break;
            case 'next': case 'previous': if (!advert()) press(action); break;
            case 'shuffle': case 'like': case 'repeat': press(action); break;
            // The newer bar has no button for it: pressed where there is none, it opens the page itself.
            case 'page': { const bar = controls(); (older(bar) ? bar.querySelector('.toggle-player-page-button') : bar)?.click(); break; }
        }
    };
    // On the Mac the script has a world of its own, where the page can't see this.
    // Windows' web view has one world only, so nothing is left lying in it.
    if (mac) window.tintControl = control;
    else out.addEventListener('message', event => control(...event.data));
    send({begun: true});
    back();
})();
