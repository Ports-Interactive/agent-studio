import { describe, expect, it } from 'vitest';
import { cutOffShown, stopsInARow, wasDoing } from './after-stop';
import { stillAsks, wentOn } from './cut-off';
import type { Conversation, Message } from './domain';
import { waitsAfterStop } from './started-chats';

const at = (time: string) => `2026-12-28T${time}:00.000Z`;
let made = 0;
const message = (role: Message['role'], more: Partial<Message> = {}): Message => ({
  id: `m${++made}`,
  role,
  status: 'complete',
  createdAt: at('20:00'),
  blocks: [],
  ...more,
});
const cut = (time: string, by = 'computer', more: Partial<Message> = {}) =>
  message('assistant', { status: 'cancelled', cutOff: { at: at(time), by }, ...more });
const asked = (time: string) =>
  cut(time, 'computer', { cutOff: { at: at(time), by: 'computer', asked: true } });
const saved = (time: string) =>
  cut(time, 'computer', { cutOff: { at: at(time), by: 'computer', saved: true } });
const wentAgain = (by = 'computer') => message('user', { afterStop: { by } });
const call = (status: string, more = {}) => ({
  type: 'activity' as const,
  text: '',
  tool: {
    id: 'call',
    revision: 1,
    category: 'tool',
    status,
    name: 'Bash',
    command: 'npm test',
    facts: [],
    sources: [],
    agents: [],
    ...more,
  },
});
const blocks = (...own: unknown[]) => ({ blocks: own }) as Pick<Message, 'blocks'>;

describe('what the end of a cut-off chat shows', () => {
  it('counts stops soon after one another, as the native window does', () => {
    expect(stopsInARow([message('user'), cut('20:46')])).toBeUndefined();
    expect(stopsInARow([message('user'), cut('20:46'), wentAgain(), cut('20:55')])).toEqual({
      count: 2,
      minutes: 9,
    });
    const thrice = [cut('20:46'), wentAgain(), cut('20:55'), wentAgain(), cut('21:30')];
    expect(stopsInARow(thrice)).toEqual({ count: 3, minutes: 44 });
    // Another day's, one its user went on from with words of their own, and a restart it saved for.
    expect(stopsInARow([cut('10:00'), wentAgain(), cut('20:55')])).toBeUndefined();
    expect(stopsInARow([cut('20:46'), message('user'), cut('20:55')])).toBeUndefined();
    expect(stopsInARow([saved('20:46'), wentAgain(), cut('20:55')])).toBeUndefined();
    expect(stopsInARow([cut('20:46'), wentAgain(), saved('20:55')])).toBeUndefined();
    expect(stopsInARow([])).toBeUndefined();
  });

  it('says what its agent was at', () => {
    expect(wasDoing(blocks(call('running')))).toBe('running npm test');
    // Between two calls its model thinks, and a call its CLI had begun was cut off with it.
    expect(wasDoing(blocks(call('complete')))).toBe('thinking');
    expect(wasDoing(blocks(call('cancelled')))).toBe('running npm test');
    const said = { type: 'activity', text: 'The tests come next.' };
    expect(wasDoing(blocks(call('running'), said))).toBe('running npm test');
    expect(wasDoing(blocks({ type: 'markdown', text: 'It is' }))).toBe('writing');
    // A chat held without its work tells nothing of it.
    expect(wasDoing(blocks())).toBe('');
  });

  it('has a card where the chat ends, and a line where it went on', () => {
    const first = cut('20:46', 'quit', blocks(call('running')));
    const messages = [message('user'), first];
    expect(cutOffShown(messages, 1)).toEqual({
      title: 'Cut off as Agent Studio was closed',
      card: { at: at('20:46'), doing: 'running npm test' },
    });
    // Where the app had it go on, the message after it says so, and else nothing would.
    expect(cutOffShown([...messages, wentAgain('quit')], 1)).toBeUndefined();
    expect(cutOffShown([...messages, message('user')], 1)).toEqual({
      title: 'Cut off as Agent Studio was closed',
    });
    expect(
      cutOffShown([cut('20:46', 'app'), wentAgain('app'), cut('20:47', 'app')], 2)?.title,
    ).toBe('Cut off twice in a minute');
    expect(cutOffShown([message('user'), saved('20:46')], 1)).toEqual({
      title: 'Ended for the restart',
      card: { at: at('20:46'), doing: 'saved where it stood' },
    });
    expect(cutOffShown([message('user'), asked('20:46')], 1)?.title).toBe(
      'Cut off for the restart',
    );
    expect(cutOffShown([saved('20:46'), wentAgain('none')], 0)).toBeUndefined();
    expect(wentOn({ by: 'none' })).toBe('Went on: no restart');
    // Any other reply has none of it, nor one that runs again on another computer.
    expect(cutOffShown([message('assistant')], 0)).toBeUndefined();
    expect(cutOffShown([cut('20:46', 'app', { status: 'running' })], 0)).toBeUndefined();
  });

  it('still takes the answer to what it had asked, but not to a plan', () => {
    const one = { id: 'one', status: 'pending' } as NonNullable<Message['questions']>[number];
    expect(stillAsks(cut('20:46', 'app', { questions: [one] }))).toBe(true);
    expect(stillAsks(cut('20:46', 'app', { questions: [{ ...one, status: 'answered' }] }))).toBe(
      false,
    );
    const plan = { ...one, planApproval: { action: 'exit', text: 'A plan' } } as typeof one;
    expect(stillAsks(cut('20:46', 'app', { questions: [plan] }))).toBe(false);
    // One its user stopped asks nothing any more.
    expect(stillAsks(message('assistant', { questions: [one] }))).toBe(false);
    // Whether it asks for more than the one that is answered now.
    const other = (own: { id: string }) => own.id !== 'one';
    const both = cut('20:46', 'app', { questions: [one, { ...one, id: 'two' }] });
    expect(stillAsks(both, other)).toBe(true);
    expect(stillAsks(cut('20:46', 'app', { questions: [one, plan] }), other)).toBe(false);
  });
});

it('waits for its user, but where it works for a chat that waits so itself', () => {
  const chat = (id: string, messages: Message[], more: Partial<Conversation> = {}) =>
    ({ id, messages, ...more }) as Conversation;
  const task = message('user', { senders: [{ chatId: 'starter', name: 'It' }] });
  const under = chat('under', [task, cut('20:46')], { startedBy: { chatId: 'starter' } });
  const goes = chat('starter', [message('user'), message('assistant')]);
  const stopped = chat('starter', [message('user'), cut('20:46')]);
  expect(waitsAfterStop(stopped, () => undefined)).toBe(true);
  expect(waitsAfterStop(under, () => stopped)).toBe(false);
  expect(waitsAfterStop(under, () => goes)).toBe(true);
  expect(waitsAfterStop(under, () => undefined)).toBe(true);
  // One the user wrote in goes on for them, and one that went on for its starter still works for it.
  const own = chat('under', [task, cut('20:46'), message('user'), cut('20:50')], {
    startedBy: { chatId: 'starter' },
  });
  expect(waitsAfterStop(own, () => stopped)).toBe(true);
  const again = chat('under', [task, cut('20:46'), wentAgain(), cut('20:50')], {
    startedBy: { chatId: 'starter' },
  });
  expect(waitsAfterStop(again, () => stopped)).toBe(false);
  // One that another stop cut off before the starter's reply began is no part of what goes on with it.
  const later = chat('starter', [
    message('user'),
    cut('21:00', 'computer', { createdAt: at('20:55') }),
  ]);
  expect(waitsAfterStop(under, () => later)).toBe(true);
  // One whose CLI began that reply by itself, after the work both had saved, still goes on with it.
  const turn = structuredClone(later);
  Object.assign(turn.messages[1].cutOff!, { saved: true, since: at('20:30') });
  expect(waitsAfterStop(under, () => turn)).toBe(false);
  expect(waitsAfterStop({ ...stopped, archived: true }, () => undefined)).toBe(false);
  expect(waitsAfterStop(goes, () => undefined)).toBe(false);
});
