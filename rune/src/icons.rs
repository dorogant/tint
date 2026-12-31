//! The interface's own glyphs, drawn on a 24-point square in the colour of the
//! text around them, so that the Mac and Windows show the same ones.

use rune::Icon;

macro_rules! glyph {
    ($name:ident, $path:literal) => {
        pub static $name: Icon = Icon {
            name: stringify!($name),
            view: 24.0,
            body: concat!(r#"<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d=""#, $path, r#""/>"#),
        };
    };
    ($name:ident, solid, $path:literal) => {
        pub static $name: Icon = Icon {
            name: stringify!($name),
            view: 24.0,
            body: concat!(r#"<path fill="currentColor" d=""#, $path, r#""/>"#),
        };
    };
}

glyph!(CHECK, "M5 12.5 10 17.5 19 7");
glyph!(HOME, solid, "M1 11 12 2l11 9-1.6 1.8L12 5 2.6 12.8ZM5 12l7-5.7 7 5.7v9h-5v-6h-4v6H5Z");
glyph!(STAR, solid, "M12 1 15 9 23 9 16.5 14 19 22 12 17 5 22 7.5 14 1 9 9 9Z");
glyph!(EXPLORE, "M12 3A9 9 0 1 0 12 21A9 9 0 1 0 12 3ZM15.5 8.5L13.6 13.6L8.5 15.5L10.4 10.4Z");
glyph!(ALBUMS, solid, "M3 9Q3 7 5 7H19Q21 7 21 9V20Q21 22 19 22H5Q3 22 3 20ZM5 6V4H19V6ZM7 3V1H17V3Z");
glyph!(ARTISTS, solid, "M12 2.5a4.8 4.8 0 1 1 0 9.6 4.8 4.8 0 1 1 0-9.6ZM2.5 21.5q0-7.8 9.5-7.8t9.5 7.8Z");
glyph!(STATS, solid, "M2 12h5v9H2ZM9.5 7h5v14h-5ZM17 3h5v18h-5Z");
glyph!(MUSIC, "M2 5h11M2 9h9M2 13h6M16 17V5l6-1v3l-6 1M16 17a3.5 3 0 1 1-7 0 3.5 3 0 1 1 7 0");
glyph!(PLAY, solid, "M6 4Q6 2 8 3L21 11Q22 12 21 13L8 21Q6 22 6 20Z");
glyph!(
    PAUSE,
    solid,
    "M5 4Q5 3 6 3H9Q10 3 10 4V20Q10 21 9 21H6Q5 21 5 20ZM14 4Q14 3 15 3H18Q19 3 19 4V20Q19 21 18 21H15Q14 21 14 20Z"
);
glyph!(PREV, solid, "M1 12 12 5v14Zm11 0 11-7v14Z");
glyph!(NEXT, solid, "M23 12 12 5v14ZM12 12 1 5v14Z");
glyph!(SHUFFLE, "M2 6h3c6 0 7 12 13 12h4m-3-3 3 3-3 3M2 18h3q2 0 4-3m6-7q1-2 3-2h4m-3-3 3 3-3 3");
glyph!(REPEAT, "M3 12q0-6 6-6h11l-3-3m3 3-3 3m4 3q0 6-6 6H4l3-3m-3 3 3 3");
glyph!(REPEAT_ONE, "M3 12q0-6 6-6h11l-3-3m3 3-3 3m4 3q0 6-6 6H4l3-3m-3 3 3 3M10.5 11l2-1.5V15");
glyph!(VOLUME, "M3 9h4l5-4v14l-5-4H3ZM16 8q3 4 0 8m3-11q6 7 0 14");
glyph!(MUTED, "M3 9h4l5-4v14l-5-4H3ZM16 9l5 6m0-6-5 6");
glyph!(UP, "M5 15l7-7 7 7");
glyph!(CLOCK, "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M12 6v6l-4 2");
glyph!(PENCIL, "M4 20l1-5L16 4l4 4L9 19l-5 1ZM13 7l4 4");
glyph!(PIN, "M6 3h12l-3 3v5l4 4H5l4-4V6l-3-3ZM12 15v7");
glyph!(BACK, "M15 5l-7 7 7 7");
glyph!(FORWARD, "M9 5l7 7-7 7");
glyph!(DOWN, "M5 9l7 7 7-7");
glyph!(SEARCH, "M17 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0m-2 5 6 6");
glyph!(WAVES, "M2 10v4m4-8v12m4-15v18m4-14v10m4-12v14m4-10v6");
// A picture with a wave across it: what lies behind the window.
glyph!(
    BACKDROP,
    "M5.5 4h13q3 0 3 3v10q0 3-3 3h-13q-3 0-3-3V7q0-3 3-3ZM2.8 15.6c3-4.2 5.9-4.2 9.2-1.3s6.2 2.8 9.2-1.2M17.4 8.6a1.3 1.3 0 1 1-2.6 0 1.3 1.3 0 1 1 2.6 0"
);
glyph!(QUEUE, "M8 5h13M8 12h13M8 19h13M3 5h.3M3 12h.3M3 19h.3");
glyph!(GRID, "M4 4h6v6H4ZM14 4h6v6h-6ZM4 14h6v6H4ZM14 14h6v6h-6Z");
glyph!(
    DEVICE,
    "M4 3Q4 2 5 2H19Q20 2 20 3V21Q20 22 19 22H5Q4 22 4 21ZM16 15a4 4 0 1 1-8 0 4 4 0 1 1 8 0M13 6.5a1 1 0 1 1-2 0 1 1 0 1 1 2 0"
);
glyph!(PALETTE, "M12 3a9 9 0 0 0 0 18c4 0-1-6 4-6h2c7 0 4-12-6-12ZM7 10v.6m5-4v.6m5 1.4v.6");
// Six teeth, each the first one turned by 60 degrees about the middle: placed by eye they stood crooked.
glyph!(
    SETTINGS,
    "M9.5 4.82L10.32 2.04 13.68 2.04 14.5 4.82A7.6 7.6 0 0 1 16.97 6.25L19.78 5.56 21.47 8.48 19.47 10.58A7.6 7.6 0 0 1 19.47 13.42L21.47 15.52 19.78 18.44 16.97 17.75A7.6 7.6 0 0 1 14.5 19.18L13.68 21.96 10.32 21.96 9.5 19.18A7.6 7.6 0 0 1 7.03 17.75L4.22 18.44 2.53 15.52 4.53 13.42A7.6 7.6 0 0 1 4.53 10.58L2.53 8.48 4.22 5.56 7.03 6.25A7.6 7.6 0 0 1 9.5 4.82ZM15.3 12a3.3 3.3 0 1 1-6.6 0 3.3 3.3 0 1 1 6.6 0"
);
glyph!(ADD, "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M8 12h8m-4-4v8");
glyph!(SAVED, "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M8 12l3 3 5-6");
glyph!(UPDATE, "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M12 7.5v8.5m-4-3.7 4 4 4-4");
glyph!(CAPTION, "M5 3h14q3 0 3 3v9q0 3-3 3h-8l-5 4v-4q-4 0-4-3V6q0-3 3-3ZM9 8v3l-1 2m7-5v3l-1 2");
glyph!(SCREEN, "M2 4h20v14H2ZM9 21h6");
glyph!(PHONE, "M8 2h8q2 0 2 2v16q0 2-2 2H8q-2 0-2-2V4q0-2 2-2ZM11 19h2");
glyph!(CAR, "M3 11l3-6h12l3 6v7H3ZM3 11h18M6 14.5h2m8 0h2M5 18v2m14-2v2");
glyph!(SORT, "M7 3v18m-4-14 4-4 4 4m6-4v18m-4-4 4 4 4-4");
// The sidebar's panel, and which way a press sends its edge.
glyph!(FOLD, "M5 4h14q2 0 2 2v12q0 2-2 2H5q-2 0-2-2V6q0-2 2-2ZM9 4v16M16.5 9l-3 3 3 3");
glyph!(UNFOLD, "M5 4h14q2 0 2 2v12q0 2-2 2H5q-2 0-2-2V6q0-2 2-2ZM9 4v16M13.5 9l3 3-3 3");
glyph!(SPARKLES, solid, "M10 3Q10 12 19 12Q10 12 10 21Q10 12 1 12Q10 12 10 3ZM19 1Q19 5 23 5Q19 5 19 9Q19 5 15 5Q19 5 19 1Z");
glyph!(PERSON, "M16 8a4 4 0 1 1-8 0 4 4 0 1 1 8 0M4 21q0-7 8-7t8 7");
glyph!(INFO, "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M12 11v5.5M12 7.5v.1");
glyph!(ALERT, "M12 3 22 20H2ZM12 10v4.5M12 17.4v.2");
glyph!(LOCK, "M6 11h12q1 0 1 1v8q0 1-1 1H6q-1 0-1-1v-8q0-1 1-1ZM8 11V7.5a4 4 0 0 1 8 0V11");
glyph!(CLOSE, "M6 6l12 12M18 6 6 18");
glyph!(PLUS, "M12 5v14M5 12h14");
glyph!(MORE, solid, "M7 12a2 2 0 1 1-4 0 2 2 0 1 1 4 0M14 12a2 2 0 1 1-4 0 2 2 0 1 1 4 0M21 12a2 2 0 1 1-4 0 2 2 0 1 1 4 0");
glyph!(COPY, "M9 9h11v12H9ZM5 15H4V3h11v2");
glyph!(UNDO, "M8 4 3 9l5 5M3 9h11a6 6 0 0 1 0 12H9");
glyph!(REDO, "M16 4l5 5-5 5M21 9H10a6 6 0 0 0 0 12h5");
glyph!(TUNE, "M3 6h9m6 0h3M18 6a3 3 0 1 1-6 0 3 3 0 1 1 6 0M3 12h1m6 0h11M10 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0M3 18h7m6 0h5M16 18a3 3 0 1 1-6 0 3 3 0 1 1 6 0");
// One for each live background (`visuals::kinds`).
glyph!(SWELL, "M2 7q5-5 10 0t10 0M2 12.5q5-5 10 0t10 0M2 18q5-5 10 0t10 0");
glyph!(SLATS, "M2.5 11l5 10M4.5 3l9 18M10.5 3l9 18M16.5 3l5 10");
glyph!(SWIRL, "M12 12a2 2 0 0 1 4 0 4.5 4.5 0 0 1-9 0 7 7 0 0 1 14 0 9.5 9.5 0 0 1-9.5 9.5A9.5 9.5 0 0 1 3 17");
glyph!(LAMPS, "M5 3 2 20M5 3l9 17M19 3l-9 17M19 3l3 17");
glyph!(SIDE_WINDOW, "M8.5 5H19q2.5 0 2.5 2.5V16q0 2.5-2.5 2.5H4.8q-2.6 0-1.9-2.4l2-8.2Q5.6 5 8.5 5ZM9 9.2v2M14.6 11.8v2.4M18 8.6v.8M8.6 15v.4M13 7.9v.1");
glyph!(CARRIAGE, "M8 2.5h8q4 0 4 4v7q0 4-4 4H8q-4 0-4-4v-7q0-4 4-4ZM4 10.5h16M8 14v.4M16 14v.4M8 17.5l-3 4M16 17.5l3 4");
glyph!(PLATE, "M5 3h14q2 0 2 2v14q0 2-2 2H5q-2 0-2-2V5q0-2 2-2ZM4 4q8 9 16 0M4 20q8-9 16 0");
glyph!(SHADE, solid, "M12 2a10 10 0 1 1 0 20 10 10 0 1 1 0-20ZM12 4v16a8 8 0 0 0 0-16Z");

// What a hand does to the glass behind an album (`preferences::behind`), and that glass with an album before it.
glyph!(RIBBED, "M4.5 11h8q1.5 0 1.5 1.5v7q0 1.5-1.5 1.5h-8Q3 21 3 19.5v-7Q3 11 4.5 11ZM5 3v4M10 3v4M15 3v4M20 3v18");
glyph!(CREST, "M3 3v18M8.5 3c0 5 4 5.5 4 9s-4 4-4 9M14 3c0 5 4 5.5 4 9s-4 4-4 9M21 3v18");
glyph!(PLUCKED, "M3 2v20M21 2v20M12 2q7.5 10 0 20M12 2q-7.5 10 0 20");
glyph!(SPLIT, "M11 5 18 18H4ZM1.5 13l5-2M15 11l7.5-1M16.2 13.5l6.3 1");
glyph!(LAID, "M3.5 3.5h7v7h-7ZM13.5 3.5h7v7h-7ZM3.5 13.5h7v7h-7ZM15.2 15.2h3.6v3.6h-3.6Z");
glyph!(SWIMS, "M2.5 12C6 6.5 12 6 17 12 12 18 6 17.5 2.5 12ZM17 12l4.5-4.5v9ZM7.2 11v.4");
glyph!(LOOKS_OUT, "M4 4h9q1 0 1 1v14q0 1-1 1H4q-1 0-1-1V5q0-1 1-1ZM14 5a7 7 0 0 1 0 14M14 9.8a2.2 2.2 0 0 1 0 4.4");
