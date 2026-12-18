// Produce fixture bytes with the actual 1.x release asset staging function.
// The generated signing key lives only in this process. The caller provides
// an empty disposable directory and no real repository, feed or credentials.
import assert from 'node:assert/strict';
import { createHash, generateKeyPairSync, sign } from 'node:crypto';
import { mkdirSync, readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { stageAssets } from '../../../scripts/release.ts';

assert.deepEqual(readdirSync('.'), []);
const version = '2.1.1';
const { publicKey, privateKey } = generateKeyPairSync('ed25519');
const key = publicKey.export({ type: 'spki', format: 'der' }).subarray(-32);
const b64 = (bytes) => Buffer.from(bytes).toString('base64');
const publicText = b64(
  'untrusted comment: synthetic\n' + b64(Buffer.concat([Buffer.from('Ed12345678'), key])) + '\n',
);
const input = 'packages';
mkdirSync(input);
for (const [name, bytes] of [
  ['Synthetic_x64-setup.exe', Buffer.from('MZ synthetic')],
  ['Synthetic_x64_en-US.msi', Buffer.from('d0cf11e0a1b11ae1', 'hex')],
  ['Synthetic_amd64.AppImage', Buffer.from('7f454c4600000000414902', 'hex')],
  ['Synthetic_amd64.deb', Buffer.from('test')],
  ['Synthetic_universal.dmg', Buffer.from('test')],
  ['Synthetic.app.tar.gz', Buffer.from('1f8b08', 'hex')],
]) {
  const path = join(input, name);
  writeFileSync(path, bytes, { flag: 'wx' });
  if (name.endsWith('.deb') || name.endsWith('.dmg')) continue;
  const comment = 'timestamp:123\tfile:' + name + '\tversion:' + version;
  const digest = createHash('blake2b512').update(bytes).digest();
  const raw = sign(null, digest, privateKey);
  const box = Buffer.concat([Buffer.from('ED12345678'), raw]);
  const global = sign(null, Buffer.concat([raw, Buffer.from(comment)]), privateKey);
  const encoded = b64(
    'untrusted comment: synthetic\n' +
      b64(box) +
      '\ntrusted comment: ' +
      comment +
      '\n' +
      b64(global) +
      '\n',
  );
  writeFileSync(path + '.sig', encoded, { flag: 'wx' });
}
const manifest = stageAssets({
  input,
  output: 'staged',
  repo: 'isolated/gpui-fixture',
  version,
  publicKey: publicText,
  notes: 'Synthetic verification only.',
  date: new Date(0),
});
assert.equal(Object.keys(manifest.platforms).length, 8);
writeFileSync('public.txt', publicText, { flag: 'wx' });
