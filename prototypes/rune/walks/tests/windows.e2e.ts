import { describe, test } from '@e2e-dev/desktop';
import { expect } from 'e2e';

// What is Windows' own: the window's buttons stand on Tint's toolbar, there is no menu bar, and Ctrl is what ⌘ is on a
// Mac. A button that can be on is a button here and a panel a window, where a Mac calls them a switch and a dialog.
describe('a window on Windows', { platforms: ['windows'] }, () => {
  test.beforeEach(async ({ app }) => {
    await app.open();
  });

  test('has its three buttons, and the middle one changes with it', async ({ screen }) => {
    for (const name of ['Minimize', 'Maximize', 'Close']) await expect(screen.getByRole('button', name).last()).toBeVisible();
    await screen.getByTestId('rune-caption-maximize').tap();
    await expect(screen.getByTestId('rune-caption-maximize')).toHaveAccessibleName('Restore');
    await expect(screen.getByRole('heading', 'Good evening, Alex')).toBeVisible();
    await screen.getByTestId('rune-caption-maximize').tap();
    await expect(screen.getByTestId('rune-caption-maximize')).toHaveAccessibleName('Maximize');
  });

  test('closes with its button', async ({ context, screen }) => {
    await screen.getByTestId('rune-caption-close').tap();
    await expect.poll(async () => (await context.screens()).length).toBe(0);
  });

  test('fills the screen with F11, without its buttons, and is back with it', async ({ screen }) => {
    await screen.keyboard.press('F11');
    await expect(screen.getByTestId('rune-caption-close')).toBeHidden();
    await expect(screen.getByTestId('play')).toBeVisible();
    await screen.keyboard.press('F11');
    await expect(screen.getByTestId('rune-caption-close')).toBeVisible();
  });

  test('puts its buttons away with the controls in TV mode', async ({ screen }) => {
    await screen.getByTestId('bar-open').tap();
    await screen.getByRole('button', 'Hide controls').tap();
    await expect(screen.getByTestId('rune-caption-close')).toBeHidden();
    await screen.keyboard.press('Escape');
    await expect(screen.getByTestId('rune-caption-close')).toBeVisible();
  });

  test('says Ctrl where it names a key, and ⌘ nowhere', async ({ screen }) => {
    await expect(screen.getByText('Ctrl+2')).toBeVisible();
    const pages = { 'songs-link': 'Liked Songs', 'albums-link': 'Albums', 'artists-link': 'Artists', 'stats-link': 'Stats', 'playlist-3': 'On Repeat', 'home-link': 'Good evening, Alex' };
    for (const [link, heading] of Object.entries(pages)) {
      await screen.getByTestId(link).tap();
      await screen.getByRole('heading', heading).first().waitFor();
      await expect(screen.getByText(/⌘|\bMac\b/)).toHaveCount(0);
    }
    const panels = { 'tool-visuals': 'Live background', 'tool-appearance': 'Appearance', 'tool-queue': 'Queue', 'tool-devices': 'Devices' };
    for (const [tool, panel] of Object.entries(panels)) {
      await screen.getByTestId(tool).tap();
      await screen.getByRole('window', panel).waitFor();
      await expect(screen.getByText(/⌘|\bMac\b/)).toHaveCount(0);
    }
  });

  test('names no Mac on any page of Settings', async ({ screen }) => {
    await screen.getByTestId('tool-settings').tap();
    for (const page of ['background', 'playback', 'equalizer', 'appearance', 'account', 'about', 'visualizer']) {
      await screen.getByTestId(`settings-${page}`).tap();
      await screen.getByTestId(`settings-page-${page}`).waitFor();
      await expect(screen.getByText(/⌘|\bMac\b|macOS|Finder|menu bar/)).toHaveCount(0);
    }
  });
});

describe('the keyboard on Windows', { platforms: ['windows'] }, () => {
  test.beforeEach(async ({ app }) => {
    await app.open();
  });

  test('Escape closes one thing at a time', async ({ screen }) => {
    await screen.getByTestId('bar-open').tap();
    // The bar and its buttons go while the player opens.
    await expect(screen.getByRole('button', 'Back to Home')).toBeVisible();
    await screen.getByTestId('tool-queue').tap();
    await expect(screen.getByRole('window', 'Queue')).toBeVisible();
    await screen.keyboard.press('Escape');
    await expect(screen.getByRole('window', 'Queue')).toBeHidden();
    await expect(screen.getByRole('button', 'Back to Home')).toBeVisible();
    await screen.keyboard.press('Escape');
    await expect(screen.getByRole('button', 'Back to Home')).toBeHidden();
  });

  test('Escape leaves Settings, and the page under it is as it was', async ({ screen }) => {
    await screen.getByTestId('playlist-3').tap();
    await screen.getByTestId('tool-settings').tap();
    await expect(screen.getByRole('window', 'Settings')).toBeVisible();
    await screen.keyboard.press('Escape');
    await expect(screen.getByRole('window', 'Settings')).toBeHidden();
    await expect(screen.getByRole('heading', 'On Repeat').first()).toBeVisible();
  });

  test('a menu of Windows’ own is walked with the arrows and Return', { tags: ['keyboard'] }, async ({ screen }) => {
    await screen.getByRole('button', 'Sort by: Recents').tap();
    await screen.getByRole('menuitem', 'Alphabetical').waitFor();
    await screen.keyboard.press('ArrowDown');
    await screen.keyboard.press('ArrowDown');
    await screen.keyboard.press('Enter');
    await expect(screen.getByRole('button', 'Sort by: Alphabetical')).toBeVisible();
  });

  test('a menu of Windows’ own is left with Escape, and nothing has changed', async ({ screen }) => {
    await screen.getByRole('button', 'Sort by: Recents').tap();
    await screen.getByRole('menuitem', 'Alphabetical').waitFor();
    await screen.keyboard.press('Escape');
    await expect(screen.getByRole('button', 'Sort by: Recents')).toBeVisible();
    await screen.getByTestId('albums-link').tap();
    await expect(screen.getByRole('heading', 'Albums').first()).toBeVisible();
  });
});

describe('the fields on Windows', { platforms: ['windows'] }, () => {
  test.beforeEach(async ({ app }) => {
    await app.open();
  });

  test('take letters of every kind, and give them up again', async ({ screen }) => {
    const field = screen.getByTestId('search');
    for (const words of ['Ґанок', 'émigré', '日本語', '🎧 rain', `<b>'"&\\`, 'x'.repeat(256)]) {
      await field.fill(words);
      await expect(field).toHaveValue(words);
    }
    await field.fill('');
    await expect(field).toHaveValue('');
    await expect(screen.getByTestId('search-nothing')).toBeHidden();
  });

  test('take what is typed key by key, and Backspace, Delete, Home and End in it', async ({ screen }) => {
    await screen.keyboard.press('f');
    await screen.keyboard.type('orbit');
    await expect(screen.getByTestId('search')).toHaveValue('orbit');
    for (const key of ['Backspace', 'Home', 'Delete', 'End', 's']) await screen.keyboard.press(key);
    await expect(screen.getByTestId('search')).toHaveValue('rbis');
    await screen.keyboard.press('Escape');
    await expect(screen.getByTestId('search')).toHaveValue('');
  });

  test('a playlist’s name of three hundred letters makes a playlist', async ({ screen }) => {
    await screen.getByRole('button', 'New playlist').tap();
    await screen.getByRole('textbox', 'Name of the playlist').fill('Дуже довга назва '.repeat(18).trim());
    await screen.getByRole('button', 'Create').tap();
    await expect(screen.getByRole('button', /^Дуже довга назва/).first()).toBeVisible();
  });
});

// A key together with Ctrl goes only to the window in front, through the real keyboard.
describe('Ctrl on Windows', { platforms: ['windows'], tags: ['keyboard'] }, () => {
  test.beforeEach(async ({ app }) => {
    await app.open();
  });

  test('leads where the menu bar does on a Mac', async ({ screen }) => {
    await screen.keyboard.press('Control+2');
    await expect(screen.getByRole('button', 'Sign in to YouTube Music')).toBeVisible();
    await screen.keyboard.press('Control+1');
    await expect(screen.getByRole('heading', 'Good evening, Alex')).toBeVisible();
    await screen.keyboard.press('Control+3');
    await expect(screen.getByRole('button', 'Back to Home')).toBeVisible();
    await screen.keyboard.press('Control+4');
    await expect(screen.getByTestId('lyrics-words')).toBeVisible();
    await screen.keyboard.press('Control+1');
    await screen.keyboard.press('Control+u');
    await expect(screen.getByRole('window', 'Queue')).toBeVisible();
    await screen.keyboard.press('Control+,');
    await expect(screen.getByRole('window', 'Settings')).toBeVisible();
  });

  test('and the arrows are the songs and the volume', async ({ screen }) => {
    await screen.keyboard.press('Control+ArrowRight');
    await expect(screen.getByTestId('bar-title')).toContainText('Radio Silence');
    await screen.keyboard.press('Control+ArrowLeft');
    await expect(screen.getByTestId('bar-title')).toContainText('Slow Motion');
    await expect(screen.getByRole('slider', 'Volume')).toHaveValue(/^60\b/);
    await screen.keyboard.press('Control+ArrowUp');
    await expect(screen.getByRole('slider', 'Volume')).toHaveValue(/^70\b/);
    await screen.keyboard.press('Control+ArrowDown');
    await screen.keyboard.press('Control+ArrowDown');
    await expect(screen.getByRole('slider', 'Volume')).toHaveValue(/^50\b/);
  });

  test('and S shuffles, R repeats', async ({ screen }) => {
    await screen.keyboard.press('Control+s');
    await expect(screen.getByRole('button', { name: /^Shuffle/, pressed: true })).toBeVisible();
    await screen.keyboard.press('Control+r');
    await expect(screen.getByTestId('repeat')).not.toHaveAccessibleName('Repeat off');
  });

  test('Alt and the left arrow lead back, and so does Ctrl and [', async ({ screen }) => {
    for (const back of ['Alt+ArrowLeft', 'Control+[']) {
      await screen.getByTestId('playlist-3').tap();
      await screen.getByRole('heading', 'On Repeat').first().waitFor();
      await screen.keyboard.press(back);
      await expect(screen.getByRole('heading', 'Good evening, Alex')).toBeVisible();
    }
  });

  test('works in a field as in every other of Windows’', async ({ screen }) => {
    const field = screen.getByTestId('search');
    await screen.keyboard.press('Control+f');
    await screen.keyboard.type('slow motion two');
    await screen.keyboard.press('Control+Backspace');
    await expect(field).toHaveValue('slow motion ');
    await screen.keyboard.press('Control+ArrowLeft');
    await screen.keyboard.type('x');
    await expect(field).toHaveValue('slow xmotion ');
    await screen.keyboard.press('Control+a');
    await screen.keyboard.press('Backspace');
    await expect(field).toHaveValue('');
    await screen.keyboard.press('Control+z');
    await expect(field).toHaveValue('slow xmotion ');
  });
});
