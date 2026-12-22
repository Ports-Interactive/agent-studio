import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';

const read = (path: string) => JSON.parse(readFileSync(path, 'utf8'));

// The native window's installers (scripts/native-package.mjs) replace 1.x's in place, and each copy
// finds the other's updates: under the same names and identity, from the same feed, by the same key.
it('gives the native window the names, the feed and the key of 1.x', () => {
  const { $schema, productName, identifier, plugins, bundle } = read('src-tauri/tauri.conf.json');
  const icon = bundle.icon.map((path: string) => `../src-tauri/${path}`);
  expect(read('native/tauri.conf.json')).toEqual({
    ...{ $schema, productName, identifier, plugins },
    bundle: { ...bundle, icon },
  });
});
