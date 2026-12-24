import { describe, test } from '@e2e-dev/desktop';
import { expect } from 'e2e';

// The study opens signed in. Leaving the account brings the page that a first launch opens on, and its browser comes
// back with the made-up library after two and a half seconds. Nothing here opens a real one.
describe('the first run', () => {
  test.beforeEach(async ({ app, screen }) => {
    await app.open();
    await screen.getByRole('button', 'Settings').tap();
    await screen.getByRole('tab', 'Account').tap();
    await screen.getByTestId('account-leave').tap();
    await screen.getByRole('button', 'Close').tap();
    await screen.getByRole('heading', 'Where is your music?').waitFor();
  });

  test('one press signs in, and the library opens by itself', async ({ screen }) => {
    await screen.getByTestId('welcome-spotify').tap();
    await expect(screen.getByRole('heading', 'Finish signing in to Spotify in your browser.')).toBeVisible();
    await expect(screen.getByRole('heading', 'Good evening, Alex')).toBeVisible();
    await expect(screen.getByTestId('welcome')).toBeHidden();
  });

  test('a sign-in is called off, and the other service taken', async ({ screen }) => {
    await screen.getByTestId('welcome-spotify').tap();
    await screen.getByTestId('welcome-cancel').tap();
    await expect(screen.getByRole('heading', 'Where is your music?')).toBeVisible();
    await screen.getByTestId('welcome-youtube').tap();
    await expect(screen.getByTestId('youtube-title')).toContainText('Step 1 of 2');
    await expect(screen.getByTestId('youtube-host')).toContainText('accounts.google.com');
  });

  test('YouTube Music keeps the sidebar when a song needs the site’s controls', async ({ screen }) => {
    await screen.getByTestId('welcome-youtube').tap();
    await screen.getByTestId('youtube-signin-back').tap();
    await screen.getByTestId('youtube-open').tap();
    await screen.getByTestId('youtube-redraw').tap();
    await screen.getByTestId('youtube-explore').tap();
    await expect(screen.getByTestId('bar')).toBeHidden();
    await expect(screen.getByTestId('youtube-home')).toBeVisible();
    await screen.getByTestId('youtube-player').tap();
    await expect(screen.getByRole('heading', 'Slow Motion')).toBeVisible();
  });

  test('making an app goes one thing at a time, and each has a way back', async ({ screen }) => {
    await screen.getByTestId('welcome-own-app').tap();
    await expect(screen.getByTestId('welcome-part')).toContainText('1 of 3');
    await screen.getByTestId('welcome-dashboard').tap();
    await expect(screen.getByTestId('welcome-part')).toContainText('2 of 3');
    await screen.getByTestId('welcome-back').tap();
    await expect(screen.getByRole('heading', "Make an app on Spotify's site")).toBeVisible();
    await screen.getByTestId('welcome-have').tap();
    await expect(screen.getByTestId('welcome-part')).toContainText('3 of 3');
    await screen.getByRole('textbox', 'Client ID').fill('not an ID');
    await expect(screen.getByTestId('welcome-client-wrong')).toBeVisible();
    // Typed whole, it takes the button. Pasted whole, it wouldn't.
    await screen.getByRole('textbox', 'Client ID').fill('fedcba9876543210fedcba9876543210');
    await screen.getByTestId('welcome-connect').tap();
    await expect(screen.getByRole('heading', 'Good evening, Alex')).toBeVisible();
  });
});

describe('playing on this computer', () => {
  test('is set up from the devices, and left for another day', async ({ app, screen }) => {
    await app.open();
    await screen.getByTestId('tool-devices').tap();
    await screen.getByTestId('play-here').tap();
    // The study's computer has the player already, so it begins with the key.
    await expect(screen.getByTestId('welcome-part')).toContainText('2 of 3');
    await screen.getByTestId('welcome-later').tap();
    await expect(screen.getByRole('heading', 'Good evening, Alex')).toBeVisible();
  });

  test('ends in the library once Tint was picked in Spotify', async ({ app, screen }) => {
    await app.open();
    await screen.getByTestId('tool-devices').tap();
    await screen.getByTestId('play-here').tap();
    await screen.getByTestId('welcome-key').fill('a-made-up-key-of-some-length');
    await screen.getByTestId('welcome-key-save').tap();
    await expect(screen.getByTestId('welcome-part')).toContainText('3 of 3');
    await expect(screen.getByTestId('welcome-device')).toContainText('Tint on Made-up Mac');
    await screen.getByTestId('welcome').waitFor({ state: 'hidden' });
    await expect(screen.getByRole('heading', 'Good evening, Alex')).toBeVisible();
  });
});
