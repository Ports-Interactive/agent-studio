import { describe, expect, it } from 'vitest';
import { historyFor, filesUndoneMark, type Conversation } from './domain';
import { summarizeFileChanges } from './file-changes';
import { mergeShared, sharedWorkspace } from './sync';
import {
  allUndone,
  anyUndone,
  isUndone,
  keptEdits,
  markUndone,
  mergeUndone,
  undoneEditsSchema,
} from './undone-edits';

type Marks = Parameters<typeof mergeUndone>[0];
const told = (revision: number, ...files: string[]): Marks => ({
  undoneEdits: { revision, files },
});
const whole = (revision: number): Marks => ({
  filesUndone: true,
  undoneEdits: { revision, files: ['a'], all: true },
});
/** The same whichever is this device's copy, and at rest once it was taken in. */
function together(a: Marks, b: Marks, both: Marks) {
  for (const [x, y] of [
    [a, b],
    [b, a],
    [both, a],
    [both, b],
  ])
    expect(JSON.parse(JSON.stringify(mergeUndone(x, y)))).toEqual(both);
}

describe('the marks of an Undo', () => {
  it('are those told last on every device, and go again', () => {
    together({}, told(1, 'a'), told(1, 'a'));
    together(told(1, 'a'), whole(2), whole(2));
    together(whole(1), told(2), told(2));
    together(whole(3), told(2), whole(3));
    together(told(1, 'a'), told(2, 'b'), told(2, 'b'));
  });

  it('are read beside what an earlier release says, which adds its mark at every sync', () => {
    const old = { filesUndone: true };
    const lingers = { filesUndone: true, ...told(2) };
    together({}, old, old);
    together(old, whole(1), whole(1));
    together(old, told(2), lingers);
    together(old, lingers, lingers);
    together(lingers, whole(3), whole(3));
    expect([allUndone(old), anyUndone(old)]).toEqual([true, true]);
    expect([allUndone(lingers), anyUndone(lingers)]).toEqual([false, false]);
    expect([allUndone(told(1, 'a')), anyUndone(told(1, 'a'))]).toEqual([false, true]);
  });

  it('are taken from the answer of the computer that undid them', () => {
    const message: Marks = {};
    const mark = { filesUndone: false, undoneEdits: { revision: 1, files: ['a'] } };
    expect([markUndone(message, mark), markUndone(message, mark)]).toEqual([true, false]);
    expect(message).toEqual({ undoneEdits: { revision: 1, files: ['a'] } });
    expect(markUndone(message, whole(2))).toBe(true);
    expect(allUndone(message)).toBe(true);
    expect(markUndone(message, { undoneEdits: { revision: 3, files: [] } })).toBe(true);
    expect(message).toEqual({ undoneEdits: { revision: 3, files: [] } });
    // One of an earlier release says no more than that everything is undone.
    expect(markUndone({}, { filesUndone: true })).toBe(true);
  });

  it('name files as the edits do, whatever their slashes, or from the folder on', () => {
    const message = told(1, 'C:\\tide\\src\\a.ts', 'src/b.ts');
    expect(isUndone(message, 'C:/tide/src/a.ts')).toBe(true);
    expect(isUndone(message, 'C:/tide/src/b.ts')).toBe(true);
    expect(isUndone(message, 'C:/tide/othersrc/b.ts')).toBe(false);
    expect(isUndone(message, 'a.ts')).toBe(false);
  });
});

const reply = (more: object) => ({
  id: '30000000-0000-4000-8000-000000000001',
  role: 'assistant' as const,
  status: 'complete' as const,
  createdAt: '2026-12-25T10:00:00.000Z',
  runId: '40000000-0000-4000-8000-000000000001',
  blocks: [{ type: 'markdown' as const, text: 'Done.' }],
  fileChanges: {
    revision: 1,
    edits: [
      {
        id: 'e',
        files: ['a.ts', 'b.ts'].map((path) => ({
          path,
          kind: 'modified' as const,
          hunks: [{ oldStart: 1, oldLines: 1, newStart: 1, newLines: 1, lines: ['-one', '+two'] }],
        })),
      },
    ],
  },
  ...more,
});
const chat = (more: object, historyRevision = 0) =>
  ({
    id: '50000000-0000-4000-8000-000000000001',
    title: 'Tides',
    titleStatus: 'generated',
    createdAt: '2026-12-25T10:00:00.000Z',
    updatedAt: `2026-12-25T10:00:0${historyRevision}.000Z`,
    historyRevision,
    settings: { provider: 'claude', model: '', reasoning: '', instructions: '' },
    messages: [reply(more)],
  }) as unknown as Conversation;

it('undone files are left out of what a chat changed, and its next reply hears of them', () => {
  const part = reply(told(1, 'a.ts'));
  expect(summarizeFileChanges([keptEdits(part)] as never).files.map((f) => f.path)).toEqual([
    'b.ts',
  ]);
  expect(keptEdits(reply({}))).toMatchObject(reply({}));
  expect(historyFor(chat(told(1, 'a.ts')))[0].text).toBe(`Done.${filesUndoneMark}`);
  expect(historyFor(chat({ filesUndone: true, ...told(2) }))[0].text).toBe('Done.');
});

it('a sync brings them back on a device that still has the mark, whichever of the two moved', () => {
  const workspace = (conversation: Conversation) =>
    sharedWorkspace({
      version: 2,
      conversations: [conversation],
      installation: { id: '60000000-0000-4000-8000-000000000001' },
      fleet: { computers: [], environments: [], accounts: [], connections: [] },
    } as never);
  const undone = workspace(chat(whole(1), 1));
  const back = workspace(chat(told(2), 2));
  for (const merged of [mergeShared(undone, undone, back), mergeShared(undone, back, undone)]) {
    expect(merged.conversations).toHaveLength(1);
    expect(allUndone(merged.conversations[0].messages[0])).toBe(false);
    expect(merged.conversations[0].messages[0].undoneEdits).toEqual({ revision: 2, files: [] });
  }
  // A device of an earlier release drops undoneEdits, and says again what it knows.
  const older = workspace(chat({ filesUndone: true }, 2));
  const [kept] = mergeShared(back, back, older).conversations;
  expect(allUndone(kept.messages[0])).toBe(false);
  // Taken in by that device, it changes nothing there.
  const [there] = JSON.parse(
    JSON.stringify(mergeShared(older, older, workspace(kept))),
  ).conversations;
  expect(there.messages[0].filesUndone).toBe(true);
  expect(undoneEditsSchema.safeParse(there.messages[0].undoneEdits).success).toBe(true);
});
