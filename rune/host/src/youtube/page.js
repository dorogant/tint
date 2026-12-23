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
    let active, last = -Infinity, waiting = false, yielded = false, watched, slid;
    const send = body => out.postMessage(JSON.stringify({document: loaded, ...body}));
    const player = () => document.querySelector('ytmusic-player video') || document.querySelector('video.html5-main-video') || document.querySelector('video, audio');
    // The site's own bar: its buttons are pressed from Tint's controls where
    // those show (Now Playing, Lyrics, Spotify's pages), and it says what they hold.
    const controls = () => document.querySelector('ytmusic-player-bar');
    const advert = () => !!controls()?.hasAttribute('is-advertisement');
    const press = selector => controls()?.querySelector(selector)?.click();
    const changed = () => report({type: 'controls', target: player()});
    function report(event) {
        const media = event.target;
        if (!(media instanceof HTMLMediaElement) || media !== player()) return;
        const bar = controls(), slider = bar?.querySelector('#volume-slider');
        if (bar && bar !== watched) {
            // Repeat, a like and the open page change with no media event.
            watched = bar;
            new MutationObserver(changed).observe(bar, {
                attributes: true, subtree: true, attributeFilter: ['repeat-mode', 'like-status', 'player-page-open']});
        }
        if (slider && slider !== slid) {
            // On its own: the bar's other slider is the song's position, which moves all the time.
            slid = slider;
            new MutationObserver(changed).observe(slider, {attributes: true, attributeFilter: ['value']});
        }
        if (yielded) {
            if (!media.paused) media.pause();
            return;
        }
        if (event.type === 'playing') { active = media; waiting = false; }
        if (media !== active) return;
        // Tint's bar stands in for the site's, whose buttons it presses. Without them nothing would stop the song.
        if (wearing && !bar?.querySelector('.next-button')) strange();
        if (event.type === 'waiting') waiting = true;
        if (event.type === 'timeupdate' && performance.now() - last < 1000) return;
        last = performance.now();
        const meta = navigator.mediaSession?.metadata;
        const art = meta?.artwork?.at(-1)?.src || bar?.querySelector('img')?.src || '';
        const title = meta?.title || bar?.querySelector('.title')?.textContent || '';
        const artist = meta?.artist || bar?.querySelector('.byline a')?.textContent || '';
        const link = bar?.querySelector('a[href*="watch?v="]')?.href;
        const same = title === known.title && artist === known.artist;
        // The page's address names the song only on the song's own page. Leaving that
        // page for the library doesn't make it another song.
        const id = art.match(/\/vi(?:_webp)?\/([\w-]{11})\//)?.[1] || new URL(link || location.href).searchParams.get('v') || (same && known.id) || '';
        if (!same || (known.id && id !== known.id) || (over && event.type === 'playing')) {
            turn += 1;
            over = false;
        } else if (event.type === 'ended') over = true;
        known = {id, title, artist};
        const state = media.ended ? 'ended' : media.paused ? 'paused' : waiting ? 'waiting' : 'playing';
        send({turn, state, id, art, title, artist, album: meta?.album || '', advert: advert(),
              seconds: media.currentTime, length: Number.isFinite(media.duration) ? media.duration : 0,
              seeked: event.type === 'seeked', repeat: bar?.getAttribute('repeat-mode') || '',
              like: bar?.querySelector('#like-button-renderer')?.getAttribute('like-status') || '',
              page: !!bar?.hasAttribute('player-page-open'),
              // The slider and not the sound's own level, which the site moves by
              // itself: it evens out songs that were recorded louder than others.
              volume: slider?.hasAttribute('value') ? Number(slider.getAttribute('value')) / 100 : null});
    }
    for (const name of ['playing','pause','waiting','ended','seeked','timeupdate','durationchange'])
        document.addEventListener(name, report, true);
    for (const name of ['pointerdown','keydown']) document.addEventListener(name, event => {
        if (event.isTrusted && yielded) { yielded = false; send({ready: true}); }
    }, true);
    // A page the web view had kept, shown again by Back. Tint forgot it when it went.
    addEventListener('pageshow', event => { if (event.persisted) { loaded = fresh(); active = null; } });
    // Tint's look, for a listener who wants it. What it takes away has to be here to be pressed from
    // Tint's window, and what it leaves has to be what it was written for: a site without all of these
    // has changed, and is shown as it is. Its bar isn't among them: on a playlist's page there is none until
    // something plays, and it is looked for then (`report`).
    const parts = ['ytmusic-app-layout #content.ytmusic-app', 'ytmusic-nav-bar ytmusic-search-box input', '#guide ytmusic-guide-entry-renderer'];
    const root = () => document.documentElement, places = ['/', '/explore', '/library'];
    let sheet, wearing = false, looking, guide, there;
    const place = () => location.pathname === '/' ? 0 : places.findIndex((path, at) => at > 0 && location.pathname.startsWith(path));
    const placed = () => { if (wearing && place() !== there) { there = place(); send({look: true, place: there}); } };
    const undress = () => { wearing = false; clearInterval(looking); looking = 0; there = undefined; root()?.removeAttribute('tint-look'); };
    const strange = () => { undress(); send({look: false}); };
    function dress(accent) {
        if (!sheet) {
            sheet = new CSSStyleSheet();
            sheet.replaceSync(look);
            document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
        }
        root().style.setProperty('--tint-accent', '#' + accent.toString(16).padStart(6, '0'));
        // Only the Mac's web view can be seen through.
        root().setAttribute('tint-look', mac ? 'clear' : 'solid');
        if (wearing || looking) return;
        let left = 40;
        looking = setInterval(() => {
            if (parts.every(part => document.querySelector(part))) {
                clearInterval(looking);
                looking = 0;
                wearing = true;
                // The site marks the entry of the page it shows, and moves between pages without loading any.
                if (guide !== document.querySelector('#guide')) {
                    guide = document.querySelector('#guide');
                    new MutationObserver(placed).observe(guide, {attributes: true, subtree: true, attributeFilter: ['active']});
                }
                placed();
            } else if (document.readyState === 'complete' && --left < 0) {
                strange();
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
    const control = (action, value, of) => {
        if (action === 'look') { if (value < 0) undress(); else dress(value); return; }
        if (action === 'hush') { hush(value, of); return; }
        if (action === 'go') { go(value); return; }
        if (action === 'yield') { yielded = true; active = null; player()?.pause(); return; }
        if (action === 'search') {
            document.querySelector('ytmusic-search-box input')?.focus(); return;
        }
        const media = player();
        if (!media || yielded) return;
        // Meant for a song that has since given way to another.
        if (of !== turn && ['seek', 'next', 'previous', 'like'].includes(action)) return;
        switch (action) {
            case 'play': return media.play();
            // Windows' web view has no way of its own to pause a page.
            case 'pause': media.pause(); break;
            // An advertisement plays to its end: Tint's bar must not be a way past it.
            case 'seek': if (!advert() && Number.isFinite(media.duration)) media.currentTime = value; break;
            case 'volume': media.volume = value; break;
            case 'next': case 'previous': if (!advert()) press(`.${action}-button`); break;
            case 'shuffle': press('yt-icon-button.shuffle'); break;
            case 'repeat': for (let step = 0; step < value; step++) press('yt-icon-button.repeat'); break;
            case 'like': press('#like-button-renderer #button-shape-like button'); break;
            case 'page': press('.toggle-player-page-button'); break;
        }
    };
    // On the Mac the script has a world of its own, where the page can't see this.
    // Windows' web view has one world only, so nothing is left lying in it.
    if (mac) window.tintControl = control;
    else out.addEventListener('message', event => control(...event.data));
    send({begun: true});
})();
