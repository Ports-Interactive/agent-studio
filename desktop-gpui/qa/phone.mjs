import { chromium, devices } from 'playwright';
// GPUI reads devicePixelContentBoxSize. Chromium derives that from the
// browser's physical scale even when the emulated page has a different DPR.
export const phone = {
  ...devices['iPhone 13'],
  viewport: { width: 390, height: 844 },
  deviceScaleFactor: 2,
};
export const phoneOptions = (engine) =>
  engine === chromium
    ? {
        args: [
          '--force-device-scale-factor=2',
          '--enable-unsafe-swiftshader',
          '--use-angle=swiftshader',
        ],
      }
    : {};
export const launch = (engine) => engine.launch(phoneOptions(engine));
