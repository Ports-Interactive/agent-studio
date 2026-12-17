import { describe, expect, it } from 'vitest';
import { heldPlan, limitNotes, startedPlan } from './auto-continue';
import {
  initialWorkspace,
  settingsFor,
  type Conversation,
  type Message,
  type ProviderId,
} from './domain';
import { forkConversation } from './forks';
import { atLimit, limitedUntil, limitLeft, limitWait, namedReset } from './limit-resets';
import type { AutoContinue } from './usage-limits';

const line = "You've hit your session limit · resets 1:50pm (America/Sao_Paulo)";
// 12:00 in São Paulo, three hours behind UTC all year.
const noon = Date.UTC(2026, 9, 22, 15, 0);
const minute = 60_000;
// 13:50 in São Paulo, when the line says the limit resets.
const reset = Date.UTC(2026, 9, 22, 16, 50);
const iso = (time: number) => new Date(time).toISOString();

describe('reset times named by the provider', () => {
  it('reads Claude Code’s reset in the time zone it names', () => {
    expect(namedReset(line, 'claude', noon)).toBe(reset);
    // A time of day already past is the next day's...
    const later = Date.UTC(2026, 9, 22, 17, 0);
    expect(namedReset(line, 'claude', later)).toBe(Date.UTC(2026, 9, 23, 16, 50));
    // ...unless it passed a moment before the stop, which the provider had not counted yet.
    expect(namedReset(line, 'claude', reset + 2 * minute)).toBe(reset);
    expect(
      namedReset("You've hit your session limit · resets 2pm (America/Sao_Paulo)", 'claude', noon),
    ).toBe(Date.UTC(2026, 9, 22, 17, 0));
    expect(
      namedReset(
        "You've hit your weekly limit · resets Oct 25, 3pm (America/Sao_Paulo) · progress saved",
        'claude',
        noon,
      ),
    ).toBe(Date.UTC(2026, 9, 25, 18, 0));
    expect(namedReset('Your usage resets Jan 3, 2027, 1:30am (UTC)', 'claude', noon)).toBe(
      Date.UTC(2027, 0, 3, 1, 30),
    );
    // A date of the next year names no year when it is less than a year away.
    expect(
      namedReset(
        'You’re out of usage credits · resets Jan 3, 1pm (UTC)',
        'claude',
        Date.UTC(2026, 11, 30),
      ),
    ).toBe(Date.UTC(2027, 0, 3, 13, 0));
    // A clock that moves forward in the night: 3:30 is the summer time's.
    expect(
      namedReset('resets Mar 8, 3:30am (America/New_York)', 'claude', Date.UTC(2026, 2, 1)),
    ).toBe(Date.UTC(2026, 2, 8, 7, 30));
    // Without a zone, this computer's clock.
    expect(
      namedReset(
        "You've hit your weekly limit · resets Oct 7, 1pm",
        'claude',
        new Date(2026, 9, 1).getTime(),
      ),
    ).toBe(new Date(2026, 9, 7, 13, 0).getTime());
  });

  it('reads Codex’s reset on this computer’s clock', () => {
    const morning = new Date(2026, 9, 22, 10, 0).getTime();
    expect(
      namedReset(
        'You’ve hit your usage limit. Visit https://chatgpt.com/codex/settings/usage to purchase more credits or try again at 3:05 PM.',
        'codex',
        morning,
      ),
    ).toBe(new Date(2026, 9, 22, 15, 5).getTime());
    expect(
      namedReset(
        "You've hit your usage limit. Try again at Oct 25th, 2026 3:05 PM.",
        'codex',
        morning,
      ),
    ).toBe(new Date(2026, 9, 25, 15, 5).getTime());
  });

  it('names nothing for lines without a reset, other providers and unknown zones', () => {
    for (const [text, provider] of [
      ["You've reached your Fable limit. Switch to another model to continue.", 'claude'],
      ['Your org is out of usage · contact your admin', 'claude'],
      ["You've hit your usage limit. Try again later.", 'codex'],
      [line, 'codex'],
      [line, 'gemini'],
      ["You've hit your session limit · resets 1:50pm (Moon/Tranquility)", 'claude'],
      ["You've hit your session limit · resets 13:50pm (UTC)", 'claude'],
    ] as const)
      expect(namedReset(text, provider, noon), text).toBeNull();
  });
});

// Requested 2026-12-16: "show a icon when the chat had hit it's usage limit and don't count it as
// "pending"".
describe('until when a usage limit holds a chat back', () => {
  const settings = {
    ...settingsFor(initialWorkspace().preferences),
    provider: 'claude' as ProviderId,
    model: 'opus',
  };
  const message = (role: Message['role'], extra: Partial<Message> = {}): Message => ({
    id: crypto.randomUUID(),
    role,
    status: 'complete',
    createdAt: iso(noon - 30 * minute),
    blocks: [{ type: 'markdown', text: 'Go' }],
    ...extra,
  });
  // It began half an hour before noon, where it stopped.
  const limited = (autoContinue?: AutoContinue, extra: Partial<Message> = {}): Message =>
    message('assistant', {
      runId: crypto.randomUUID(),
      status: 'error',
      error: line,
      durationMs: 30 * minute,
      settings,
      blocks: [],
      usageLimit: { revision: 1, text: line },
      ...(autoContinue ? { autoContinue } : {}),
      ...extra,
    });
  const chat = (...messages: Message[]): Conversation => ({
    id: crypto.randomUUID(),
    title: 'Map generator',
    createdAt: messages[0].createdAt,
    updatedAt: messages.at(-1)!.createdAt,
    settings,
    messages,
  });
  const planned = { at: iso(reset + minute), changedAt: iso(noon) };

  it('holds a chat back until it goes on by itself, or is late in doing so', () => {
    const waiting = chat(message('user'), limited(planned));
    expect(atLimit(waiting, reset + minute)).toBe(true);
    // Its computer reads the account's usage again first, which takes a moment. One that still has
    // not gone on waits for something else: a sign-in, or its computer, which is off.
    expect(limitedUntil(waiting)).toBe(reset + 6 * minute);
    expect(atLimit(waiting, reset + 6 * minute)).toBe(false);
    // Until its time is worked out, nothing says how long that is.
    expect(limitedUntil(chat(message('user'), limited(startedPlan(noon))))).toBe(Infinity);
    // Sent on, or written to by the user, it is as any other chat.
    for (const next of [message('user', { sentBy: 'limit' }), message('user')])
      expect(limitedUntil(chat(message('user'), limited(planned), next))).toBeUndefined();
  });

  it('holds one that will not go on by itself back only until the limit resets', () => {
    const cancelled = chat(message('user'), limited({ ...planned, off: true }));
    expect(limitedUntil(cancelled)).toBe(reset);
    expect(atLimit(cancelled, reset - 1)).toBe(true);
    expect(atLimit(cancelled, reset)).toBe(false);
    // Cancelled before its time was worked out, or never planned, as a fork or a /compact: the
    // provider's own line names the reset, read from when the reply stopped.
    for (const reply of [
      limited({ off: true, changedAt: iso(noon) }),
      limited(),
      limited(undefined, { compact: true }),
    ])
      expect(limitedUntil(chat(message('user'), reply))).toBe(reset);
    const source = chat(message('user'), limited(planned));
    expect(limitedUntil(forkConversation(source))).toBe(reset);
    // A reply that ran for hours stopped after a time of day the line names again tomorrow.
    const long = limited(undefined, { durationMs: 4 * 60 * minute });
    expect(limitedUntil(chat(message('user'), long))).toBe(reset + 24 * 60 * minute);
  });

  it('holds one back for as long as nothing names a reset', () => {
    const text = "You've reached your Fable limit. Switch to another model to continue.";
    const usageLimit = { revision: 1, text };
    for (const plan of [undefined, { off: true, changedAt: iso(noon) }])
      expect(limitedUntil(chat(message('user'), limited(plan, { usageLimit })))).toBe(Infinity);
  });

  it('holds one you put away back until the limit resets, from when it waits atop Active', () => {
    const away = (plan?: AutoContinue) => ({
      ...chat(message('user'), limited(plan)),
      archived: true,
    });
    expect(limitedUntil(away(heldPlan(planned)))).toBe(reset);
    expect(limitedUntil(away(heldPlan(startedPlan(noon))))).toBe(Infinity);
    // Dismissed, or ended at a limit long ago, a chat in History waits for nothing.
    expect(limitedUntil(away({ ...heldPlan(planned), off: true }))).toBeUndefined();
    expect(limitedUntil(away())).toBeUndefined();
  });

  it('waits from when the reply stopped until the chat goes on, or else until the limit resets', () => {
    expect(limitWait(limited(planned))).toEqual({ from: noon, until: reset + minute });
    // Its time is the one the provider's line names until its computer worked it out.
    expect(limitWait(limited(startedPlan(noon)))).toEqual({ from: noon, until: reset + minute });
    // Cancelled, put away, or never planned, it will not go on by itself.
    for (const plan of [
      { ...planned, off: true },
      { off: true, changedAt: iso(noon) },
      heldPlan(planned),
      undefined,
    ])
      expect(limitWait(limited(plan))).toEqual({ from: noon, until: reset });
    // Nothing says until when.
    const text = "You've reached your Fable limit. Switch to another model to continue.";
    expect(limitWait(limited(undefined, { usageLimit: { revision: 1, text } }))).toBeUndefined();
    // The line is read as the agent writes it: its chat's, for a reply that did not record one.
    const unknown = limited(undefined, { settings: undefined });
    expect(limitWait(unknown)).toBeUndefined();
    expect(limitWait(unknown, 'claude')).toEqual({ from: noon, until: reset });
  });

  it('counts what is left of a wait in whole percent, with some of it left until it is over', () => {
    const wait = { from: noon, until: noon + 100 * minute };
    for (const [minutes, left] of [
      [0, 100],
      [0.5, 100],
      [1, 99],
      [38, 62],
      [99.5, 1],
      [100, 0],
      [5000, 0],
      // Another computer's clock may be behind.
      [-5, 100],
    ])
      expect(limitLeft(wait, noon + minutes * minute), `${minutes} minutes`).toBe(left);
    // A limit that reset a moment before its reply stopped leaves nothing to wait for.
    expect(limitLeft({ from: noon, until: noon - minute }, noon)).toBe(0);
  });

  it('holds back no chat whose last reply ended any other way', () => {
    for (const conversation of [
      { ...chat(message('user')), messages: [] },
      chat(message('user')),
      chat(message('user'), message('assistant')),
      chat(message('user'), message('assistant', { status: 'error', error: 'It failed.' })),
      chat(message('user'), limited(planned, { status: 'running' })),
      chat(message('user'), limited(planned, { status: 'complete' })),
      // Agent Studio's own compaction of an idle chat leaves it as the reply before it did.
      chat(
        message('user'),
        message('assistant'),
        message('user', { idleCompact: true }),
        limited(undefined, { idleCompact: true, compact: true }),
      ),
    ])
      expect(limitedUntil(conversation)).toBeUndefined();
  });

  it('says on hover that the limit was reached, and when the chat goes on by itself', () => {
    const now = new Date(2026, 9, 22, 12, 0).getTime();
    const at = new Date(2026, 9, 22, 13, 51);
    const clock = at.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });
    const notes = (plan?: AutoContinue) => limitNotes(chat(message('user'), limited(plan)), now);
    expect(notes({ at: at.toISOString() })).toEqual([
      'Usage limit reached',
      `Continues at ${clock}`,
    ]);
    for (const plan of [
      undefined,
      startedPlan(now),
      { at: at.toISOString(), off: true },
      heldPlan({ at: at.toISOString() }),
    ])
      expect(notes(plan)).toEqual(['Usage limit reached']);
  });
});
