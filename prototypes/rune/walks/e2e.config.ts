import { desktop } from '@e2e-dev/desktop';
import type { E2EConfig } from 'e2e';

export default {
  // The study in a bundle of its own. scripts/walk-rune.sh makes it; never the app somebody is signed in to.
  targets: [{ name: 'mac', engine: desktop(), app: { appPath: '../../../build/walks/Tint Walks.app' } }],
  // All of it is on this Mac and answers at once: what isn't there after this long won't come.
  actionTimeout: 4000,
  assertionTimeout: 4000,
} satisfies E2EConfig;
