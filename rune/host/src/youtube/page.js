// The site's page as Tint hears it and presses it: the bridge in `YouTubePage.swift`,
// with what two web views and a count of songs need. It runs before anything of the
// page's own, in the main frame, on the site itself and nowhere else.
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
        send({turn, state, id, art, title, artist, album: meta?.album || '',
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
    const control = (action, value, of) => {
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
})();
