import assert from 'node:assert/strict';
import { readFileSync, existsSync, realpathSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { revisionJourney } from '../src/revisions/qa.mjs';

export async function revision(route, data, driver) {
  const { press, input, until, type, saved, state } = driver;
  const notes = () => saved().chats.find((c) => c.id === data.chat);
  const slash = async (command) => {
    await press('composer-text');
    input('home');
    await type('/' + command + ' ');
    await press('submit');
  };
  const top = async (key) => {
    let frame = state();
    if (!frame.controls[key] || frame.controls[key][1] < 96) {
      if (!frame.controls['go-first']) await press('conversation-actions');
      await press('go-first');
      await until((s) => s.controls[key]?.[1] >= 90, 'First action ' + key);
    }
    await press(key);
  };
  const act = async (which) => {
    const [prompt, reply, , last] = notes().messages;
    switch (which) {
      case 'select': {
        if (!state().controls['open-' + data.chat]) {
          await press('History');
          await until((s) => s.controls['open-' + data.chat], 'Find previous session');
        }
        return press('open-' + data.chat);
      }
      case 'fork-first':
        return top('fork-' + reply.id);
      case 'fork': {
        if (!state().controls['chat-fork']) await press('conversation-actions');
        return press('chat-fork');
      }
      case 'restore':
        return press('undo-rewind');
      case 'rewind-first':
        return top('rewind-' + prompt.id);
      case 'undo-last':
        return press('undo-edits-' + last.id);
      case 'rewind':
      case 'import':
      case 'undo':
        return slash(which);
      default:
        throw new Error('Unknown revision control');
    }
  };
  await revisionJourney(route, { ...driver, act });
  assert.equal(state().failedSave, false);
  console.log('Revision journey', route, 'passed through product controls');
}

export async function viewerRevision({ desktop, state, press, until, name, shot, type }) {
  const data = desktop.historyData;
  const project = join(realpathSync(data.profile), 'projects', 'Revise');
  assert.equal(realpathSync(data.project), project);
  const fruit = () => readFileSync(join(project, 'fruit.txt'), 'utf8').trim();
  const leaf = () => existsSync(join(project, 'leaf.txt'));
  const saved = () => desktop.saved().chats;
  const original = () => saved().find(c => c.id === data.chat);
  const chat = original();
  const [,,last,reply] = chat.messages;
  const revision = chat.historyRevision || 0;
  const completed = reply.filesUndone === true;
  const remote = async (test, label) => {
    const end = Date.now() + 18000;
    while (Date.now() < end) {
      if (test(original())) return;
      await pause(100);
    }
    throw Error(label);
  };
  const idle = s => !s.saving && !s.busyHistory && !s.revision.dialog;
  const rewind = 'rewind-' + last.id;
  const undo = 'undo-edits-' + reply.id;
  const fork = 'fork-' + reply.id;
  await press('open-nav');
  await until(s => s.drawer, 'Show conversations');
  if (!(await state()).controls['open-' + data.chat]) await press('History');
  await press('open-' + data.chat);
  await until(s => !s.drawer && s.messages === 4 && s.controls[rewind], 'Open notes on phone');
  await shot('revision-start');
  assert.equal(fruit(), completed ? 'Pear' : 'Peach');
  assert.equal(leaf(), !completed);
  if (!completed) {
    await press(undo);
    await until(s => s.revision.dialog === 'undo' && !s.revision.busy &&
      s.revision.count === 2 && !s.revision.error, 'Read the host file checkpoint');
    await shot('revision-undo');
    await press('revision-cancel');
    await until(idle, 'Dismiss the remote preview');
    assert.equal(fruit(), 'Peach');
    assert(leaf());
  }
  await press(rewind);
  await until(s => s.rewound && s.messages === 2 && s.draft === last.blocks[0].text.length &&
    s.attachments === 1 && idle(s), 'Restore text and attachment');
  await remote(c => c.historyRevision === revision + 1 && c.rewind?.removed?.length === 2,
    'Desktop persisted mobile rewind');
  await shot('revision-draft');
  await press('undo-rewind');
  await until(s => !s.draft && !s.attachments && !s.rewound && s.messages === 4 && idle(s),
    'Restore all four messages');
  await remote(c => c.historyRevision === revision + 2 && c.messages.length === 4 && !c.rewind,
    'Desktop persisted mobile restore');
  assert.deepEqual(original().messages.map(m => m.id), chat.messages.map(m => m.id));
  if (!completed) {
    await press(undo);
    await until(s => s.revision.count === 2 && !s.revision.busy, 'Revalidate host checkpoint');
    await press('revision-confirm');
    await until(s => idle(s) && s.filesUndone, 'Undo files on desktop');
    await remote(c => c.historyRevision === revision + 3 && c.messages[3].filesUndone,
      'Desktop persisted file receipt');
    assert.equal(fruit(), 'Pear');
    assert(!leaf());
  } else {
    assert(!(await state()).controls[undo], 'Do not allow duplicate file restoration');
  }
  await shot('revision-undone');
  const siblings = new Set(saved().map(c => c.id));
  await press(fork);
  await until(s => idle(s) && s.messages === 4 && s.chats === siblings.size + 1,
    'Fork on phone');
  const created = () => saved().find(c => !siblings.has(c.id));
  await remote(() => created()?.forkedFrom?.[0] === data.chat, 'Desktop received fork');
  assert.equal(created().messages.length, 4);
  assert(!created().messages.some(m => chat.messages.some(n => m.id === n.id)));
  await shot('revision-fork');
  await type('/import ');
  await press('submit');
  await until(s => !s.draft && s.warning && !s.revision.dialog, 'Imports require desktop');
  console.log(name, 'PWA history revision, desktop file receipt, fork and import guard passed');
}
