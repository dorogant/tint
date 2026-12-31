import { describe, test } from '@e2e-dev/desktop';
import { expect } from 'e2e';

// The site is an empty place in the study, so nobody can sign in: this is the way to it and around it.
describe('YouTube Music', () => {
  test.beforeEach(async ({ app, screen }) => {
    await app.open();
    await screen.getByTestId('service-youtube').tap();
  });

  test('a listener turns back at Google and goes on without an account', async ({ screen }) => {
    await screen.getByRole('button', 'Sign in to YouTube Music').tap();
    await expect(screen.getByTestId('youtube-title')).toContainText('Step 1 of 2');
    await expect(screen.getByTestId('youtube-host')).toContainText('accounts.google.com');
    // The window has a Back of its own, over it.
    await screen.getByTestId('youtube-signin-back').tap();
    await screen.getByRole('button', 'Listen without an account').tap();
    await screen.getByRole('button', 'Redraw it').tap();
    // Tint's own sidebar, with the site's places in it, and no more questions.
    await expect(screen.getByTestId('youtube-explore')).toBeVisible();
    await expect(screen.getByTestId('youtube-title')).toBeHidden();
  });

  test('each service comes back at the place it was left at', async ({ desktop, screen }) => {
    await screen.getByRole('button', 'Listen without an account').tap();
    await screen.getByRole('button', 'Redraw it').tap();
    await screen.getByTestId('youtube-explore').tap();
    await screen.getByTestId('service-spotify').tap();
    await screen.getByRole('switch', /^On Repeat,/).tap();
    await screen.getByRole('heading', 'On Repeat').first().waitFor();
    await desktop.keyboard.press('ControlOrMeta+2');
    await expect(screen.getByTestId('youtube-explore')).toBeChecked();
    await desktop.keyboard.press('ControlOrMeta+1');
    await expect(screen.getByRole('heading', 'On Repeat').first()).toBeVisible();
  });

  test('a listener keeps the look of YouTube and changes it later', async ({ screen }) => {
    await screen.getByRole('button', 'Listen without an account').tap();
    await screen.getByRole('button', 'Keep YouTube’s look').tap();
    await expect(screen.getByTestId('youtube-title')).toBeHidden();
    await screen.getByRole('button', 'Tint’s look').tap();
    await expect(screen.getByTestId('youtube-explore')).toBeVisible();
  });
});
