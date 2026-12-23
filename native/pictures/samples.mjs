// The files both sides of the web scenes show (samples/*.html and what is made here): a small 3D
// model, and a video that Edge records of a canvas, so that no binary file lives in the repository.
import { chromium } from '@playwright/test';
import { access, copyFile, mkdir, readdir, writeFile } from 'node:fs/promises';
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
  const video = join(samples, 'clip.webm');
  if (
    !(await access(video).then(
      () => true,
      () => false,
    ))
  )
    await writeFile(video, Buffer.from(await recorded(), 'base64'));
  return samples;
}

/** A second and a half of a disc that crosses the picture, as WebM. */
async function recorded() {
  const browser = await chromium.launch({ channel: 'msedge' });
  try {
    const page = await browser.newPage();
    return await page.evaluate(async () => {
      const canvas = document.createElement('canvas');
      [canvas.width, canvas.height] = [744, 420];
      const context = canvas.getContext('2d');
      const recorder = new MediaRecorder(canvas.captureStream(30), { mimeType: 'video/webm' });
      const parts = [];
      recorder.ondataavailable = ({ data }) => parts.push(data);
      recorder.start();
      const began = performance.now();
      for (let at = 0; at < 1500; at = performance.now() - began) {
        context.fillStyle = '#23456b';
        context.fillRect(0, 0, canvas.width, canvas.height);
        context.fillStyle = '#f2b84b';
        context.beginPath();
        context.arc(120 + (at / 1500) * 500, 210, 70, 0, Math.PI * 2);
        context.fill();
        await new Promise((next) => requestAnimationFrame(next));
      }
      recorder.stop();
      await new Promise((stopped) => (recorder.onstop = stopped));
      const reader = new FileReader();
      reader.readAsDataURL(new Blob(parts));
      await new Promise((read) => (reader.onload = read));
      return reader.result.split(',')[1];
    });
  } finally {
    await browser.close();
  }
}
