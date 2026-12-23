import { claudeCode } from '@e2e-dev/acp';
import type { E2EConfig } from 'e2e';
import walks from './e2e.config.ts';

// What an explorer has to know beforehand, or most of what it finds is what the study makes up.
const context = `
Tint is a desktop player for Spotify. This copy of it is a study with a made-up session: it plays without a sound,
fetches nothing and sends nothing, and you may press anything in it.

How it is laid out:
- A sidebar with the library, a page beside it, and a toolbar over both with Search in its middle.
- The bar along the foot of the window is the player folded up. "Now Playing" in it, its cover, ⌘3 or a press on no
  control of it open the player; "Back to ..." in the toolbar, Escape, ⌘[ and the down arrow fold it up again.
  "Show lyrics" in the bar opens the page of the song's words.
- The "More" button of a song opens the menu a right click would. ⌘F goes to Search, Settings opens with ⌘, too.

What you can't do here, which is no defect: right-click, hover, drag, reorder by dragging, resize the window, use the
menu bar, or hear anything.

Made up on purpose, which is no defect either:
- The listener is Alex, and it is always the same evening, 20 December 2026.
- There are 12 songs, 8 artists and 10 playlists, and they come back everywhere. Pictures are stock photographs that
  have nothing to do with a name. The playlist "In the Studio" has no picture.
- Every song has the same words, and they may end before the song does.
- An artist's popular songs are their own first and then other artists'. An album is one song and then others by the
  same artist. Its year is invented. The days songs were added on are five apart. Rankings hold the same names in
  another order for each period.
- The player knows only the order of the list that was started: Shuffle and Repeat are switched, and change neither what
  the queue lists nor what comes next. In the real one all of that is Spotify's.
- An artist's releases on "Discography" are invented on their own and don't hold the albums the 12 songs are on.
- Devices says that songs play on another device, and lists this one as the active one.
- Signing in, opening a page in the browser, YouTube Music, installing an engine or an update only say that they began,
  or do nothing.

Meant to be so:
- A song's plus saves it to Liked Songs. It is a tick once Tint knows that the song is in Liked Songs or in a playlist
  of Alex's, and then opens the sheet "Add to playlist". What a playlist holds is only known once it was opened, so a
  plus can turn into a tick when one is.
- In that sheet Liked Songs stands first under "Saved in", ticked or not.
- What was typed in Search stays in the field when another page is opened or gone back to; Escape and the cross empty it.
- Taking a song out of a playlist takes out every copy of it: Spotify knows no other way.
- The song goes on by itself while it plays, and the next one follows it.

Known already:
- Tab stops at a song's row and at none of the buttons in it, and at no line of the lyrics. The arrows don't go from row to
  row: right and left are the next song and the one before, wherever no field or slider has the keyboard.
- Folding the player up with a key leaves the keyboard on the button of the bar that opens it.

What is worth reporting: a control that does nothing or something else than it says; two places that disagree about a
song, a number, a name or a state; something that is lost, stuck or covered; text that is wrong, cut off or in the wrong
language; a name for a control that says nothing to somebody who can't see it. Look at a picture of the window before you
call text broken or something invisible: what you read is what the Mac tells a screen reader, and a list only tells of
the rows near those in view. Say exactly what was pressed, in order, and what was on the screen before and after.
`;

export default {
  ...walks,
  agents: {
    // The Claude Code of whoever starts it. It is handed the app and nothing else: no files, no terminal.
    default: { executor: claudeCode({ model: 'sonnet' }), context, maxSteps: 40, maxModelCalls: 40 },
  },
} satisfies E2EConfig;
