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
    await expect(screen.getByRole('row', 'After the Rain')).toContainText('Explicit');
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

  test('a song is put into another playlist from its menu', async ({ screen }) => {
    await screen.getByRole('switch', /^On Repeat,/).tap();
    await screen.getByRole('row', 'Dissolve').getByRole('button', 'More').tap();
    await screen.getByRole('menuitem', 'Add to playlist…').tap();
    await screen.getByRole('checkbox', 'Acoustic').tap();
    await screen.getByRole('button', 'Done').tap();
    await screen.getByRole('switch', /^Acoustic,/).tap();
    await expect(screen.getByRole('row', 'Dissolve')).toBeVisible();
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

  test('what is typed in Search goes there, the space too', async ({ desktop, screen }) => {
    for (const key of ['ControlOrMeta+f', 'i', 'n', 'Space', 'o']) await desktop.keyboard.press(key);
    await expect(screen.getByTestId('search')).toHaveValue('in o');
    await expect(screen.getByText('In Orbit').first()).toBeVisible();
    await expect(screen.getByTestId('play')).toHaveAccessibleName('Play');
  });
});
