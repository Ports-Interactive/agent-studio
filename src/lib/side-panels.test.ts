import { describe, expect, it } from 'vitest';
import {
  closeShown,
  createReplyOpens,
  docks,
  followPage,
  leaveChats,
  newestPage,
  renewElsewhere,
  showOpened,
  type ArtifactView,
  type PageView,
  type ShownArtifact,
  type SubagentView,
} from './side-panels';

const artifact = (id: string, mode: ArtifactView['mode']): ArtifactView => ({
  artifact: { id, title: id, language: 'html', source: `<p>${id}</p>` },
  mode,
  focus: true,
});
const subagent = (agentId: string): SubagentView => ({ messageId: 'reply', agentId, focus: true });

it('finds the newest card of an artifact, a later reply being newer whatever its revision', () => {
  const card = (id: string, revision: number, title = 'Report') => ({
    id,
    revision,
    title,
    url: 'https://claude.ai/artifact/D6UUK2MDNtEQ65Mn61b3ax',
  });
  const first = { id: 'first', publishedArtifacts: [card('page', 3)] };
  const none = { id: 'none' };
  const other = { id: 'other', publishedArtifacts: [card('other page', 7)] };
  expect(newestPage([], 'page')).toBeUndefined();
  expect(newestPage([none, other], 'page')).toBeUndefined();
  expect(newestPage([first, none, other], 'page')).toEqual({
    page: card('page', 3),
    version: 'first:3',
  });
  // Each reply counts from one, so this update reads below the revision the first reply reached.
  const later = { id: 'later', publishedArtifacts: [card('page', 1, 'Renamed')] };
  expect(newestPage([first, later, none], 'page')).toEqual({
    page: card('page', 1, 'Renamed'),
    version: 'later:1',
  });
  // Publishing again within a reply moves on too.
  const again = { id: 'later', publishedArtifacts: [card('page', 2, 'Renamed')] };
  expect(newestPage([first, again], 'page')?.version).toBe('later:2');
});

it('loads an artifact again as it is published again, and not for a card its chat had before', () => {
  const reply = (id: string, revision: number, title: string) => {
    const url = 'https://claude.ai/artifact/D6UUK2MDNtEQ65Mn61b3ax';
    return { id, publishedArtifacts: [{ id: 'page', revision, title, url }] };
  };
  const first = reply('first', 3, 'Report');
  const second = reply('second', 1, 'Report, checked');
  const view: PageView = {
    page: second.publishedArtifacts[0],
    version: 'second:1',
    account: 'work',
    load: 'once',
    mode: 'panel',
    focus: false,
  };
  const over = (...messages: Parameters<typeof followPage>[1]) => {
    followPage(view, messages);
    return [view.version, view.page.title, view.load === 'once'];
  };
  expect(over(first, { id: 'asked' }, second)).toEqual(['second:1', 'Report, checked', true]);
  // A rewind takes the second reply back, then the first too, and both return as it is undone.
  expect(over(first)).toEqual(['first:3', 'Report, checked', true]);
  expect(over()).toEqual(['first:3', 'Report, checked', true]);
  expect(over(first, second)).toEqual(['second:1', 'Report, checked', true]);
  // What a later reply publishes is news, heard of with the rewind before it as well.
  expect(over(first, reply('third', 1, 'Report, again'))).toEqual([
    'third:1',
    'Report, again',
    false,
  ]);
  const { load } = view;
  expect(over(first, reply('third', 2, 'Report, twice'))[0]).toBe('third:2');
  expect(view.load).not.toBe(load);
});

it('keeps the side panels of the chats left behind, which no longer take focus', () => {
  const artifacts = { a: artifact('a:0', 'panel'), b: artifact('b:0', 'panel') };
  const subagents = { c: subagent('reader'), b: subagent('writer') };
  expect(leaveChats(artifacts, subagents, 'b')).toEqual([]);
  expect(artifacts).toEqual({
    a: { ...artifact('a:0', 'panel'), focus: false },
    b: artifact('b:0', 'panel'),
  });
  expect(subagents).toEqual({ c: { ...subagent('reader'), focus: false }, b: subagent('writer') });
});

it('closes the modal of a chat left behind, and keeps the one on screen', () => {
  const artifacts = { a: artifact('a:0', 'modal'), b: artifact('b:0', 'modal') };
  const subagents = { a: subagent('reader') };
  expect(leaveChats(artifacts, subagents, 'b')).toEqual(['a']);
  expect(artifacts).toEqual({ b: artifact('b:0', 'modal') });
  // Its sub-agent stays beside the chat beneath the modal.
  expect(subagents).toEqual({ a: { ...subagent('reader'), focus: false } });
});

it('shows what waited behind the modal of a chat left behind, once that chat returns', () => {
  const waiting = { ...artifact('b:0', 'panel'), focus: false, beside: true };
  const artifacts: Record<string, ShownArtifact> = {
    a: { ...artifact('a:0', 'modal'), behind: waiting },
  };
  leaveChats(artifacts, {}, null);
  expect(artifacts).toEqual({ a: waiting });
});

describe('an artifact its reply opens', () => {
  const opened = (id: string, over?: boolean): ArtifactView => ({
    ...artifact(id, 'panel'),
    focus: false,
    ...(over ? {} : { beside: true }),
  });
  const page = (id: string, version: string): PageView => ({
    page: {
      id,
      revision: 1,
      title: 'Report',
      url: 'https://claude.ai/artifact/D6UUK2MDNtEQ65Mn61b3ax',
    },
    version,
    account: 'work',
    load: version,
    mode: 'panel',
    focus: false,
    beside: true,
  });

  it('takes the place of what is beside the chat, a sub-agent included', () => {
    const artifacts: Record<string, ShownArtifact> = { other: artifact('other', 'panel') };
    const subagents: Record<string, SubagentView> = {
      chat: subagent('reader'),
      other: subagent('writer'),
    };
    showOpened(artifacts, subagents, 'chat', opened('first'));
    expect(artifacts.chat).toEqual(opened('first'));
    showOpened(artifacts, subagents, 'chat', page('second', 'reply:1'));
    expect(artifacts.chat).toEqual(page('second', 'reply:1'));
    // Another chat's panels stay as they are.
    expect(artifacts.other).toEqual(artifact('other', 'panel'));
    expect(subagents).toEqual({ other: subagent('writer') });
  });

  it('stays as the reader has it when the chat already shows it', () => {
    const artifacts: Record<string, ShownArtifact> = { chat: artifact('page', 'modal') };
    showOpened(artifacts, {}, 'chat', opened('page'));
    expect(artifacts.chat).toEqual(artifact('page', 'modal'));
    // Its newer versions are followed, so a claude.ai artifact keeps what it loaded too.
    artifacts.chat = page('report', 'reply:1');
    showOpened(artifacts, {}, 'chat', page('report', 'reply:2'));
    expect(artifacts.chat).toEqual(page('report', 'reply:1'));
    // One with no room beside the chat shows over it once its reply opens it there.
    artifacts.chat = opened('page');
    showOpened(artifacts, {}, 'chat', opened('page', true));
    expect(artifacts.chat).toEqual(opened('page', true));
  });

  it('waits behind what lies over the chat, the latest alone, until that closes', () => {
    const artifacts: Record<string, ShownArtifact> = { chat: artifact('read', 'modal') };
    showOpened(artifacts, {}, 'chat', opened('first'));
    showOpened(artifacts, {}, 'chat', opened('second'));
    expect(artifacts.chat).toEqual({ ...artifact('read', 'modal'), behind: opened('second') });
    closeShown(artifacts, 'chat');
    expect(artifacts.chat).toEqual(opened('second'));
    closeShown(artifacts, 'chat');
    expect(artifacts).toEqual({});
    // A panel stays too where the window has no room beside the chat.
    artifacts.chat = artifact('read', 'panel');
    showOpened(artifacts, {}, 'chat', opened('third', true), true);
    expect(artifacts.chat).toEqual({ ...artifact('read', 'panel'), behind: opened('third', true) });
  });

  it('opens as news alone, and not while the reader has something else in its place', () => {
    const opens = createReplyOpens();
    expect(opens.opens('chat', 'reply', 'page', 1)).toBe(true);
    // The same report again, as from another device's copy of the reply.
    expect(opens.opens('chat', 'reply', 'page', 1)).toBe(false);
    expect(opens.opens('chat', 'reply', 'page', 2)).toBe(true);
    // What the message held before its window reloaded is no news.
    expect(opens.opens('chat', 'reply', 'held', 3, 3)).toBe(false);
    expect(opens.opens('chat', 'reply', 'held', 4, 3)).toBe(true);

    // What the reader has put away is news all the same, once: another chat may show it.
    opens.putAway('chat', 'reply', 'page');
    expect(opens.isNews('chat', 'reply', 'page', 3)).toBe(true);
    expect(opens.isNews('chat', 'reply', 'page', 3)).toBe(false);
    expect(opens.mayOpen('chat', 'reply', 'page')).toBe(false);
    expect(opens.opens('chat', 'reply', 'another', 1)).toBe(true);
    // They closed that, or wrote to the reply.
    opens.letBack('chat');
    expect(opens.opens('chat', 'reply', 'page', 3)).toBe(false);
    expect(opens.opens('chat', 'reply', 'page', 4)).toBe(true);

    opens.putAway('chat', 'reply', 'page');
    opens.reopened('chat', 'page');
    expect(opens.opens('chat', 'reply', 'page', 5)).toBe(true);

    // Another reply answers another message, and counts its revisions from one.
    opens.putAway('chat', 'reply', 'page');
    expect(opens.opens('chat', 'later', 'page', 1)).toBe(true);
    // Each chat has its own.
    opens.putAway('chat', 'later', 'page');
    expect(opens.opens('other', 'reply', 'page', 1)).toBe(true);
    expect(opens.opens('chat', 'later', 'page', 2)).toBe(false);
    opens.forget('chat');
    expect(opens.opens('chat', 'later', 'page', 2)).toBe(true);
  });
});

it('loads a claude.ai artifact again in the other chats that show it, as one of them publishes it', () => {
  const page = (id: string, mode: PageView['mode'] = 'panel'): PageView => ({
    page: { id, revision: 1, title: id, url: 'https://claude.ai/artifact/D6UUK2MDNtEQ65Mn61b3ax' },
    version: 'reply:1',
    account: 'work',
    load: 'once',
    mode,
    focus: false,
  });
  const artifacts: Record<string, ShownArtifact> = {
    publisher: page('report'),
    beside: page('report'),
    over: { ...page('report', 'modal'), behind: page('notes') },
    behind: { ...artifact('read', 'modal'), behind: page('report') },
    other: page('notes'),
    own: artifact('report', 'panel'),
  };
  renewElsewhere(artifacts, 'publisher', 'report');
  const loads = Object.entries(artifacts).flatMap(([chat, shown]) =>
    [shown, shown.behind].flatMap((view) =>
      view && 'page' in view
        ? [`${chat} ${view.page.id} ${view.load === 'once' ? 'stays' : 'again'}`]
        : [],
    ),
  );
  expect(loads).toEqual([
    // Its own goes on to the newest card of its chat (`followPage`).
    'publisher report stays',
    'beside report again',
    'over report again',
    'over notes stays',
    'behind report again',
    'other notes stays',
  ]);
  // It is the newest card of its own chat still, and only loads again.
  expect({ ...artifacts.beside, load: 'once' }).toEqual(page('report'));
});

it('docks a panel only with room for it and the chat', () => {
  expect(docks(1100, 780)).toBe(true);
  expect(docks(1099, 780)).toBe(false);
  expect(docks(1100, 779)).toBe(false);
});

it('leaves every chat while none is on screen', () => {
  const artifacts = { a: artifact('a:0', 'modal'), b: artifact('b:0', 'panel') };
  const subagents = { c: subagent('reader') };
  leaveChats(artifacts, subagents, null);
  expect(artifacts).toEqual({ b: { ...artifact('b:0', 'panel'), focus: false } });
  expect(subagents).toEqual({ c: { ...subagent('reader'), focus: false } });
});
