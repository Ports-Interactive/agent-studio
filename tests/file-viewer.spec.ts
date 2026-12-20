import { test, expect, type Page } from '@playwright/test';
import { mockDesktop } from './desktop-helper';
import { chooseTestFolder } from './folder-helper';
import { triangleGlbBase64 } from './model-fixture';

/**
 * Files a chat's replies show are connected: consecutive images form one gallery, and the
 * viewer steps through every image and model of the conversation in order, with arrows, keys
 * and swipes, zooming and panning images as it goes.
 */
type Shown = { name: string; mediaType: string; width?: number; height?: number };
type Group = { id: string; toolId: string; caption?: string; files: Shown[] };

/** Draws numbered pictures in the page and keeps them, with models, as the mock host's results. */
async function keepFiles(
  page: Page,
  outputs: Record<string, { images?: [number, number][]; models?: string[] }>,
) {
  await page.evaluate((outputs) => {
    let count = 0;
    const kept: Record<string, unknown> = {};
    for (const [toolId, { images = [], models = [] }] of Object.entries(outputs)) {
      kept[toolId] = {
        images: images.map(([width, height]) => {
          count++;
          const canvas = document.createElement('canvas');
          canvas.width = width;
          canvas.height = height;
          const context = canvas.getContext('2d')!;
          context.fillStyle = `hsl(${(count * 67) % 360} 45% 40%)`;
          context.fillRect(0, 0, width, height);
          context.strokeStyle = 'white';
          context.lineWidth = 8;
          context.strokeRect(40, 40, width - 80, height - 80);
          context.fillStyle = 'white';
          context.font = `${Math.round(height / 3)}px sans-serif`;
          context.textAlign = 'center';
          context.textBaseline = 'middle';
          context.fillText(String(count), width / 2, height / 2);
          const data = canvas.toDataURL('image/png').split(',')[1];
          return { mediaType: 'image/png', data, bytes: data.length, width, height };
        }),
        models: models.map((data) => ({ format: 'glb', data, bytes: 220 })),
      };
    }
    (window as any).toolOutputs = kept;
  }, outputs);
}

/** Sends `prompt` and answers it with `text`, showing each group; `turn` counts the replies. */
async function reply(page: Page, prompt: string, groups: Group[], text: string, turn: number) {
  await page.getByLabel('Message', { exact: true }).fill(prompt);
  await page.getByRole('button', { name: 'Send message' }).click();
  await page.waitForFunction(
    (turn) => Object.keys((window as any).capabilityRuns ?? {}).length === turn,
    turn,
  );
  await page.evaluate(
    ({ groups, text }) => {
      const w = window as any;
      const runId = Object.keys(w.capabilityRuns).at(-1);
      w.emitCapability({ kind: 'text', text });
      for (const group of groups) {
        const numbers = { image: 0, model: 0 };
        w.emitCapability({
          kind: 'sentfiles',
          sentFiles: {
            id: group.id,
            revision: 1,
            runId,
            toolId: group.toolId,
            caption: group.caption,
            files: group.files.map((file) => ({
              ...file,
              index: numbers[file.mediaType.startsWith('model/') ? 'model' : 'image']++,
              bytes: 220,
            })),
          },
        });
      }
      w.finishCapabilities('complete');
    },
    { groups, text },
  );
}

const screens = (count: number) =>
  Array.from({ length: count }, (_, index) => ({
    name: `screen-${index}.png`,
    mediaType: 'image/png',
    width: 1440,
    height: 900,
  }));
const transform = (image: ReturnType<Page['locator']>) =>
  image.evaluate((element) => {
    const matrix = new DOMMatrix(getComputedStyle(element).transform);
    return { x: matrix.e, y: matrix.f, scale: matrix.a };
  });
const percent = async (level: ReturnType<Page['locator']>) =>
  Number((await level.textContent())?.replace('%', ''));
/** Whether the pointer at an element's middle finds the element itself. */
const underPointer = (element: Element) => {
  const box = element.getBoundingClientRect();
  return document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2) === element;
};

test('consecutive images form one gallery, and the viewer steps through every file of the chat', async ({
  page,
}) => {
  await mockDesktop(page, 'capabilities');
  await page.goto('/');
  await keepFiles(page, {
    toolu_screens: { images: Array(5).fill([1440, 900]) },
    toolu_figure: { models: [triangleGlbBase64()] },
    toolu_poster: { images: [[800, 1000]] },
  });
  await chooseTestFolder(page);
  await reply(
    page,
    'Show me the screens',
    [{ id: 'screens', toolId: 'toolu_screens', caption: 'The five screens', files: screens(5) }],
    'Here are the screens.\n\n<!-- files:screens -->\n\nThat is all of them.',
    1,
  );
  const first = page.getByTestId('message').filter({ hasText: 'Here are the screens' });
  const gallery = first.getByRole('group', { name: '5 images' });
  const tiles = gallery.getByRole('button', { name: /^Open image/ });
  await expect(tiles).toHaveCount(5);
  await expect(first.getByText('The five screens')).toBeVisible();
  // Rows of two and three, each at one height, both filling the gallery's width.
  const boxes = await Promise.all(
    (await tiles.all()).map(async (tile) => (await tile.boundingBox())!),
  );
  const right = (box: { x: number; width: number }) => box.x + box.width;
  for (const [a, b] of [
    [0, 1],
    [2, 3],
    [3, 4],
  ]) {
    expect(Math.abs(boxes[a].y - boxes[b].y)).toBeLessThan(1);
    expect(Math.abs(boxes[a].height - boxes[b].height)).toBeLessThan(1);
  }
  expect(boxes[2].y).toBeGreaterThan(boxes[0].y + boxes[0].height);
  expect(Math.abs(right(boxes[1]) - right(boxes[4]))).toBeLessThan(1.5);
  expect((await gallery.boundingBox())!.height).toBeLessThan(520);

  await reply(
    page,
    'And the figure',
    [
      {
        id: 'figure',
        toolId: 'toolu_figure',
        files: [{ name: 'figure.glb', mediaType: 'model/gltf-binary' }],
      },
      {
        id: 'poster',
        toolId: 'toolu_poster',
        caption: 'The poster',
        files: [{ name: 'poster.png', mediaType: 'image/png', width: 800, height: 1000 }],
      },
    ],
    'The figure turns.\n\n<!-- files:figure -->\n\nAnd the poster:\n\n<!-- files:poster -->',
    2,
  );
  const second = page.getByTestId('message').filter({ hasText: 'The figure turns' });
  const inline = second.getByLabel('3D model figure.glb');
  await expect(inline).toBeVisible();
  // The inline model takes the reply's whole width.
  expect((await inline.boundingBox())!.width).toBeGreaterThan(600);

  await tiles.nth(1).click();
  const images = page.getByRole('dialog', { name: 'Image preview' });
  const models = page.getByRole('dialog', { name: 'Model preview' });
  await expect(images).toContainText('screen-1.png');
  await expect(images).toContainText('2 of 7');
  await expect(images).toContainText('The five screens');
  await expect(images.getByAltText('Full size screen-1.png')).toBeVisible();
  await page.keyboard.press('ArrowRight');
  await expect(images).toContainText('3 of 7');
  await images.getByRole('button', { name: 'Next file' }).click();
  await images.getByRole('button', { name: 'Next file' }).click();
  await expect(images).toContainText('screen-4.png');
  // The next reply's model opens in its full viewer; the inline one gives its scene up.
  await images.getByRole('button', { name: 'Next file' }).click();
  await expect(models.getByLabel('3D model figure.glb')).toBeVisible();
  await expect(models).toContainText('6 of 7');
  await expect(second.locator('.model-view .model-canvas')).toHaveCount(0);
  await models.getByRole('button', { name: 'Next file' }).click();
  await expect(images).toContainText('poster.png');
  await expect(images).toContainText('The poster');
  // The last file has no next one.
  const next = images.getByRole('button', { name: 'Next file' });
  await expect(next).toHaveAttribute('aria-disabled', 'true');
  await page.keyboard.press('ArrowRight');
  await expect(images).toContainText('7 of 7');
  await page.keyboard.press('ArrowLeft');
  await expect(models).toContainText('6 of 7');
  // Closing returns to the tile that opened the viewer, and the inline model draws again
  // once it is back on screen.
  await page.keyboard.press('Escape');
  await expect(models).toBeHidden();
  await expect(tiles.nth(1)).toBeFocused();
  await second.locator('.model-stage').scrollIntoViewIfNeeded();
  await expect(inline).toBeVisible();
});

test('an opened image zooms where the wheel turns, pans when dragged, and fits again', async ({
  page,
}) => {
  await mockDesktop(page, 'capabilities');
  await page.goto('/');
  await keepFiles(page, {
    toolu_pair: {
      images: [
        [1440, 900],
        [1440, 900],
      ],
    },
  });
  await chooseTestFolder(page);
  await reply(
    page,
    'Show me both',
    [{ id: 'pair', toolId: 'toolu_pair', files: screens(2) }],
    'Both screens:\n\n<!-- files:pair -->',
    1,
  );
  const answer = page.getByTestId('message').filter({ hasText: 'Both screens' });
  await answer.getByRole('button', { name: /^Open image 1/ }).click();
  const viewer = page.getByRole('dialog', { name: 'Image preview' });
  const image = viewer.getByAltText('Full size screen-0.png');
  await expect(image).toBeVisible();
  const level = viewer.getByTitle(/^Zoom, as a share/);
  const fit = await percent(level);
  expect(fit).toBeLessThan(100);
  const stage = (await viewer.locator('.zoom-stage').boundingBox())!;
  // A right-click there opens the image's own menu, with Copy image, so the pointer finds it.
  expect(await image.evaluate(underPointer)).toBe(true);

  // The image point under the pointer stays under it as the wheel zooms in.
  const at = { x: stage.x + stage.width * 0.3, y: stage.y + stage.height * 0.4 };
  const before = await transform(image);
  const point = {
    x: (at.x - stage.x - before.x) / before.scale,
    y: (at.y - stage.y - before.y) / before.scale,
  };
  await page.mouse.move(at.x, at.y);
  await page.mouse.wheel(0, -400);
  await expect.poll(() => percent(level)).toBeGreaterThan(fit);
  const zoomed = await transform(image);
  // Wheel events carry whole pixels, so the point may land up to one away.
  expect(Math.abs(stage.x + zoomed.x + point.x * zoomed.scale - at.x)).toBeLessThan(1.5);
  expect(Math.abs(stage.y + zoomed.y + point.y * zoomed.scale - at.y)).toBeLessThan(1.5);

  // Dragging pans it, and the arrow keys pan a zoomed image instead of stepping.
  await page.mouse.down();
  await page.mouse.move(at.x + 120, at.y + 60, { steps: 4 });
  await page.mouse.up();
  const dragged = await transform(image);
  expect(dragged.x).toBeGreaterThan(zoomed.x + 100);
  expect(dragged.y).toBeGreaterThan(zoomed.y + 40);
  await page.keyboard.press('ArrowRight');
  await expect.poll(async () => (await transform(image)).x).toBeLessThan(dragged.x);
  await expect(viewer).toContainText('1 of 2');

  // A double click, the buttons and the keys return to the whole image or its own pixels.
  await page.mouse.dblclick(at.x, at.y);
  await expect.poll(() => percent(level)).toBe(fit);
  await viewer.getByRole('button', { name: 'Zoom in' }).click();
  await expect.poll(() => percent(level)).toBeGreaterThan(fit);
  await viewer.getByRole('button', { name: 'Fit to window' }).click();
  await expect.poll(() => percent(level)).toBe(fit);
  await viewer.getByRole('button', { name: 'Actual size' }).click();
  await expect(level).toHaveText('100%');
  await page.keyboard.press('0');
  await expect.poll(() => percent(level)).toBe(fit);

  // A corner zooms as closely as the middle, far past eight times its pixels: the point under
  // the pointer stays there however deep, where the image used to be pushed back to the edges.
  const picture = (await image.boundingBox())!;
  // Wheel events carry whole pixels, which so deep a zoom would magnify.
  const corner = { x: Math.round(picture.x + 6), y: Math.round(picture.y + 6) };
  const whole = await transform(image);
  const pixel = {
    x: (corner.x - stage.x - whole.x) / whole.scale,
    y: (corner.y - stage.y - whole.y) / whole.scale,
  };
  await page.mouse.move(corner.x, corner.y);
  for (let notch = 0; notch < 8; notch++) await page.mouse.wheel(0, -500);
  await expect.poll(async () => (await transform(image)).scale).toBeGreaterThan(64);
  const deep = await transform(image);
  expect(Math.abs(stage.x + deep.x + pixel.x * deep.scale - corner.x)).toBeLessThan(1.5);
  expect(Math.abs(stage.y + deep.y + pixel.y * deep.scale - corner.y)).toBeLessThan(1.5);
  // Past ten times its pixels the level reads as a multiple.
  await expect(level).toHaveText(/^[\d,]+×$/);
  await page.keyboard.press('0');
  await expect.poll(() => percent(level)).toBe(fit);

  // At the whole image, a swipe steps to the next file.
  await page.mouse.move(stage.x + stage.width / 2, stage.y + stage.height / 2);
  await page.mouse.down();
  await page.mouse.move(stage.x + stage.width / 2 - 220, stage.y + stage.height / 2, { steps: 6 });
  await page.mouse.up();
  await expect(viewer).toContainText('2 of 2');
  await expect(viewer.getByAltText('Full size screen-1.png')).toBeVisible();
});

test('single images sent one call at a time join one gallery, each keeping its caption', async ({
  page,
}) => {
  await mockDesktop(page, 'capabilities');
  await page.goto('/');
  await keepFiles(page, {
    toolu_one: { images: [[1440, 900]] },
    toolu_two: { images: [[1440, 900]] },
    toolu_three: { images: [[1440, 900]] },
    toolu_four: { images: [[900, 900]] },
  });
  await chooseTestFolder(page);
  const lone = (id: string, caption: string, width = 1440, height = 900): Group => ({
    id,
    toolId: `toolu_${id}`,
    caption,
    files: [{ name: `${id}.png`, mediaType: 'image/png', width, height }],
  });
  await reply(
    page,
    'Take the shots',
    [
      lone('one', 'Home'),
      lone('two', 'Settings'),
      lone('three', 'Profile'),
      lone('four', 'The icon', 900, 900),
    ],
    'Three shots:\n\n<!-- files:one -->\n\n<!-- files:two -->\n\n<!-- files:three -->\n\nAnd apart from them:\n\n<!-- files:four -->',
    1,
  );
  const answer = page.getByTestId('message').filter({ hasText: 'Three shots' });
  const gallery = answer.getByRole('group', { name: '3 images' });
  await expect(gallery.getByRole('button', { name: /^Open image/ })).toHaveCount(3);
  await expect(gallery.locator('.gallery-caption')).toHaveText(['Home', 'Settings', 'Profile']);
  // Prose between groups keeps them apart: the fourth stands alone with its caption.
  await expect(answer.locator('.sent-gallery')).toHaveCount(1);
  await expect(answer.locator('figcaption').filter({ hasText: 'The icon' })).toBeVisible();
  await gallery
    .getByRole('button', { name: /^Open image/ })
    .nth(1)
    .click();
  const viewer = page.getByRole('dialog', { name: 'Image preview' });
  await expect(viewer).toContainText('two.png');
  await expect(viewer).toContainText('2 of 4');
  await expect(viewer.locator('.file-viewer-caption')).toHaveText('Settings');
});

test('the viewer covers the window, and a click around the file closes it while a drag never does @webkit', async ({
  page,
}) => {
  await mockDesktop(page, 'capabilities');
  await page.goto('/');
  await keepFiles(page, {
    toolu_pair: {
      images: [
        [1440, 900],
        [1440, 900],
      ],
    },
  });
  await chooseTestFolder(page);
  await reply(
    page,
    'Show me both',
    [{ id: 'pair', toolId: 'toolu_pair', caption: 'Both screens', files: screens(2) }],
    'Both screens:\n\n<!-- files:pair -->',
    1,
  );
  const answer = page.getByTestId('message').filter({ hasText: 'Both screens:' });
  const tile = answer.getByRole('button', { name: /^Open image 1/ });
  // Opened from the keyboard, since WebKit never focuses a clicked button, which leaves focus
  // nothing to return to.
  await tile.focus();
  await page.keyboard.press('Enter');
  const viewer = page.getByRole('dialog', { name: 'Image preview' });
  const image = viewer.getByAltText('Full size screen-0.png');
  await expect(image).toBeVisible();
  // The whole window, with the file's name and caption above the picture.
  const window = page.viewportSize()!;
  expect(await viewer.boundingBox()).toEqual({
    x: 0,
    y: 0,
    width: window.width,
    height: window.height,
  });
  const heading = (await viewer.locator('.file-viewer-heading').boundingBox())!;
  const picture = (await image.boundingBox())!;
  expect(picture.y).toBeGreaterThan(heading.y + heading.height - 1);
  expect(picture.width).toBeGreaterThan(window.width * 0.75);
  const middle = { x: picture.x + picture.width / 2, y: picture.y + picture.height / 2 };
  // The scrim below the picture, clear of the zoom controls in the middle.
  const scrim = { x: picture.x + 24, y: (picture.y + picture.height + window.height) / 2 };
  expect(scrim.y).toBeGreaterThan(picture.y + picture.height + 2);

  // A drag from the picture out onto the scrim keeps the viewer open, and so do a press on the
  // scrim released over the picture and a click on the picture itself.
  await page.mouse.move(middle.x, middle.y);
  await page.mouse.down();
  await page.mouse.move(scrim.x, scrim.y, { steps: 6 });
  await page.mouse.up();
  await page.mouse.move(scrim.x, scrim.y);
  await page.mouse.down();
  await page.mouse.move(middle.x, middle.y, { steps: 6 });
  await page.mouse.up();
  await page.mouse.click(middle.x, middle.y);
  await expect(viewer).toBeVisible();
  await expect(viewer).toContainText('1 of 2');

  // A click on the scrim closes it, returning focus to the image that opened it.
  await page.mouse.click(scrim.x, scrim.y);
  await expect(viewer).toBeHidden();
  await expect(tile).toBeFocused();

  // So does one in the heading's empty middle, over the scrim, and Close.
  await tile.focus();
  await page.keyboard.press('Enter');
  await expect(image).toBeVisible();
  await page.mouse.click(window.width / 2, heading.y + heading.height / 2);
  await expect(viewer).toBeHidden();
  await tile.focus();
  await page.keyboard.press('Enter');
  await viewer.getByRole('button', { name: 'Close image preview' }).click();
  await expect(viewer).toBeHidden();

  // Zoomed in, the picture reaches under the controls to the window's edges, and a click on it
  // there never closes the viewer.
  await tile.focus();
  await page.keyboard.press('Enter');
  await expect(image).toBeVisible();
  await page.mouse.move(middle.x, middle.y);
  await page.mouse.wheel(0, -1200);
  await expect.poll(async () => (await image.boundingBox())!.y).toBeLessThan(0);
  await page.mouse.click(scrim.x, scrim.y);
  await expect(viewer).toBeVisible();

  // With everything in the viewer selected, a drag still pans it and ends with its press.
  await page.keyboard.press('ControlOrMeta+A');
  const whole = await transform(image);
  await page.mouse.move(middle.x, middle.y);
  await page.mouse.down();
  await page.mouse.move(middle.x + 100, middle.y + 60, { steps: 6 });
  await page.mouse.up();
  const panned = await transform(image);
  expect(Math.abs(panned.x - whole.x - 100)).toBeLessThan(1.5);
  expect(Math.abs(panned.y - whole.y - 60)).toBeLessThan(1.5);
  await page.mouse.move(middle.x - 40, middle.y - 40, { steps: 4 });
  expect(await transform(image)).toEqual(panned);
});

const emit = (page: Page, event: unknown) =>
  page.evaluate((event) => (window as any).emitCapability(event), event);
/** Sends `prompt` and leaves its reply running, so the test reports what it does. */
async function run(page: Page, prompt: string, turn: number) {
  await page.getByLabel('Message', { exact: true }).fill(prompt);
  await page.getByRole('button', { name: 'Send message' }).click();
  await page.waitForFunction(
    (turn) => Object.keys((window as any).capabilityRuns ?? {}).length === turn,
    turn,
  );
  return page.evaluate(() => Object.keys((window as any).capabilityRuns).at(-1)!);
}
/** A call as its provider reports it: started, then done with what it returned. */
async function call(page: Page, id: string, fields: Record<string, unknown>, images = 0) {
  const tool = { id, category: 'tool', facts: [], sources: [], agents: [], ...fields };
  await emit(page, { kind: 'tool', tool: { ...tool, revision: 1, status: 'running' } });
  await emit(page, {
    kind: 'tool',
    tool: {
      ...tool,
      revision: 2,
      status: 'complete',
      output: { lines: images ? 0 : 1, bytes: images ? 0 : 3, ...(images ? { images } : {}) },
    },
  });
}
const picture = (page: Page, id: string, images = 1) =>
  call(
    page,
    id,
    { name: 'View image', operation: 'viewImage', path: `C:\\shots\\${id}.png` },
    images,
  );
const command = (page: Page, id: string) =>
  call(page, id, { name: 'Run command', operation: 'command', commandRun: true, command: id });
/** Edits a file, with the reply's recorded changes so far, as the computer running it reports them. */
async function editFile(page: Page, ids: string[]) {
  const id = ids.at(-1)!;
  await call(page, id, { name: 'Edit', operation: 'edit', path: `C:\\src\\${id}.ts` });
  await emit(page, {
    kind: 'filechanges',
    fileChanges: {
      revision: ids.length,
      edits: ids.map((id) => ({
        id,
        files: [
          {
            path: `C:\\src\\${id}.ts`,
            kind: 'modified',
            hunks: [{ oldStart: 1, oldLines: 1, newStart: 1, newLines: 1, lines: ['-a', '+b'] }],
          },
        ],
      })),
    },
  });
}

for (const from of ['a folded group', 'its own row'])
  test(`an image opened from ${from} of a running reply stays until it is closed, whatever the reply does next @webkit`, async ({
    page,
  }) => {
    await mockDesktop(page, 'capabilities');
    await page.goto('/');
    await keepFiles(page, { shot: { images: [[1440, 900]] } });
    await chooseTestFolder(page);
    await run(page, 'Look at the screen', 1);
    await emit(page, { kind: 'progress', id: 'p1', revision: 1, text: 'Looking at the screen.' });
    if (from === 'a folded group') {
      await editFile(page, ['first']);
      await picture(page, 'shot');
      await emit(page, { kind: 'progress', id: 'p2', revision: 1, text: 'It looks right.' });
      await page.locator('.activity-group > summary').click();
      await page.locator('.tool-card > summary').filter({ hasText: 'shot.png' }).click();
    } else {
      await picture(page, 'shot');
      await page.locator('.live-row > summary').filter({ hasText: 'shot.png' }).click();
    }
    const thumbnail = page.getByRole('button', { name: /^Open image 1/ });
    await thumbnail.click();
    const viewer = page.getByRole('dialog', { name: 'Image preview' });
    const image = viewer.getByAltText('Full size image returned by View image');
    await expect(image).toBeVisible();
    const composer = page.getByLabel('Message', { exact: true });
    /** The viewer is over everything, the picture in its middle and the composer beneath it. */
    const onTop = async () => {
      await expect(viewer).toBeVisible();
      await expect(page.locator('dialog:modal')).toHaveCount(1);
      expect(await image.evaluate(underPointer)).toBe(true);
      expect(await composer.evaluate(underPointer)).toBe(false);
    };
    await onTop();
    // The agent edits a file, which changes what every call's row is drawn from.
    await editFile(page, ['first', 'second']);
    await onTop();
    // Calls fold into their group's count above a row that stays, which moves that row.
    for (const id of ['build', 'test', 'lint']) await command(page, id);
    await onTop();
    // The row the reader opened is still open behind it.
    await expect(thumbnail).toHaveCount(1);
    await emit(page, { kind: 'text', text: 'The screen is right.' });
    await page.evaluate(() => (window as any).finishCapabilities('complete'));
    // The reply ended, and its work is a closed Work history.
    await expect(page.locator('.activity-summary')).not.toHaveAttribute('open', '');
    await expect(thumbnail).toHaveCount(0);
    await onTop();
    // Escape closes it, and the window answers again.
    await page.keyboard.press('Escape');
    await expect(viewer).toBeHidden();
    await composer.click();
    await expect(composer).toBeFocused();
  });

test('the viewer steps through a call’s own images apart from the files the chat shows', async ({
  page,
}) => {
  await mockDesktop(page, 'capabilities');
  await page.goto('/');
  await keepFiles(page, {
    toolu_shown: { images: Array(3).fill([1440, 900]) },
    pair: { images: Array(2).fill([800, 600]) },
    alone: { images: [[640, 480]] },
  });
  await chooseTestFolder(page);
  const runId = await run(page, 'Show me', 1);
  await picture(page, 'pair', 2);
  await emit(page, { kind: 'text', text: 'Three screens.\n\n<!-- files:shown -->' });
  await emit(page, {
    kind: 'sentfiles',
    sentFiles: {
      id: 'shown',
      revision: 1,
      runId,
      toolId: 'toolu_shown',
      files: screens(3).map((file, index) => ({ ...file, index, bytes: 220 })),
    },
  });
  await page.evaluate(() => (window as any).finishCapabilities('complete'));
  await page.getByLabel('Work history', { exact: true }).click();
  await page.locator('.activity-group > summary').click();
  await page.locator('.tool-card > summary').click();
  const viewer = page.getByRole('dialog', { name: 'Image preview' });
  await page
    .locator('.result-images')
    .getByRole('button', { name: /^Open image 1/ })
    .click();
  await expect(viewer).toContainText('1 of 2');
  await expect(viewer).toContainText('pair.png');
  await page.keyboard.press('ArrowRight');
  await expect(viewer).toContainText('2 of 2');
  await expect(viewer.getByRole('button', { name: 'Next file' })).toHaveAttribute(
    'aria-disabled',
    'true',
  );
  await page.keyboard.press('ArrowRight');
  await expect(viewer).toContainText('2 of 2');
  await page.keyboard.press('Escape');
  await expect(viewer).toBeHidden();
  // The files the reply showed are theirs alone too.
  await page
    .locator('.sent-gallery')
    .getByRole('button', { name: /^Open image 1/ })
    .click();
  await expect(viewer).toContainText('1 of 3');
  await expect(viewer).toContainText('screen-0.png');
});

test('an image the next one joins in a gallery stays as it was, and steps to it', async ({
  page,
}) => {
  await mockDesktop(page, 'capabilities');
  await page.goto('/');
  await keepFiles(page, {
    toolu_one: { images: [[1440, 900]] },
    toolu_two: { images: [[1440, 900]] },
  });
  await chooseTestFolder(page);
  const runId = await run(page, 'Take the shots', 1);
  const send = (id: string) =>
    emit(page, {
      kind: 'sentfiles',
      sentFiles: {
        id,
        revision: 1,
        runId,
        toolId: `toolu_${id}`,
        files: [{ ...screens(1)[0], name: `${id}.png`, index: 0, bytes: 220 }],
      },
    });
  await send('one');
  await page.getByRole('button', { name: /^Open image 1/ }).click();
  const viewer = page.getByRole('dialog', { name: 'Image preview' });
  const image = viewer.getByAltText('Full size one.png');
  await expect(image).toBeVisible();
  await expect(viewer.getByRole('button', { name: 'Next file' })).toHaveCount(0);
  await viewer.getByRole('button', { name: 'Actual size' }).click();
  await expect(viewer.getByTitle(/^Zoom, as a share/)).toHaveText('100%');
  // The second image draws both as one gallery, which draws the first anew.
  await send('two');
  await expect(page.locator('.sent-gallery .gallery-tile')).toHaveCount(2);
  await expect(viewer).toContainText('1 of 2');
  await expect(viewer.getByTitle(/^Zoom, as a share/)).toHaveText('100%');
  await viewer.getByRole('button', { name: 'Next file' }).click();
  await expect(viewer.getByAltText('Full size two.png')).toBeVisible();
  await expect(viewer).toContainText('2 of 2');
});

test('another chat coming on screen closes the viewer', async ({ page }) => {
  await mockDesktop(page, 'capabilities');
  await page.goto('/');
  await keepFiles(page, { toolu_pair: { images: Array(2).fill([1440, 900]) } });
  await chooseTestFolder(page);
  await reply(page, 'The first chat', [], 'Nothing to see.', 1);
  const first = await page.evaluate(
    () => JSON.parse(localStorage.getItem('test-workspace')!).conversations[0].id,
  );
  await page.getByRole('button', { name: 'New conversation', exact: true }).click();
  await chooseTestFolder(page);
  await reply(
    page,
    'The second chat',
    [{ id: 'pair', toolId: 'toolu_pair', files: screens(2) }],
    'Both screens:\n\n<!-- files:pair -->',
    2,
  );
  await page.getByRole('button', { name: /^Open image 1/ }).click();
  const viewer = page.getByRole('dialog', { name: 'Image preview' });
  await expect(viewer).toBeVisible();
  // An alert about the first chat opens it over the viewer.
  await page.evaluate(
    (id) => (window as any).emitTauriEvent('studio-notification-open', id),
    first,
  );
  await expect(page.getByTestId('message').filter({ hasText: 'Nothing to see' })).toBeVisible();
  await expect(viewer).toHaveCount(0);
  await page.getByLabel('Message', { exact: true }).click();
  await expect(page.getByLabel('Message', { exact: true })).toBeFocused();
});

test('a dialog hidden with what holds it gives the window back at the first press @webkit', async ({
  page,
}) => {
  await mockDesktop(page, 'capabilities');
  await page.goto('/');
  await chooseTestFolder(page);
  const composer = page.getByLabel('Message', { exact: true });
  // As one drawn inside a disclosure that closes: the window then answers nothing.
  await page.evaluate(() => {
    const holder = document.createElement('div');
    const dialog = document.createElement('dialog');
    dialog.id = 'held';
    document.body.append(holder);
    holder.append(dialog);
    dialog.showModal();
    holder.style.display = 'none';
  });
  expect(await composer.evaluate(underPointer)).toBe(false);
  const box = (await composer.boundingBox())!;
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
  await expect(page.locator('dialog:modal')).toHaveCount(0);
  await composer.click();
  await expect(composer).toBeFocused();
});
