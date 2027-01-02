// How a video or a sound of a chat goes on in the native window (native/web/src/media.ts): the window lets go of a page out
// of sight and opens another where that one was, which plays at the first press, however soon that comes.
import { expect, test, type Page } from '@playwright/test';
import { build } from 'vite';

/** The player as the window's page has it, for a page of its own. */
async function player() {
  const built = await build({
    configFile: false,
    logLevel: 'warn',
    build: {
      write: false,
      lib: { entry: 'native/web/src/media.ts', formats: ['iife'], name: 'player' },
    },
  });
  const [{ output }] = built as { output: { code: string }[] }[];
  return output[0].code;
}

type Said = { type: string; time: number; playing: boolean; ended?: boolean };
type Player = typeof import('../native/web/src/media');

/** Records a second of a moving picture, whose length the browser knows only once it was played, as an agent's may be. */
async function record(page: Page) {
  await page.evaluate(async () => {
    const canvas = document.createElement('canvas');
    [canvas.width, canvas.height] = [320, 180];
    const context = canvas.getContext('2d')!;
    const type = MediaRecorder.isTypeSupported('video/webm') ? 'video/webm' : 'video/mp4';
    const recorder = new MediaRecorder(canvas.captureStream(30), { mimeType: type });
    const parts: Blob[] = [];
    recorder.ondataavailable = ({ data }) => parts.push(data);
    // That of a browser which has just started takes a second and more to begin on a full computer, and has nothing of before.
    let begun = false;
    recorder.onstart = () => (begun = true);
    recorder.start();
    for (let frame = 0, kept = 0; kept < 30; frame++) {
      context.fillStyle = `hsl(${frame * 12} 60% 45%)`;
      context.fillRect(0, 0, 320, 180);
      await new Promise((next) => setTimeout(next, 33));
      if (begun) kept++;
    }
    recorder.stop();
    await new Promise((stopped) => (recorder.onstop = stopped));
    Object.assign(window, { film: URL.createObjectURL(new Blob(parts, { type })) });
  });
}

for (const how of ['a press on its picture', 'the window'] as const)
  test(`a video watched to its end plays from its beginning at ${how}, as soon as it is there again`, async ({
    page,
  }) => {
    await page.route('http://player.localhost/', (route) =>
      route.fulfill({ contentType: 'text/html', body: '<!doctype html><body></body>' }),
    );
    await page.goto('http://player.localhost/');
    await page.addScriptTag({ content: await player() });
    await record(page);
    const [left, went] = await page.evaluate(async (how) => {
      const { player, film } = window as unknown as { player: Player; film: string };
      /** Opens it where `left` says, plays it once it is there, and answers what it told when `until` holds. */
      const plays = (left: object, until: (said: Said) => boolean) =>
        new Promise<Said>((done, fail) => {
          setTimeout(() => fail(new Error('it did not play on')), 8000);
          const shown = player.mediaPage(
            { kind: 'video', name: 'Film', url: film, time: 0, ended: false, ...left },
            (told) => {
              const said = told as Said;
              if (said.type === 'shown') {
                if (how === 'the window') shown.hear?.({ type: 'playing', playing: true });
                else shown.element.querySelector('video')!.click();
              } else if (said.type === 'media' && until(said)) {
                done({ ...said });
                shown.close();
                shown.element.remove();
              }
            },
          );
          shown.element.querySelector('video')!.muted = true;
          document.body.append(shown.element);
        });
      const over = await plays({}, (said) => !said.playing && said.time > 0.5);
      const again = await plays(
        { time: over.time, ended: over.ended },
        (said) => said.playing && said.time > 0.1 && said.time < over.time - 0.3,
      );
      return [over, again];
    }, how);
    expect(left.time).toBeGreaterThan(0.5);
    expect(went.playing).toBe(true);
  });
