// The files both sides of the web scenes show (samples/*.html and what is made here): a small 3D
// model, and a video that Edge records of a canvas, so that no binary file lives in the repository.
import { chromium } from '@playwright/test';
import { copyFile, mkdir, readdir, stat, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { triangleGlb } from '../../tests/model-fixture.ts';
import { makeShown } from './shown.mjs';

const pages = fileURLToPath(new URL('samples', import.meta.url));
export const samples = resolve(pages, '../../../artifacts/native-samples');

/** Makes the samples, answering the folder that holds them. */
export async function makeSamples() {
  await mkdir(samples, { recursive: true });
  for (const page of await readdir(pages)) await copyFile(join(pages, page), join(samples, page));
  await writeFile(join(samples, 'figure.glb'), triangleGlb({ animated: false }));
  await makeShown(samples);
  for (const [name, lasts, sounds] of [
    ['clip.webm', 1500, false],
    // One to press again and again, with a sound nobody hears.
    ['film.webm', 9000, true],
  ]) {
    const video = join(samples, name);
    // A browser with much to do at its side can end a recording before its first picture.
    const is = await stat(video).then(
      ({ size }) => size > 1000,
      () => false,
    );
    if (!is) await writeFile(video, Buffer.from(await recorded(lasts, sounds), 'base64'));
  }
  return samples;
}

/** `lasts` milliseconds of a disc that crosses the picture, there and back, as WebM. */
async function recorded(lasts, sounds) {
  const browser = await chromium.launch({
    channel: 'msedge',
    args: ['--autoplay-policy=no-user-gesture-required'],
  });
  try {
    const page = await browser.newPage();
    const told = { lasts, sounds };
    return await page.evaluate(async ({ lasts, sounds }) => {
      const canvas = document.createElement('canvas');
      [canvas.width, canvas.height] = [744, 420];
      const context = canvas.getContext('2d');
      const stream = canvas.captureStream(30);
      if (sounds) {
        const audio = new AudioContext();
        const [tone, quiet] = [audio.createOscillator(), audio.createGain()];
        const heard = audio.createMediaStreamDestination();
        quiet.gain.value = 0.0002;
        tone.connect(quiet).connect(heard);
        tone.start();
        stream.addTrack(heard.stream.getAudioTracks()[0]);
      }
      const recorder = new MediaRecorder(stream, { mimeType: 'video/webm' });
      const parts = [];
      recorder.ondataavailable = ({ data }) => parts.push(data);
      recorder.start();
      const began = performance.now();
      for (let at = 0; at < lasts; at = performance.now() - began) {
        const across = (at / 1500) % 2;
        context.fillStyle = '#23456b';
        context.fillRect(0, 0, canvas.width, canvas.height);
        context.fillStyle = '#f2b84b';
        context.beginPath();
        context.arc(120 + (across < 1 ? across : 2 - across) * 500, 210, 70, 0, Math.PI * 2);
        context.fill();
        await new Promise((next) => requestAnimationFrame(next));
      }
      recorder.stop();
      await new Promise((stopped) => (recorder.onstop = stopped));
      const reader = new FileReader();
      reader.readAsDataURL(new Blob(parts));
      await new Promise((read) => (reader.onload = read));
      return reader.result.split(',')[1];
    }, told);
  } finally {
    await browser.close();
  }
}
