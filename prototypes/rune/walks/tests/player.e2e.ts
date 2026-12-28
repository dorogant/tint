import { describe, test } from '@e2e-dev/desktop';
import { expect } from 'e2e';

describe('the player', () => {
  test.beforeEach(async ({ app }) => {
    await app.open();
  });

  test('opens out of the bar, and Back leads to the page it was opened over', async ({ screen }) => {
    await screen.getByRole('switch', /^On Repeat,/).tap();
    await screen.getByRole('heading', 'On Repeat').waitFor();
    await screen.getByTestId('bar-open').tap();
    await screen.getByRole('button', 'Back to On Repeat').tap();
    await expect(screen.getByRole('heading', 'On Repeat')).toBeVisible();
    await expect(screen.getByRole('button', 'Now Playing').first()).toBeVisible();
  });

  test('opens from the cover in the bar', async ({ screen }) => {
    await screen.getByTestId('open-player').tap();
    await expect(screen.getByRole('button', 'Back to Home')).toBeVisible();
    await expect(screen.getByRole('heading', 'Slow Motion')).toBeVisible();
  });

  test('opens with ⌘3', async ({ desktop, screen }) => {
    await desktop.keyboard.press('ControlOrMeta+3');
    await expect(screen.getByRole('button', 'Back to Home')).toBeVisible();
  });

  test('folds up with Escape', async ({ desktop, screen }) => {
    await screen.getByTestId('bar-open').tap();
    await screen.getByRole('button', 'Back to Home').waitFor();
    await desktop.keyboard.press('Escape');
    await expect(screen.getByTestId('bar-open')).toBeVisible();
    await expect(screen.getByRole('button', 'Back to Home')).toBeHidden();
  });

  test('has the words beside the cover, or not', async ({ screen }) => {
    await screen.getByTestId('bar-open').tap();
    await expect(screen.getByRole('button', 'All the lights in slow motion')).toBeVisible();
    // Not one of the lines: those come and go by themselves, as the song goes on.
    await screen.getByRole('switch', 'Lyrics').tap();
    await expect(screen.getByTestId('lyrics-words')).toBeHidden();
    await screen.getByRole('switch', 'Lyrics').tap();
    await expect(screen.getByTestId('lyrics-words')).toBeVisible();
  });

  test('puts its controls away, and Escape gets them back', async ({ desktop, screen }) => {
    await screen.getByTestId('bar-open').tap();
    await screen.getByRole('button', 'Hide controls').tap();
    await screen.getByTestId('play').waitFor({ state: 'hidden' });
    await desktop.keyboard.press('Escape');
    await expect(screen.getByTestId('play')).toBeVisible();
    await expect(screen.getByRole('button', 'Back to Home')).toBeVisible();
  });

  test('goes on to TV mode with Up, and Down leaves it', async ({ desktop, screen }) => {
    await desktop.keyboard.press('ArrowUp');
    await expect(screen.getByRole('button', 'Back to Home')).toBeVisible();
    await desktop.keyboard.press('ArrowUp');
    await screen.getByTestId('play').waitFor({ state: 'hidden' });
    await desktop.keyboard.press('ArrowDown');
    await expect(screen.getByTestId('play')).toBeVisible();
    await expect(screen.getByRole('button', 'Back to Home')).toBeVisible();
    await desktop.keyboard.press('ArrowDown');
    await expect(screen.getByTestId('bar-open')).toBeVisible();
  });
});

describe('the bar', () => {
  test.beforeEach(async ({ app }) => {
    await app.open();
  });

  test('plays, and its place in the song moves on', async ({ screen }) => {
    await expect(screen.getByRole('slider', 'Playback position')).toHaveValue('1:04');
    await screen.getByRole('button', 'Play').tap();
    await expect(screen.getByRole('button', 'Pause')).toBeVisible();
    await expect(screen.getByRole('slider', 'Playback position')).toHaveValue('1:06');
  });

  test('the arrows skip songs', async ({ desktop, screen }) => {
    await desktop.keyboard.press('ArrowRight');
    await expect(screen.getByTestId('bar-title')).toContainText('Radio Silence');
    await desktop.keyboard.press('ArrowLeft');
    await expect(screen.getByTestId('bar-title')).toContainText('Slow Motion');
  });

  test('goes on to the next song', async ({ screen }) => {
    await screen.getByTestId('next').tap();
    await expect(screen.getByTestId('bar-title')).toContainText('Radio Silence');
  });

  test('opens the page of lyrics, and Back leaves it', async ({ screen }) => {
    await screen.getByRole('switch', 'Show lyrics').tap();
    await expect(screen.getByRole('button', 'All the lights in slow motion')).toBeVisible();
    await screen.getByRole('button', 'Back to Home').tap();
    await expect(screen.getByRole('heading', 'Good evening, Alex')).toBeVisible();
    await expect(screen.getByTestId('lyrics-words')).toBeHidden();
  });

  test('shows the queue, and a song in it plays', async ({ desktop, screen }) => {
    await screen.getByRole('button', 'Queue').tap();
    await screen.getByRole('dialog', 'Queue').getByRole('button', 'In Orbit').tap();
    await desktop.keyboard.press('Escape');
    await expect(screen.getByTestId('bar-title')).toContainText('In Orbit');
  });

  test('hands the song to another device', async ({ screen }) => {
    await screen.getByRole('button', 'Devices').tap();
    await screen.getByRole('button', 'Phone').tap();
    // The one that plays can't be chosen again.
    await expect(screen.getByRole('button', 'Phone, Active device')).toBeDisabled();
    await expect(screen.getByRole('button', 'Tint')).toBeEnabled();
  });

  test('turns the sound off', async ({ screen }) => {
    await screen.getByRole('button', 'Mute').tap();
    await expect(screen.getByRole('button', 'Unmute')).toBeVisible();
    await expect(screen.getByRole('slider', 'Volume')).toHaveValue('0%');
  });

  test('saves the song, which is the first of Liked Songs then', async ({ screen }) => {
    await screen.getByTestId('like').tap();
    await expect(screen.getByTestId('like')).toBeChecked();
    await screen.getByRole('switch', 'Songs').tap();
    await expect(screen.getByRole('row').first()).toContainText('Slow Motion');
  });
});
