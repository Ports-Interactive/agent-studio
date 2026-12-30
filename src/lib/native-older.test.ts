// What an older Mac's WebKit lacks and the native window brings, for the page of its web views and for every frame in it
// (native/web/src/older.js).
import { readFileSync } from 'node:fs';
import { createContext, runInContext } from 'node:vm';
import { expect, test } from 'vitest';

const older = readFileSync('native/web/src/older.js', 'utf8');

/** Another world of JavaScript, as today's or without what came with Safari 14.1 and 15.4. */
function world(old: boolean) {
  const own = createContext({
    crypto: {
      getRandomValues: (bytes: Uint8Array<ArrayBuffer>) => crypto.getRandomValues(bytes),
      ...(!old && { randomUUID: () => 'its own' }),
    },
  });
  if (old)
    runInContext(
      `for (const name of ['at', 'findLast', 'findLastIndex']) delete Array.prototype[name];
       delete String.prototype.at; delete Object.getPrototypeOf(Uint8Array).prototype.at;
       delete Object.hasOwn; delete globalThis.WeakRef;`,
      own,
    );
  return {
    runs: (code: string) => runInContext(code, own),
    says: (code: string) => runInContext(`JSON.stringify(${code})`, own) as string,
  };
}

const asked = `[
  [1, 2, 3].at(-1), [1, 2, 3].at(0), [].at(-1) ?? null, 'abc'.at(-2), new Uint8Array([7, 8]).at(-1),
  [5, 6, 7].findLast((item) => item < 7), [5].findLast((item) => item > 5) ?? null,
  [5, 6, 7].findLastIndex((item) => item < 7), [].findLastIndex(() => true),
  Object.hasOwn({ a: 1 }, 'a'), Object.hasOwn({}, 'toString'), new WeakRef([4]).deref()[0],
]`;
const answers = '[3,1,null,"b",8,6,null,1,-1,true,false,4]';

test('an older browser gets what the page goes by', () => {
  const old = world(true);
  expect(() => old.says(asked)).toThrow(/not a function/);
  old.runs(older);
  expect(old.says(asked)).toBe(answers);
  const [first, second] = JSON.parse(old.says('[crypto.randomUUID(), crypto.randomUUID()]'));
  expect(first).toMatch(/^[\da-f]{8}-[\da-f]{4}-4[\da-f]{3}-[89ab][\da-f]{3}-[\da-f]{12}$/);
  expect(first).not.toBe(second);
  // None of it is met by what goes through a list by its names.
  expect(
    old.says('(() => { const all = []; for (const name in [1]) all.push(name); return all; })()'),
  ).toBe('["0"]');
});

test('what a page took out of itself is held no longer', () => {
  const old = world(true);
  old.runs(older);
  old.runs('const drawn = { isConnected: true }; const known = new WeakRef(drawn);');
  expect(old.runs('known.deref() === drawn')).toBe(true);
  expect(old.runs('drawn.isConnected = false; known.deref()')).toBe(undefined);
  expect(old.runs('Object.values(known).includes(drawn)')).toBe(false);
});

test("one of today's keeps its own", () => {
  const now = world(false);
  const names = '[Array.prototype.at, Array.prototype.findLastIndex, Object.hasOwn, WeakRef]';
  const own = now.runs(names);
  now.runs(older);
  expect([...now.runs(names)].every((kind, at) => kind === own[at])).toBe(true);
  expect(now.says('crypto.randomUUID()')).toBe('"its own"');
  expect(now.says(asked)).toBe(answers);
});

test('the page has it before anything else', () => {
  const page = readFileSync('native/web/src/host.ts', 'utf8');
  expect(/^import .*$/m.exec(page)?.[0]).toBe("import './older.js';");
});
