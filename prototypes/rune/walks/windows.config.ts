import { desktop } from '@e2e-dev/desktop';
import type { E2EConfig } from 'e2e';

// For Windows, over the study as `cargo build -p tint-rune-study` leaves it: `e2e run tests/windows.e2e.ts --config
// windows.config.ts`. It takes e2e 0.27 and @e2e-dev/desktop 0.2, the first that know Windows. A key together with Ctrl
// goes through the real keyboard to the window in front, so nobody may use the computer meanwhile: `--exclude-tag
// keyboard` leaves those walks out.
export default {
  targets: [
    { name: 'windows', engine: desktop({ physicalInput: true, app: { appPath: '../../../rune/target/debug/tint-rune-study.exe' } }) },
  ],
  workers: 1,
  actionTimeout: 4000,
  assertionTimeout: 4000,
} satisfies E2EConfig;
