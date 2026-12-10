import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { relayDrafts, sentDraftSchema } from '../../relay/drafts';
import { createDraftExchange } from './draft-exchange';
import {
  knownAt,
  nextStamp,
  readClearedDrafts,
  readSavedDrafts,
  savedDraftsFile,
  type DraftEntry,
} from './drafts';

let directory = '';
beforeEach(() => {
  directory = mkdtempSync(join(tmpdir(), 'agent-studio-exchange-'));
  vi.useFakeTimers({ now: Date.parse('2026-12-10T12:00:00Z') });
});
afterEach(() => {
  vi.useRealTimers();
  rmSync(directory, { recursive: true, force: true });
});

const key = `chat:${crypto.randomUUID()}`;
const copy = <T>(value: T): T => JSON.parse(JSON.stringify(value));
type Relay = ReturnType<typeof relayDrafts>;

/** A device as the page is one: its drafts, what it saves of them, and their exchange. */
function device(relay: () => Relay, skew = 0) {
  const drafts = new Map<string, { text: string; updatedAt: number }>();
  const cleared = new Map<string, number>();
  let exchange = connect();
  // The store as its last answer named it, which a poll of the relay brings up to date.
  let named: ReturnType<Relay['state']> | undefined;
  const it = {
    online: true,
    /** The relay takes what it is sent, and its answer never arrives. */
    losesAnswers: false,
    /** Runs while a write is on its way. */
    meanwhile: async () => {},
    text: (k = key) => drafts.get(k)?.text ?? '',
    write(text: string, k = key) {
      const at = nextStamp(knownAt(drafts.get(k), cleared.get(k)), Date.now() + skew);
      if (text) drafts.set(k, { text, updatedAt: at });
      else if (drafts.delete(k)) cleared.set(k, at);
      exchange.change(k, at);
    },
    run(polled = true) {
      if (polled) named = relay().state();
      return exchange.run();
    },
    /** The app closes and opens again with what it saved. */
    restart() {
      const shared = (k: string) => {
        const at = exchange.agreedAt(k);
        return at === undefined ? {} : { shared: at };
      };
      const file = copy(
        savedDraftsFile(
          [...drafts].map(([k, d]) => ({ key: k, ...d, ...shared(k) })),
          [...cleared].map(([k, updatedAt]) => ({ key: k, updatedAt, ...shared(k) })),
        ),
      );
      exchange.reset();
      drafts.clear();
      cleared.clear();
      exchange = connect();
      const saved = readSavedDrafts(file);
      const gone = readClearedDrafts(file);
      for (const [k, { text, updatedAt }] of saved) drafts.set(k, { text, updatedAt });
      for (const [k, { updatedAt }] of gone) cleared.set(k, updatedAt);
      exchange.restore(saved.values(), gone.values());
    },
  };
  function connect() {
    return createDraftExchange({
      store: () => (it.online ? named : undefined),
      read: async (since) => {
        if (!it.online) throw new Error('Relay connection lost.');
        const answer = copy(relay().read(since));
        named = { id: answer.id, revision: answer.revision };
        return answer;
      },
      write: async (since, sent) => {
        await it.meanwhile();
        if (!it.online) throw new Error('Relay connection lost.');
        const body = copy(sent).map((draft) => sentDraftSchema.parse(draft));
        const answer = copy(relay().write(body, since));
        if (it.losesAnswers) throw new Error('Relay connection lost.');
        named = { id: answer.id, revision: answer.revision };
        return answer;
      },
      keys: () => [...drafts.keys(), ...cleared.keys()],
      entry: (k): DraftEntry | undefined => {
        const draft = drafts.get(k);
        if (draft) return { key: k, ...draft };
        const at = cleared.get(k);
        return at === undefined ? undefined : { key: k, updatedAt: at, cleared: true };
      },
      take: (entry, together) => {
        const text = together ? together.text : 'cleared' in entry ? '' : entry.text;
        const updatedAt = together?.updatedAt ?? entry.updatedAt;
        if (text) drafts.set(entry.key, { text, updatedAt });
        else {
          drafts.delete(entry.key);
          cleared.set(entry.key, updatedAt);
        }
      },
      agreed: () => {},
    });
  }
  return it;
}

describe('drafts between devices', () => {
  it('show on the others, which go on with them, and are cleared everywhere once sent', async () => {
    const relay = relayDrafts(directory, Date.now);
    const desktop = device(() => relay);
    const phone = device(() => relay);
    desktop.write('Build the importer');
    await desktop.run();
    await phone.run();
    expect(phone.text()).toBe('Build the importer');
    // The phone's clock is an hour behind: what it writes still follows what it had seen.
    const behind = device(() => relay, -3_600_000);
    await behind.run();
    behind.write('Build the importer and its tests');
    await behind.run();
    await desktop.run();
    expect(desktop.text()).toBe('Build the importer and its tests');
    desktop.write('');
    await desktop.run();
    for (const other of [phone, behind]) {
      await other.run();
      expect(other.text()).toBe('');
    }
    // One whose app was closed meanwhile does not bring it back.
    const revision = relay.state().revision;
    phone.restart();
    await phone.run();
    expect(phone.text()).toBe('');
    expect(relay.state().revision).toBe(revision);
  });

  it('keep both texts when two write before either hears of the other', async () => {
    const relay = relayDrafts(directory, Date.now);
    const desktop = device(() => relay);
    const phone = device(() => relay);
    desktop.write('Typed at the desk');
    phone.write('Typed on the phone');
    await phone.run();
    await desktop.run();
    expect(desktop.text()).toBe('Typed on the phone\n\nTyped at the desk');
    await desktop.run();
    await phone.run();
    expect(phone.text()).toBe(desktop.text());

    // So they do when the relay hears of one while the other's is on its way.
    phone.write('From the phone');
    await phone.run();
    await desktop.run();
    desktop.write('From the phone, at the desk');
    desktop.meanwhile = async () => {
      desktop.meanwhile = async () => {};
      phone.write('From the phone, on the move');
      await phone.run();
    };
    await desktop.run();
    expect(desktop.text()).toBe('From the phone, on the move\n\nFrom the phone, at the desk');
    await desktop.run();
    await phone.run();
    expect(phone.text()).toBe(desktop.text());
  });

  it('follow what a device went on writing when an answer is lost, or its app closes', async () => {
    const relay = relayDrafts(directory, Date.now);
    const desktop = device(() => relay);
    const phone = device(() => relay);
    phone.losesAnswers = true;
    phone.write('Fix the login bug');
    await phone.run();
    phone.losesAnswers = false;
    // The relay took it. What replaces it here is no other device's text.
    phone.write('Fix the sign-in page');
    await phone.run();
    expect(phone.text()).toBe('Fix the sign-in page');
    await phone.run();
    await desktop.run();
    expect(desktop.text()).toBe('Fix the sign-in page');

    // Edited offline and closed: the older text the relay holds does not join it.
    phone.online = false;
    phone.write('Rework the sign-in page');
    phone.restart();
    phone.online = true;
    await phone.run();
    expect(phone.text()).toBe('Rework the sign-in page');
    await desktop.run();
    expect(desktop.text()).toBe('Rework the sign-in page');

    // Sent offline and closed: the text it sent does not come back.
    phone.online = false;
    phone.write('');
    phone.restart();
    phone.online = true;
    await phone.run();
    await desktop.run();
    expect([phone.text(), desktop.text()]).toEqual(['', '']);

    // Sent offline while another device wrote on: that text stays.
    phone.write('One');
    await phone.run();
    await desktop.run();
    phone.online = false;
    phone.write('');
    desktop.write('One and two');
    await desktop.run();
    phone.restart();
    phone.online = true;
    await phone.run();
    expect(phone.text()).toBe('One and two');
  });

  it('compare everything with a store that was replaced, or put back on a backup', async () => {
    let relay = relayDrafts(directory, Date.now);
    const desktop = device(() => relay);
    const phone = device(() => relay);
    desktop.write('Kept on the desktop');
    await desktop.run();
    await phone.run();
    relay = relayDrafts(mkdtempSync(join(directory, 'other-')), Date.now);
    await phone.run();
    expect(relay.read(0).drafts).toEqual([
      expect.objectContaining({ key, text: 'Kept on the desktop' }),
    ]);
    const revision = relay.state().revision;
    await desktop.run();
    expect(relay.state().revision).toBe(revision);

    // The backup is of before the last change, which the device that made it sends again.
    const backup = mkdtempSync(join(directory, 'backup-'));
    const before = relayDrafts(backup, Date.now);
    before.write([{ key, text: 'An hour ago', updatedAt: 1 }], 0);
    desktop.write('Kept on the desktop, and more');
    await desktop.run();
    await phone.run();
    const { id } = relay.state();
    const put = { ...before, state: () => ({ ...before.state(), id }) };
    relay = {
      ...put,
      read: (since) => ({ ...before.read(since), id }),
      write: (sent, since) => ({ ...before.write(sent, since), id }),
    };
    await desktop.run();
    await phone.run();
    expect(desktop.text()).toBe('Kept on the desktop, and more');
    expect(phone.text()).toBe('Kept on the desktop, and more');
    expect(before.read(0).drafts).toEqual([
      expect.objectContaining({ text: 'Kept on the desktop, and more' }),
    ]);
  });

  it('are asked of the relay only when its store moved, and sent a second after a change', async () => {
    const relay = relayDrafts(directory, Date.now);
    const calls: string[] = [];
    const drafts = new Map<string, string>();
    let at = 0;
    let fails = false;
    const exchange = createDraftExchange({
      store: relay.state,
      read: async (since) => {
        calls.push(`read ${since}`);
        if (fails) throw new Error('Relay connection lost.');
        return copy(relay.read(since));
      },
      write: async (since, sent) => {
        calls.push(`write ${sent.map((d) => ('text' in d ? d.text : 'cleared')).join()}`);
        if (fails) throw new Error('Relay connection lost.');
        return copy(relay.write(sent, since));
      },
      keys: () => drafts.keys(),
      entry: (k) => ({ key: k, text: drafts.get(k)!, updatedAt: at }),
      take: () => {},
      agreed: () => {},
    });
    const write = (text: string) => {
      drafts.set(key, text);
      exchange.change(key, (at = nextStamp(at)));
    };
    await exchange.run();
    await exchange.run();
    expect(calls.splice(0)).toEqual(['read 0']);
    write('a');
    await vi.advanceTimersByTimeAsync(600);
    write('ab');
    await vi.advanceTimersByTimeAsync(399);
    expect(calls).toEqual([]);
    await vi.advanceTimersByTimeAsync(1);
    expect(calls.splice(0)).toEqual(['write ab']);
    // Its own write is nothing to read.
    await exchange.run();
    await vi.advanceTimersByTimeAsync(60_000);
    expect(calls).toEqual([]);
    // One that fails is tried again in ten seconds, reading first what the store took after all.
    fails = true;
    write('abc');
    await vi.advanceTimersByTimeAsync(1000);
    expect(calls.splice(0)).toEqual(['write abc']);
    await vi.advanceTimersByTimeAsync(10_000);
    expect(calls.splice(0)).toEqual(['read 0']);
    fails = false;
    await vi.advanceTimersByTimeAsync(10_000);
    expect(calls.splice(0)).toEqual(['read 0', 'write abc']);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(calls).toEqual([]);
    // Drafts of other kinds stay on the device.
    exchange.change('folder:desktop/a', 5);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(calls).toEqual([]);
    // Another workspace's drafts start over.
    write('abcd');
    exchange.reset();
    await vi.advanceTimersByTimeAsync(60_000);
    expect(calls).toEqual([]);
  });

  it('end up the same on every device without losing a word, whatever happens on the way', async () => {
    for (let seed = 1; seed <= 12; seed++) {
      let state = seed * 2_654_435_761;
      const random = (below: number) => {
        state = (Math.imul(state ^ (state >>> 15), 2_246_822_519) + 0x6d2b79f5) >>> 0;
        return (state >>> 7) % below;
      };
      const relay = relayDrafts(mkdtempSync(join(directory, 'run-')), Date.now);
      const devices = [0, -90_000, 45_000].map((skew) => device(() => relay, skew));
      const written: string[] = [];
      // Words a reader took out of a draft they saw, or sent.
      const gone = new Set<string>();
      const words = (text: string) => text.split(/\s+/).filter(Boolean);
      const act = (own: (typeof devices)[number]) => {
        const text = own.text();
        const word = `w${written.length}`;
        const kind = random(10);
        if (kind === 0) {
          for (const w of words(text)) gone.add(w);
          own.write('');
          return;
        }
        written.push(word);
        if (kind === 1 && text) {
          // A word replaced, as an edit in the middle does.
          const old = words(text)[random(words(text).length)];
          gone.add(old);
          own.write(text.replace(new RegExp(`\\b${old}\\b`), word));
        } else if (kind === 2) own.write(`${word}\n\n${text}`.trim());
        else own.write(text ? `${text} ${word}` : word);
      };
      for (let step = 0; step < 60; step++) {
        await vi.advanceTimersByTimeAsync(random(700));
        const own = devices[random(devices.length)];
        const other = devices[random(devices.length)];
        const kind = random(12);
        if (kind < 5) act(own);
        else if (kind === 5) own.online = !own.online;
        else if (kind === 6) own.restart();
        else {
          own.losesAnswers = random(5) === 0;
          const during = random(3);
          own.meanwhile = async () => {
            own.meanwhile = async () => {};
            if (during === 1) act(own);
            else if (during === 2 && other !== own) {
              act(other);
              await other.run();
            }
          };
          await own.run(random(3) > 0);
          own.losesAnswers = false;
          own.meanwhile = async () => {};
        }
      }
      for (const own of devices) own.online = true;
      for (let round = 0; round < 10; round++) for (const own of devices) await own.run();
      const texts = devices.map((own) => own.text());
      const [held] = relay.read(0).drafts;
      const last = !held || held.cleared ? '' : held.text;
      expect(texts, `seed ${seed}`).toEqual([last, last, last]);
      const left = new Set(words(texts[0]));
      const lost = written.filter((word) => !gone.has(word) && !left.has(word));
      expect(lost, `seed ${seed}: ${texts[0]}`).toEqual([]);
      // Nothing is left to say: another exchange changes nothing.
      const { revision } = relay.state();
      for (const own of devices) await own.run();
      expect(relay.state().revision).toBe(revision);
    }
  });
});
