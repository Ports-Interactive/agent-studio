import { join } from 'node:path';
import { mockDesktop } from '../../tests/desktop-helper.ts';
import { chooseTestFolder } from '../../tests/folder-helper.ts';
import { sample } from './sample-media.mjs';

const mesh =
  'o Sail\nv 0.0 0.0 0.0\nv 1.0 0.0 0.0\nv 0.0 1.0 0.0\nv 0.0 0.0 1.0\nf 1 2 3\nf 1 2 4\nf 2 3 4\nf 3 1 4\n';
const models = [mesh, mesh.replace('1.0 0.0 0.0', '1.3 0.0 0.0')].map((text) => ({
  data: Buffer.from(text).toString('base64'),
  bytes: text.length,
  format: 'obj',
}));
const others = [sample(185), sample(31)];

export async function comparison({ browser, width, height, dpr, prefix, out, url, files, images }) {
  for (const [name, group, output] of [
    [
      'compare',
      {
        id: 'pair',
        compare: true,
        files: files.slice(0, 2).map((f, i) => ({ ...f, label: ['Before', 'After'][i] })),
      },
      { images: images.slice(0, 2) },
    ],
    [
      'models',
      {
        id: 'models',
        compare: true,
        files: models.map(({ bytes }, index) => ({
          name: ['Small.obj', 'Large.obj'][index],
          label: ['Small', 'Large'][index],
          index,
          mediaType: 'model/obj',
          bytes,
        })),
      },
      { models },
    ],
    [
      'recordings',
      {
        id: 'tracks',
        caption: 'At the harbour',
        files: others.map(({ bytes, mediaType }, index) => ({
          name: ['Morning.wav', 'Evening.wav'][index],
          index,
          mediaType,
          bytes,
        })),
      },
      { others },
    ],
  ]) {
    const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: dpr });
    await mockDesktop(page, 'capabilities');
    await page.goto(url);
    const editor = page.getByLabel('Message', { exact: true });
    await editor.waitFor();
    if (width > 600) await chooseTestFolder(page);
    await editor.fill('[' + name + ']');
    await page.getByRole('button', { name: 'Send message' }).click();
    await page.waitForFunction(() => Object.keys(window.capabilityRuns ?? {}).length > 0);
    await page.evaluate(
      ({ group, output }) => {
        const runId = Object.keys(window.capabilityRuns).at(-1);
        const toolId = 'fixture_' + group.id;
        window.toolOutputs = { [toolId]: output };
        window.emitCapability({ kind: 'text', text: 'Ready.\n\n<!-- files:' + group.id + ' -->' });
        window.emitCapability({
          kind: 'sentfiles',
          sentFiles: { ...group, runId, toolId, revision: 1 },
        });
        window.finishCapabilities('complete');
      },
      { group, output },
    );
    const expand =
      name === 'recordings'
        ? page.getByRole('button', { name: /Expand .*Morning/ }).first()
        : page.getByRole('button', { name: 'Expand comparison' });
    const shot = async (suffix) => {
      await page.evaluate(() => document.fonts.ready);
      await page.waitForTimeout(750);
      await page.screenshot({
        path: join(out, prefix + suffix + '.png'),
        scale: width === 1200 ? 'device' : 'css',
      });
    };
    await expand.waitFor({ timeout: 10000 });
    if (name === 'models' && prefix.startsWith('chromium'))
      await page.locator('.compare-view canvas').first().waitFor({ timeout: 15000 });
    await shot(name + '-card');
    await expand.click();
    await page.getByRole('dialog').last().waitFor();
    await shot(name);
    await page.close();
    console.log(prefix + name);
  }
}
