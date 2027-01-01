// What the tests of the owner's rules in the native window go by outside of it (native/src/rules): the places the
// pictures have, and the exceptions as the script lists them.
//   node native/pictures/mock/window.mjs --list     writes the places again after a change to them or the sample world
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { expect, test } from 'vitest';
import { exceptions, exceptionsOf, rulesOf } from '../../scripts/native-exceptions.mjs';

const pictures = new URL('../../native/pictures/', import.meta.url);
const text = (path: string) =>
  readFileSync(new URL(path, pictures), 'utf8').replaceAll('\r\n', '\n');

test('the places the rules are held at are those of the pictures', () => {
  const listed = execFileSync(process.execPath, ['mock/window.mjs', '--list', '-'], {
    cwd: pictures,
    encoding: 'utf8',
    maxBuffer: 1 << 28,
  });
  expect(
    listed === text('workspaces/places.json'),
    'node native/pictures/mock/window.mjs --list',
  ).toBe(true);
});

const rules = rulesOf(text('../markup/src/rules.rs'));

test('every rule has a way to write an exception to it', () => {
  expect(Object.keys(rules)).toHaveLength(10);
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
    let own = el("p").child(")");
    let own = own . may_move (r#"As "1.x" has it"#);
    let says = "a.may_move(\\"in a text\\")";
    el("i").may_be_faint("\\t").may_be_slow("no rule any more").may_need_room("\\u{20}")
`;
  expect(exceptionsOf(written, 'a.rs', rules).map((own) => [own.may, own.why, own.line])).toEqual([
    ['may_move', 'It rises into its place, as in "1.x"', 4],
    ['may_cover', 'It lies over it', 6],
    ['may_stay_open', '', 9],
    ['may_move', 'As "1.x" has it', 12],
    ['may_be_faint', '\t', 14],
    ['may_need_room', ' ', 14],
  ]);
});

test('an exception is known by the element it is written on', () => {
  const element = (text: string) => exceptionsOf(text, 'a.rs', rules).map((own) => own.element);
  const field = 'el("input").key("name").says(format!("({})", 1)).may_move("Why")';
  expect(element(`el("div.page").child(${field})`)).toEqual(['el("input"), key "name"']);
  // The same words on the whole page are another exception.
  expect(element('el("div.page").child(el("input").key("name")).may_move("Why")')).toEqual([
    'el("div.page")',
  ]);
  expect(element('let row = el("div.row");\nrow.may_move("Why")')).toEqual(['row = el("div.row")']);
  // Its key may come after: on another element it is another exception.
  const keyed = (key: string) =>
    `el("button").may_move("With (the) title").says(")").key("${key}")`;
  expect(element(keyed('nav'))).toEqual(['el("button"), key "nav"']);
  expect(element(keyed('remove'))).toEqual(['el("button"), key "remove"']);
});

test('every exception of the window says why', () => {
  expect(exceptions().filter((own) => !own.why.trim())).toEqual([]);
});
