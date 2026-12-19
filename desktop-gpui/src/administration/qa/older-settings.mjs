// A second synthetic 1.x client edits instructions without knowing about
// custom icons. The incremental relay must recover the field once.
import assert from 'node:assert/strict';
import { eventually } from '../../../relay-client/tests/leases.mjs';

export async function omittedSettings({ relay, page, name, call, saved }) {
  assert.equal(new URL(relay.origin).hostname, '127.0.0.1');
  const { meta, revision } = await call('v1/state/meta');
  const icon = {
    environmentId: meta.fleet.environments[0].id,
    path: '/legacy-owner/' + name,
    icon: 'code',
    chosenAt: new Date().toISOString(),
  };
  meta.folderIcons = [icon];
  await call('v1/state/patch', { revision, meta });
  const instructions = 'Earlier settings client ' + name;
  const check = (record) => ({
    edited: record.codexInstructions === instructions,
    icon:
      record.folderIcons?.some((entry) => entry.path === icon.path && entry.icon === icon.icon) ??
      false,
    empty: record.folderIcons?.length === 0,
  });
  // Read only the artificial fields from the isolated verified profile.
  const local = async () => {
    if (!page) return check(saved().meta);
    return page.evaluate(
      async ({ icon, instructions }) => {
        if (location.hostname !== '127.0.0.1') throw Error('Expected a local test');
        const db = await new Promise((resolve, reject) => {
          const req = indexedDB.open('studio-gpui.relay', 1);
          req.onsuccess = () => resolve(req.result);
          req.onerror = () => reject(req.error);
        });
        try {
          const tx = db.transaction('workspace', 'readonly');
          const req = tx.objectStore('workspace').get(':index');
          const bytes = await new Promise((resolve, reject) => {
            tx.oncomplete = () => resolve(req.result);
            tx.onabort = () => reject(tx.error);
          });
          if (!bytes) return {};
          const index = JSON.parse(new TextDecoder().decode(bytes));
          const record = index.localMeta ?? index.baseMeta;
          return {
            edited: record.codexInstructions === instructions,
            icon:
              record.folderIcons?.some(
                (entry) => entry.path === icon.path && entry.icon === icon.icon,
              ) ?? false,
            empty: record.folderIcons?.length === 0,
          };
        } finally {
          db.close();
        }
      },
      { icon, instructions },
    );
  };
  await eventually(
    async () => (await local()).icon && check(saved().meta).icon,
    'Store the custom icon before the older client edits',
  );
  const other = await call('v1/state/meta');
  delete other.meta.folderIcons;
  other.meta.codexInstructions = instructions;
  const omitted = await call('v1/state/patch', { revision: other.revision, meta: other.meta });
  await eventually(
    async () => (await local()).edited && check(saved().meta).edited,
    'Apply the unrelated instruction',
  );
  assert((await local()).icon, 'Keep the icon omitted by the older writer');
  assert(check(saved().meta).icon, 'Keep the original icon in the native workspace');
  await eventually(
    async () => check((await call('v1/state/meta')).meta).icon,
    'Repair the omission for a newly paired device',
  );
  const polls = relay.counts.get('GET /v1/state/revision');
  const writes = relay.counts.get('POST /v1/state/patch');
  await eventually(
    () => relay.counts.get('GET /v1/state/revision') >= polls + 5,
    'Do not repeat the repair during idle polling',
  );
  assert.equal(relay.counts.get('POST /v1/state/patch'), writes);
  const clear = await call('v1/state/meta');
  assert.equal(clear.metaRevision, omitted.metaRevision + 1);
  assert(check(clear.meta).icon);
  clear.meta.folderIcons = [];
  await call('v1/state/patch', { revision: clear.revision, meta: clear.meta });
  await eventually(
    async () => (await local()).empty && check(saved().meta).empty,
    'Honor an explicit empty icon list',
  );
  console.log(name, 'passed omitted field preservation, idle polling and explicit clear');
}
