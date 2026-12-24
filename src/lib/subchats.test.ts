import { describe, expect, it } from 'vitest';
import { placeSubchats, type PlacedRun, type PlaceOptions } from './subchats';

const options = (overrides: Partial<PlaceOptions> = {}): PlaceOptions => ({
  yours: (id) => id.startsWith('mine'),
  shows: (id) => !id.startsWith('resting'),
  workflowRows: new Map(),
  ...overrides,
});
/** A run in progress; `createdAt` names the second of a minute it started in. */
const run = (id: string, { createdAt = '0', ...fields }: Partial<PlacedRun> = {}): PlacedRun => ({
  id,
  mode: 'static',
  chats: [],
  ...fields,
  createdAt: `2026-12-20T10:00:0${createdAt}.000Z`,
});

describe('placeSubchats', () => {
  it('lists the chats of the runs a chat of yours started under that chat, and counts them', () => {
    const places = placeSubchats(
      [
        run('art', { caller: 'mine-game', chats: ['sword', 'shield'], createdAt: '1' }),
        run('more-art', { caller: 'mine-game', chats: ['helmet'], createdAt: '2' }),
      ],
      options(),
    );
    expect(places.byChat.get('mine-game')).toEqual([
      { kind: 'chat', id: 'sword', run: 'art' },
      { kind: 'chat', id: 'shield', run: 'art' },
      { kind: 'chat', id: 'helmet', run: 'more-art' },
    ]);
    // They work in the background for that chat, and the Workflow tab counts them all the same.
    expect(places.roots).toEqual(['art', 'more-art']);
    expect(places.atop).toEqual([]);
    expect([...places.placed]).toEqual([
      ['art', 'mine-game'],
      ['more-art', 'mine-game'],
    ]);
  });

  it('lists the chats at work alone, and a run none of whose chats works by itself', () => {
    const places = placeSubchats(
      [
        run('waiting', { caller: 'mine-game', createdAt: '1' }),
        run('between', { caller: 'mine-game', chats: ['resting-1'], createdAt: '2' }),
        run('art', { caller: 'mine-game', chats: ['resting-2', 'sword'], createdAt: '3' }),
        run('yours', { chats: ['resting-3', 'step'], createdAt: '4' }),
        run('asleep', { chats: ['resting-4'], definitionId: 'nightly', createdAt: '5' }),
      ],
      options({ workflowRows: new Map([['nightly', undefined]]) }),
    );
    expect(places.byChat.get('mine-game')).toEqual([
      { kind: 'run', id: 'waiting' },
      { kind: 'run', id: 'between' },
      { kind: 'chat', id: 'sword', run: 'art' },
    ]);
    // One with a row of its own needs none below it.
    expect(places.byRun.get('yours')).toEqual([{ kind: 'chat', id: 'step', run: 'yours' }]);
    expect(places.byRun.has('asleep')).toBe(false);
    expect(places.byWorkflow.has('nightly')).toBe(false);
    expect(places.roots).toHaveLength(5);
  });

  it('lists a run a started chat’s agent started under the chat that one lies under', () => {
    const places = placeSubchats(
      [run('art', { caller: 'mine-review', chats: ['sword'] })],
      options({ row: (id) => (id === 'mine-review' ? 'mine-game' : id) }),
    );
    expect(places.byChat.get('mine-game')).toEqual([{ kind: 'chat', id: 'sword', run: 'art' }]);
    expect([...places.placed]).toEqual([['art', 'mine-game']]);
  });

  it('leads the Active tab with runs no chat of yours started, their chats below them', () => {
    const places = placeSubchats(
      [
        run('yours', { chats: ['step'], createdAt: '1' }),
        // A dynamic workflow's row opens its orchestrator, so only its workers are listed below.
        run('goal', { mode: 'dynamic', chat: 'boss', chats: ['boss', 'worker'], createdAt: '2' }),
        // Started by a static workflow's assistant, a chat of the workflow's rather than yours.
        run('assisted', { caller: 'assistant', chats: ['other'], createdAt: '3' }),
      ],
      options(),
    );
    expect(places.atop).toEqual(['yours', 'goal', 'assisted']);
    expect(places.byRun.get('yours')).toEqual([{ kind: 'chat', id: 'step', run: 'yours' }]);
    expect(places.byRun.get('goal')).toEqual([{ kind: 'chat', id: 'worker', run: 'goal' }]);
    expect(places.byRun.get('assisted')).toEqual([{ kind: 'chat', id: 'other', run: 'assisted' }]);
    expect(places.byChat.size).toBe(0);
  });

  it('lists the chats of a run another run started with that run, which alone counts', () => {
    const places = placeSubchats(
      [
        run('child', { parent: 'parent', chats: ['inner'], createdAt: '2' }),
        run('parent', { caller: 'mine-game', chats: ['outer'], createdAt: '1' }),
        // A dynamic workflow its orchestrator started with dynamic_start works for that workflow.
        run('spawned', { mode: 'dynamic', caller: 'outer', chat: 'lead', chats: ['lead'], createdAt: '3' }),
      ],
      options(),
    );
    expect(places.roots).toEqual(['parent']);
    expect(places.byChat.get('mine-game')).toEqual([
      { kind: 'chat', id: 'outer', run: 'parent' },
      { kind: 'chat', id: 'inner', run: 'child' },
      { kind: 'chat', id: 'lead', run: 'spawned' },
    ]);
  });

  it('counts a run whose parent ended as one of its own', () => {
    const places = placeSubchats([run('orphan', { parent: 'ended', chats: ['a'] })], options());
    expect(places.roots).toEqual(['orphan']);
    expect(places.atop).toEqual(['orphan']);
  });

  it('breaks a chain that comes back to where it began', () => {
    const places = placeSubchats(
      [
        run('a', { caller: 'b-chat', chats: ['a-chat'], createdAt: '1' }),
        run('b', { caller: 'a-chat', chats: ['b-chat'], createdAt: '2' }),
      ],
      options(),
    );
    expect(places.roots).toHaveLength(1);
    const [root] = places.roots;
    expect(places.byRun.get(root)?.map((item) => item.id)).toEqual(
      root === 'a' ? ['a-chat', 'b-chat'] : ['b-chat', 'a-chat'],
    );
  });

  it('lists each run’s chats under its workflow in the Workflow mode', () => {
    const places = placeSubchats(
      [
        run('first', { definitionId: 'reviews', caller: 'mine-game', chats: ['pr-1'], createdAt: '1' }),
        // A chat a step keeps for its pull request in every run about it shows once.
        run('again', { definitionId: 'reviews', chats: ['pr-1', 'pr-2'], createdAt: '2' }),
        run('goal', { mode: 'dynamic', chat: 'boss', chats: ['boss', 'worker'], createdAt: '3' }),
        // A dynamic workflow another run started has no row of its own: its chats go with that run.
        run('nested', {
          mode: 'dynamic',
          parent: 'goal',
          chat: 'inner-boss',
          chats: ['inner-boss', 'inner-worker'],
          createdAt: '4',
        }),
        // A static run of a saved workflow lists its chats under that workflow's row.
        run('called', { definitionId: 'art', parent: 'goal', chats: ['painter'], createdAt: '5' }),
      ],
      options({
        workflowRows: new Map([
          ['reviews', 'assistant'],
          ['art', undefined],
          ['goal', 'boss'],
        ]),
      }),
    );
    expect(places.byWorkflow.get('reviews')).toEqual([
      { kind: 'chat', id: 'pr-1', run: 'first' },
      { kind: 'chat', id: 'pr-2', run: 'again' },
    ]);
    expect(places.byWorkflow.get('goal')).toEqual([
      { kind: 'chat', id: 'worker', run: 'goal' },
      { kind: 'chat', id: 'inner-boss', run: 'nested' },
      { kind: 'chat', id: 'inner-worker', run: 'nested' },
    ]);
    expect(places.byWorkflow.get('art')).toEqual([{ kind: 'chat', id: 'painter', run: 'called' }]);
  });
});
