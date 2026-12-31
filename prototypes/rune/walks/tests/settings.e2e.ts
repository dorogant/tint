import { describe, test } from '@e2e-dev/desktop';
import { expect } from 'e2e';

describe('the settings', () => {
  test.beforeEach(async ({ app }) => {
    await app.open();
  });

  test('every page of them opens, and Close leaves', async ({ screen }) => {
    await screen.getByRole('button', 'Settings').tap();
    for (const page of ['Background', 'Playback', 'Equalizer', 'Appearance', 'Account', 'About', 'Visualizer']) {
      await screen.getByRole('tab', page).tap();
      await screen.getByTestId(`settings-page-${page.toLowerCase()}`).waitFor();
    }
    await screen.getByRole('button', 'Close').tap();
    await expect(screen.getByRole('dialog', 'Settings')).toBeHidden();
  });

  test('Tab reaches them and Return opens them', async ({ desktop, screen }) => {
    // Past Search, Visuals and Appearance, as they stand.
    for (const key of ['Tab', 'Tab', 'Tab', 'Tab', 'Enter']) await desktop.keyboard.press(key);
    await expect(screen.getByRole('dialog', 'Settings')).toBeVisible();
  });

  test('Tint speaks Ukrainian once asked to', async ({ screen }) => {
    await screen.getByRole('button', 'Settings').tap();
    await screen.getByRole('tab', 'Appearance').tap();
    await screen.getByRole('switch', 'Українська').tap();
    await screen.getByTestId('settings-close').tap();
    await screen.getByTestId('bar-open').tap();
    await expect(screen.getByRole('button', 'Назад: Головна')).toBeVisible();
  });

  test('a curve of the equalizer is picked, given up, taken back, and there the next time', async ({ screen }) => {
    await screen.getByRole('button', 'Settings').tap();
    await screen.getByRole('tab', 'Equalizer').tap();
    await screen.getByRole('switch', 'Equalizer').tap();
    await screen.getByRole('button', 'Preset: Flat').tap();
    await screen.getByRole('menuitem', 'Jazz').tap();
    await expect(screen.getByRole('button', 'Preset: Jazz')).toBeVisible();
    await screen.getByRole('button', 'Reset').tap();
    await expect(screen.getByRole('button', 'Preset: Flat')).toBeVisible();
    await screen.getByRole('button', 'Undo').tap();
    await expect(screen.getByRole('button', 'Preset: Jazz')).toBeVisible();
    await screen.getByRole('button', 'Close').tap();
    await expect(screen.getByRole('dialog', 'Settings')).toBeHidden();
    await screen.getByRole('button', 'Settings').tap();
    await screen.getByRole('tab', 'Equalizer').tap();
    await expect(screen.getByRole('switch', 'Equalizer')).toBeChecked();
    await expect(screen.getByRole('button', 'Preset: Jazz')).toBeVisible();
  });

  test('another live background is picked', async ({ screen }) => {
    await screen.getByRole('button', 'Visuals').tap();
    for (const [kind, before] of [['side-window', 'mercury'], ['train', 'side-window']]) {
      await screen.getByTestId(`pick-${kind}`).tap();
      await expect(screen.getByTestId(`pick-${kind}`)).toBeChecked();
      await expect(screen.getByTestId(`pick-${before}`)).not.toBeChecked();
    }
  });

  test('the train goes by night once asked to, and no other background is asked', async ({ screen }) => {
    await screen.getByRole('button', 'Visuals').tap();
    await screen.getByTestId('pick-train').waitFor();
    await expect(screen.getByRole('switch', 'Night')).toBeHidden();
    await screen.getByTestId('pick-train').tap();
    await expect(screen.getByRole('switch', 'Evening')).toBeChecked();
    await screen.getByRole('switch', 'Night').tap();
    await expect(screen.getByRole('switch', 'Night')).toBeChecked();
    // It is a taste: another background and back, and it is still night.
    await screen.getByTestId('pick-fluid').tap();
    await expect(screen.getByRole('switch', 'Night')).toBeHidden();
    await screen.getByTestId('pick-train').tap();
    await expect(screen.getByRole('switch', 'Night')).toBeChecked();
  });

  test('what lights up under the pointer is turned off one by one', async ({ desktop, screen }) => {
    await screen.getByRole('button', 'Settings').tap();
    await screen.getByRole('tab', 'Appearance').tap();
    // They are further down than the page shows, and e2e can't scroll it: Shift and Tab begin at its end.
    for (let back = 0; back < 5; back += 1) await desktop.keyboard.press('Shift+Tab');
    await screen.getByRole('switch', 'Covers').tap();
    await expect(screen.getByRole('switch', 'Covers')).not.toBeChecked();
    await expect(screen.getByRole('switch', 'Stats')).toBeChecked();
  });

  test('the bar opens with less motion too', async ({ desktop, screen }) => {
    await screen.getByRole('button', 'Appearance').tap();
    await screen.getByRole('switch', 'Reduce motion').tap();
    await expect(screen.getByRole('switch', 'Reduce motion')).toBeChecked();
    await desktop.keyboard.press('Escape');
    await screen.getByTestId('bar-open').tap();
    await expect(screen.getByRole('button', 'Back to Home')).toBeVisible();
    await expect(screen.getByRole('heading', 'Slow Motion')).toBeVisible();
  });
});
