import { describe, test } from '@e2e-dev/desktop';
import { expect } from 'e2e';

describe('the library', () => {
  test.beforeEach(async ({ app }) => {
    await app.open();
  });

  test.each([
    ['Songs', 'Liked Songs'],
    ['Albums', 'Albums'],
    ['Artists', 'Artists'],
    ['Stats', 'Stats'],
    [/^Night Drive,/, 'Night Drive'],
  ])('%s opens from the sidebar', async (name, heading, { screen }) => {
    await screen.getByRole('switch', name).tap();
    await expect(screen.getByRole('heading', heading).first()).toBeVisible();
    await expect(screen.getByRole('heading', 'Good evening, Alex')).toBeHidden();
  });

  test('the sidebar folds to covers that open what they are of', async ({ screen }) => {
    await expect(screen.getByRole('heading', 'Your Library')).toBeVisible();
    await screen.getByRole('button', 'Fold the sidebar').tap();
    await expect(screen.getByRole('heading', 'Your Library')).toBeHidden();
    await screen.getByRole('switch', /^On Repeat,/).tap();
    await expect(screen.getByRole('heading', 'On Repeat').first()).toBeVisible();
    await screen.getByRole('button', 'Open the sidebar').tap();
    await expect(screen.getByRole('heading', 'Your Library')).toBeVisible();
  });

  test('only the owner can change a playlist cover', async ({ screen }) => {
    const change = screen.getByRole('button', 'Change cover');
    await screen.getByRole('switch', /^On Repeat,/).tap();
    await expect(change).toBeVisible();
    await screen.getByRole('switch', /^Night Drive,/).tap();
    await expect(screen.getByRole('heading', 'Night Drive').first()).toBeVisible();
    // The cover flies to its place first, and has no button for the second that takes: hidden would hold for anybody.
    await new Promise((landed) => setTimeout(landed, 2500));
    await expect(change).toBeHidden();
  });

  // The tests answer for the system, which said no to every pick until Rune was built with its dialogs.
  test('a press on the cover opens the system\'s own window for a picture', async ({ screen }) => {
    await screen.getByRole('switch', /^On Repeat,/).tap();
    await screen.getByRole('button', 'Change cover').tap();
    const cancel = screen.getByRole('button', 'Cancel');
    await expect(cancel).toBeVisible();
    await expect(screen.getByText("Couldn't open the file picker.")).toBeHidden();
    await cancel.tap();
    await expect(cancel).toBeHidden();
  });

  test('the library is narrowed down, looked through and sorted', async ({ screen }) => {
    await screen.getByTestId('library-albums').tap();
    await expect(screen.getByRole('switch', /^On Repeat,/)).toBeHidden();
    await screen.getByTestId('library-albums').tap();
    await expect(screen.getByRole('switch', /^On Repeat,/)).toBeVisible();
    await screen.getByRole('button', 'Find in Your Library').tap();
    await screen.getByRole('textbox', 'Find in Your Library').fill('night');
    await expect(screen.getByRole('switch', /^Night Drive,/)).toBeVisible();
    await expect(screen.getByRole('switch', /^On Repeat,/)).toBeHidden();
    await screen.getByTestId('library-close').tap();
    await screen.getByRole('button', 'Sort by: Recents').tap();
    await screen.getByRole('menuitem', 'Alphabetical').tap();
    await expect(screen.getByRole('button', 'Sort by: Alphabetical')).toBeVisible();
  });

  test('a playlist is made in the sidebar', async ({ screen }) => {
    await screen.getByRole('button', 'New playlist').tap();
    await screen.getByRole('textbox', 'Name of the playlist').fill('Rainy days');
    await screen.getByRole('button', 'Create').tap();
    await screen.getByRole('switch', /^Rainy days,/).tap();
    await expect(screen.getByRole('heading', 'Rainy days').first()).toBeVisible();
  });

  test('a playlist is given another name on its page', async ({ screen }) => {
    await screen.getByRole('switch', /^On Repeat,/).tap();
    await screen.getByRole('button', 'Rename').tap();
    await screen.getByRole('textbox', 'Name of the playlist').fill('Rainy days');
    await screen.getByRole('button', 'Save').tap();
    await expect(screen.getByRole('heading', 'Rainy days').first()).toBeVisible();
    await expect(screen.getByRole('switch', /^Rainy days,/)).toBeVisible();
    await expect(screen.getByRole('switch', /^On Repeat,/)).toBeHidden();
  });

  test('a song of a playlist plays', async ({ screen }) => {
    await screen.getByRole('switch', /^On Repeat,/).tap();
    await screen.getByRole('row', 'After the Rain').tap();
    await expect(screen.getByTestId('bar-title')).toContainText('After the Rain');
    await expect(screen.getByTestId('play')).toHaveAccessibleName('Pause');
    // The page's own button pauses it as well.
    await screen.getByTestId('collection-play').tap();
    await expect(screen.getByTestId('play')).toHaveAccessibleName('Play');
    await screen.getByTestId('collection-play').tap();
    await expect(screen.getByTestId('collection-play')).toHaveAccessibleName('Pause');
    // Said as well as drawn.
    await expect(screen.getByRole('row', 'After the Rain').getByRole('image', 'Playing')).toBeVisible();
    await expect(screen.getByRole('row', 'After the Rain').getByRole('image', 'Explicit')).toBeVisible();
  });

  test('a playlist is shuffled on its page until it is pressed again or another list plays', async ({ screen }) => {
    const [there, everywhere] = [screen.getByTestId('collection-shuffle'), screen.getByTestId('shuffle')];
    await screen.getByRole('switch', /^On Repeat,/).tap();
    await there.tap();
    await expect(there).toBeChecked();
    await expect(everywhere).toBeChecked();
    await there.tap();
    await expect(everywhere).not.toBeChecked();
    // The song goes on, and it is still this playlist's.
    await expect(screen.getByTestId('collection-play')).toHaveAccessibleName('Pause');
    await there.tap();
    await expect(everywhere).toBeChecked();
    await screen.getByRole('switch', 'Songs').tap();
    await expect(there).not.toBeChecked();
    await screen.getByRole('row').first().tap();
    await expect(everywhere).not.toBeChecked();
  });

  test('a playlist is paused where it was started, on Home and in the sidebar', async ({ screen }) => {
    await screen.getByTestId('tile-play-3').tap();
    await expect(screen.getByTestId('play')).toHaveAccessibleName('Pause');
    await expect(screen.getByTestId('tile-play-3')).toHaveAccessibleName('Pause On Repeat');
    await screen.getByTestId('tile-play-3').tap();
    await expect(screen.getByTestId('play')).toHaveAccessibleName('Play');
    await screen.getByTestId('playlist-3-play').tap();
    await expect(screen.getByTestId('play')).toHaveAccessibleName('Pause');
    // It was only paused: the page is Home still.
    await expect(screen.getByRole('heading', 'Good evening, Alex')).toBeVisible();
  });

  test('a playlist is searched through', async ({ screen }) => {
    await screen.getByRole('switch', /^On Repeat,/).tap();
    await screen.getByRole('textbox', 'Find in playlist').fill('rain');
    await expect(screen.getByRole('row', 'After the Rain')).toBeVisible();
    await expect(screen.getByRole('row', 'Everything in Waves')).toBeHidden();
  });

  test('a playlist is put in another order', async ({ screen }) => {
    await screen.getByRole('switch', /^On Repeat,/).tap();
    await screen.getByRole('button', 'Sort by: Custom order').tap();
    await screen.getByRole('menuitem', 'Title').tap();
    await expect(screen.getByRole('button', 'Sort by: Title')).toBeVisible();
    await expect(screen.getByRole('row').first()).toContainText('After the Rain');
  });

  test('a song is lined up from its menu', async ({ screen }) => {
    await screen.getByRole('switch', /^On Repeat,/).tap();
    await screen.getByRole('row', 'Dissolve').getByRole('button', 'More').tap();
    await screen.getByRole('menuitem', 'Add to Queue').tap();
    await screen.getByRole('button', 'Queue').tap();
    // It is further down in there anyway. Lined up it comes next.
    await expect(screen.getByTestId('queue-0')).toContainText('Dissolve');
  });

  test('a song is put into another playlist from its menu, and taken out there', async ({ screen }) => {
    await screen.getByRole('switch', /^On Repeat,/).tap();
    await screen.getByRole('row', 'Dissolve').getByRole('button', 'More').tap();
    await screen.getByRole('menuitem', 'Add to playlist…').tap();
    await screen.getByRole('checkbox', 'Acoustic').tap();
    await screen.getByRole('button', 'Done').tap();
    await screen.getByRole('switch', /^Acoustic,/).tap();
    await expect(screen.getByText(/ · 6 songs · /)).toBeVisible();
    await screen.getByRole('row', 'Dissolve').getByRole('button', 'More').tap();
    await screen.getByRole('menuitem', 'Remove from this playlist').tap();
    // Not that the row is gone: nothing of the page is there while the menu is open, and the walk is faster than the menu.
    await expect(screen.getByText(/ · 5 songs · /)).toBeVisible();
    await expect(screen.getByRole('row', 'Dissolve')).toHaveCount(0);
  });

  test('an album is taken out of the library on its page and saved again', async ({ screen }) => {
    await screen.getByRole('switch', 'Albums').tap();
    await screen.getByTestId('album-0').tap();
    await screen.getByRole('switch', 'Remove from Library').tap();
    await screen.getByRole('switch', 'Save to Library').tap();
    await expect(screen.getByRole('switch', 'Remove from Library')).toBeVisible();
  });

  test('an artist is let go on their page and followed again', async ({ screen }) => {
    await screen.getByRole('switch', 'Artists').tap();
    await expect(screen.getByTestId('artists-count')).toContainText('7 artists');
    await screen.getByRole('button', 'Mira Vale').first().tap();
    await expect(screen.getByTestId('collection-follow')).toHaveAccessibleName('Following');
    await screen.getByTestId('collection-follow').tap();
    await expect(screen.getByTestId('collection-follow')).toHaveAccessibleName('Follow');
    await screen.getByTestId('collection-follow').tap();
    await expect(screen.getByTestId('collection-follow')).toHaveAccessibleName('Following');
    await screen.getByRole('button', 'Back').tap();
    await expect(screen.getByTestId('artists-count')).toContainText('7 artists');
    await expect(screen.getByRole('button', 'Mira Vale').first()).toBeVisible();
  });

  test('an artist leads to others like them, and Back again', async ({ screen }) => {
    await screen.getByRole('switch', 'Artists').tap();
    await screen.getByRole('button', 'Mira Vale').first().tap();
    await screen.getByTestId('shelf-0-all').tap();
    await expect(screen.getByRole('heading', 'Fans also like')).toBeVisible();
    await screen.getByTestId('alike-1').tap();
    await expect(screen.getByRole('heading', 'Low Season').first()).toBeVisible();
    await screen.getByRole('button', 'Back').tap();
    await expect(screen.getByTestId('alike-1')).toBeVisible();
  });

  test('a search leads to an artist, and Back to what was found', async ({ screen }) => {
    await screen.getByRole('textbox', 'Search').fill('Vale');
    await screen.getByRole('button', 'Mira Vale').tap();
    await screen.getByRole('heading', 'Popular').waitFor();
    await screen.getByRole('button', 'Back').tap();
    await expect(screen.getByRole('button', 'Mira Vale')).toBeVisible();
    await expect(screen.getByRole('textbox', 'Search')).toHaveValue('Vale');
  });

  test('a song that was found leads to its album, from its menu', async ({ screen }) => {
    await screen.getByRole('textbox', 'Search').fill('in orbit');
    await screen.getByRole('row', 'In Orbit').getByRole('button', 'More').tap();
    await screen.getByRole('menuitem', 'Go to Album').tap();
    await expect(screen.getByRole('heading', 'Satellite').first()).toBeVisible();
  });

  // Only a Mac has a menu bar, and with it keys that a menu in the window doesn't take.
  test('a song’s menu goes with the page it was opened on', { platforms: ['macos'] }, async ({ desktop, screen }) => {
    await screen.getByRole('switch', /^On Repeat,/).tap();
    await screen.getByRole('row', 'Dissolve').getByRole('button', 'More').tap();
    await expect(screen.getByRole('menuitem', 'Add to Queue')).toBeVisible();
    await desktop.keyboard.press('Meta+[');
    await expect(screen.getByRole('heading', 'Good evening, Alex')).toBeVisible();
    await expect(screen.getByRole('menuitem', 'Add to Queue')).toBeHidden();
  });

  test('an artist’s releases are narrowed down and searched, and Back finds them so', async ({ screen }) => {
    await screen.getByRole('switch', 'Artists').tap();
    await screen.getByRole('button', 'Mira Vale').first().tap();
    await screen.getByTestId('releases-all').tap();
    await expect(screen.getByText(/^64 releases$/)).toBeVisible();
    await screen.getByRole('switch', 'Compilations').tap();
    await expect(screen.getByText(/^4 releases$/)).toBeVisible();
    await screen.getByRole('textbox', 'Find a release').fill('volume 2');
    await expect(screen.getByRole('button', 'The Best of Mira Vale, Volume 3')).toBeHidden();
    await screen.getByRole('button', 'The Best of Mira Vale, Volume 2').tap();
    await expect(screen.getByRole('textbox', 'Find a release')).toBeHidden();
    await screen.getByRole('button', 'Back').tap();
    await expect(screen.getByRole('textbox', 'Find a release')).toHaveValue('volume 2');
    await expect(screen.getByRole('switch', 'Compilations')).toBeChecked();
  });

  test('what was opened from a search is found again without it, until it is taken out', async ({ screen }) => {
    await screen.getByRole('textbox', 'Search').fill('Vale');
    await screen.getByRole('button', 'Mira Vale').tap();
    await screen.getByRole('heading', 'Popular').waitFor();
    await screen.getByRole('button', 'Back').tap();
    await screen.getByRole('button', 'Clear search').tap();
    await screen.getByRole('button', 'Mira Vale, Artist').tap();
    await screen.getByRole('heading', 'Popular').waitFor();
    await screen.getByRole('button', 'Back').tap();
    await screen.getByRole('button', 'Remove Mira Vale from recent searches').tap();
    await expect(screen.getByRole('button', 'Mira Vale, Artist')).toBeHidden();
  });

  test('what is typed in Search goes there, the space too', async ({ desktop, screen }) => {
    for (const key of ['ControlOrMeta+f', 'i', 'n', 'Space', 'o']) await desktop.keyboard.press(key);
    await expect(screen.getByTestId('search')).toHaveValue('in o');
    await expect(screen.getByText('In Orbit').first()).toBeVisible();
    await expect(screen.getByTestId('play')).toHaveAccessibleName('Play');
  });
});
