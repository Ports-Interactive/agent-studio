import { describe, expect, it } from 'vitest';
import { MonitorReports, monitorSilence, putAway } from './monitored-chats';

const [desktop, server] = [crypto.randomUUID(), crypto.randomUUID()];

it('tells a chat its reader moved to History from one a start of the app moved there', () => {
  const before = { archived: false, updatedAt: '2026-12-08T10:00:00.000Z' };
  const after = { archived: true, updatedAt: '2026-12-08T10:05:00.000Z' };
  expect(putAway(before, after)).toBe(true);
  expect(putAway(before, { ...before, archived: true })).toBe(false);
  expect(putAway(before, { ...after, archived: false })).toBe(false);
  expect(putAway(after, { ...after, updatedAt: '2026-12-08T10:06:00.000Z' })).toBe(false);
  expect(putAway({ updatedAt: before.updatedAt }, after)).toBe(true);
});

describe('the chats Monitors keep at work', () => {
  it('are those each computer last named, until it names others', () => {
    const reports = new MonitorReports();
    reports.hear(desktop, ['ci', 'deploy'], 1_000);
    reports.hear(server, ['logs'], 1_000);
    expect(reports.keeper('ci', 1_000)).toBe(desktop);
    expect(reports.keeper('logs', 1_000)).toBe(server);
    expect(reports.keeper('other', 1_000)).toBeUndefined();
    expect([...reports.chats(1_000)].sort()).toEqual(['ci', 'deploy', 'logs']);
    reports.hear(desktop, ['deploy'], 2_000);
    expect(reports.keeper('ci', 2_000)).toBeUndefined();
    // A heartbeat that arrives after a later one changes nothing.
    reports.hear(desktop, ['ci'], 1_500);
    expect([...reports.chats(2_000)].sort()).toEqual(['deploy', 'logs']);
    // An earlier release names none, as a computer without Monitors does.
    reports.hear(desktop, undefined, 3_000);
    expect([...reports.chats(3_000)]).toEqual(['logs']);
  });

  it('stay so through a short silence of their computer, and not for good', () => {
    const reports = new MonitorReports();
    reports.hear(server, ['logs'], 1_000);
    expect(reports.keeper('logs', monitorSilence)).toBe(server);
    expect(reports.keeper('logs', 1_000 + monitorSilence)).toBeUndefined();
    expect(reports.chats(1_000 + monitorSilence).size).toBe(0);
    reports.hear(server, ['logs'], 2_000 + monitorSilence);
    expect(reports.keeper('logs', 2_000 + monitorSilence)).toBe(server);
  });

  it('are unknown from listening until their computer speaks, or stays silent too long', () => {
    const reports = new MonitorReports(10_000);
    expect(reports.word(desktop, 10_000)).toBe('awaited');
    expect(reports.word(desktop, 9_999 + monitorSilence)).toBe('awaited');
    expect(reports.word(desktop, 10_000 + monitorSilence)).toBe('silent');
    reports.hear(desktop, [], 11_000);
    expect(reports.word(desktop, 11_000)).toBe('said');
    expect(reports.word(server, 11_000)).toBe('awaited');
    expect(reports.word(desktop, 11_000 + monitorSilence)).toBe('silent');
  });

  it('ended with the app that had them when their computer starts another', () => {
    const reports = new MonitorReports();
    reports.hear(desktop, ['ci'], 1_000, 'first');
    const start = reports.start(desktop);
    expect(start).toBe('first');
    reports.hear(desktop, [], 2_000, 'first');
    expect(reports.word(desktop, 2_000, start)).toBe('said');
    reports.hear(desktop, [], 3_000, 'second');
    expect(reports.word(desktop, 3_000, start)).toBe('anew');
    expect(reports.word(desktop, 3_000 + monitorSilence, start)).toBe('silent');
    // An earlier release names no start.
    reports.hear(desktop, [], 4_000);
    expect(reports.word(desktop, 4_000, start)).toBe('said');
    expect(reports.start(server)).toBeUndefined();
  });
});
