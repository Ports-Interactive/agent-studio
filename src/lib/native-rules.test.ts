// What the tests of the owner's rules in the native window go by outside of it (native/src/rules): the places the
// pictures have, and the exceptions as the script lists them.
//   node native/pictures/mock/window.mjs --list     writes the places again after a change to them or the sample world
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { expect, test } from 'vitest';
import { exceptions, exceptionsOf, rulesOf } from '../../scripts/native-exceptions.mjs';

const pictures = new URL('../../native/pictures/', import.meta.url);
const text = (path: string) => readFileSync(new URL(path, pictures), 'utf8').replaceAll('\r\n', '\n');

test('the places the rules are held at are those of the pictures', () => {
  const listed = execFileSync(process.execPath, ['mock/window.mjs', '--list', '-'], {
    cwd: pictures,
    encoding: 'utf8',
    maxBuffer: 1 << 28,
  });
  expect(listed === text('workspaces/places.json'), 'node native/pictures/mock/window.mjs --list').toBe(true);
});

const rules = rulesOf(text('../markup/src/rules.rs'));

test('every rule has a way to write an exception to it', () => {
  expect(Object.keys(rules)).toHaveLength(11);
  expect(rules.may_move).toBe('Everything else stays where it is');
});

test('exceptions are found with their reasons, however they are written', () => {
  const written = `
    /// el("div").may_move("an example")
    el("div.start")
        .key("welcome").may_move("It rises into its place, \\
            as in \\"1.x\\"")
        .may_cover(
            "It lies over it",
        )
        .may_stay_open(WHY)
        .maybe("not one")
`;
  expect(exceptionsOf(written, 'a.rs', rules).map((own) => [own.may, own.why, own.line])).toEqual([
    ['may_move', 'It rises into its place, as in "1.x"', 4],
    ['may_cover', 'It lies over it', 6],
    ['may_stay_open', '', 9],
  ]);
});

test('every exception of the window says why', () => {
  expect(exceptions().filter((own) => !own.why.trim())).toEqual([]);
});
