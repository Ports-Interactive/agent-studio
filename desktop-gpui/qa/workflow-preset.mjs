// No desktop is paired with these fresh workspaces. A browser can create and edit the
// genuine 1.x preset, but cannot drive it. Reject any job or non-loopback request.
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium, webkit } from 'playwright';
import { pwaFixture, testDevice } from '../relay-client/tests/fixture.mjs';
import { originalReviews } from '../workflow-engine/tests/preset.mjs';
import { definitionSchema } from '../../src/lib/workflow-model.ts';
import { workflowViewer } from './workflow-journey.mjs';

const root = fileURLToPath(new URL('../../artifacts/gpui/', import.meta.url));
mkdirSync(root, { recursive: true });
const out = mkdtempSync(join(root, 'workflow-preset-'));
console.log(out);

for (const engine of [chromium, webkit]) {
  if (process.env.STUDIO_TEST_WEB && process.env.STUDIO_TEST_WEB !== engine.name()) continue;
  const relay = await pwaFixture();
  try {
    const peer = testDevice(relay);
    const list = async () => (await peer.call('v1/workflows/list', { since: 0 })).docs;
    assert.equal((await list()).length, 0);
    await workflowViewer(engine, relay, out, async ({ until, page, press, shot }) => {
      await page.route('**/v1/jobs*', (route) => route.abort());
      await press('open-nav');
      await press('nav-workflow');
      const { width, height } = page.viewportSize();
      await until((s) => s.drawer && s.workflows?.scratch, 'Workflow mode');
      await page.touchscreen.tap(width - 5, height / 2);
      await until((s) => !s.drawer && s.controls['flow-kind-0'], 'Start static workflow');
      await press('flow-kind-0');
      await shot('presets');
      relay.fault = 'fail-workflow';
      await press('flow-preset-0');
      await until(
        (s) => s.workflows.error && !s.workflows.pending && s.workflows.scratch,
        'Refused creation leaves the draft available',
      );
      assert.equal((await list()).length, 0);
      relay.fault = 'lose-workflow';
      await press('flow-preset-0');
      await until(
        (s) =>
          s.workflows.editing &&
          !s.workflows.error &&
          s.workflows.steps === 5 &&
          s.workflows.links === 4 &&
          !s.workflows.issues &&
          s.controls['flow-card-1'],
        'Verify the committed preset after a lost receipt',
      );
      await shot('review-graph');
      const entries = await list();
      assert.equal(entries.length, 1);
      const id = entries[0].id;
      const read = async () => {
        const { docs } = await peer.call('v1/workflows/read', { ids: [id], events: {} });
        assert.equal(docs.length, 1);
        return docs[0];
      };
      const initial = await read();
      const actual = definitionSchema.parse(initial.body);
      const zone = await page.evaluate(
        () => Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC',
      );
      assert.deepEqual(actual, originalReviews(actual, actual.createdAt, zone));
      assert.equal(initial.revision, 1);
      await press('flow-zoom-0');
      await press('flow-zoom-1');
      await press('flow-zoom-2');
      await shot('refit');
      await press('flow-card-1');
      await until(
        (s) => s.workflows.panel === 'step' && s.controls['flow-step-title'],
        'Edit the Review agent',
      );
      await shot('review-editor');
      await press('flow-step-title');
      await page.waitForFunction(() =>
        ['TEXTAREA', 'INPUT'].includes(document.activeElement?.tagName),
      );
      await page.keyboard.press('Control+a');
      relay.fault = 'fail-workflow';
      await page.keyboard.insertText('Review again');
      await until((s) => s.controls['flow-retry'] && s.workflows.error, 'Expose an unsaved edit');
      assert.deepEqual((await read()).body, initial.body);
      // A second device updates another field under CAS. Retrying the local
      // edit must preserve both changes even if a poll observes it first.
      const peerEdit = structuredClone(initial.body);
      peerEdit.description = 'Shared update';
      const changed = await peer.call(
        'v1/workflows/' + id,
        { kind: 'definition', expected: 1, events: [], body: peerEdit },
        'PUT',
      );
      assert.equal(changed.ok, true);
      await shot('edit-failed');
      await press('flow-retry');
      await until(
        (s) => s.workflows.revision === 3 && !s.workflows.error && !s.workflows.pending,
        'Merge and retry revision three',
      );
      const next = await read();
      assert.equal(next.body.description, peerEdit.description);
      assert.equal(next.body.graph.nodes[1].title, 'Review again');
      assert.deepEqual(next.body.graph.edges, initial.body.graph.edges);
      assert.equal((await list()).length, 1);
      await press('flow-close-settings');
      await until((s) => s.workflows.panel === 'closed', 'Dismiss settings');
      await shot('review-recovered');
      console.log(
        engine.name(),
        'verified 1.x preset, lost receipt, refused edit, concurrent update and retry',
      );
    });
    assert.equal(relay.counts.get('POST /v1/jobs') || 0, 0);
  } finally {
    await relay.close();
  }
}
