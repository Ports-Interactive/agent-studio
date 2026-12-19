import assert from 'node:assert/strict';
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
