import { describe, expect, it } from 'vitest';
import {
  pcActive,
  pcBesideText,
  pcBusy,
  pcHold,
  pcMarks,
  pcName,
  pcJob,
  pcSlotReason,
  pcOutcome,
  pcOwner,
  pcQueueTitle,
  pcRecords,
  pcReservationTitle,
  pcShortLabel,
  pcSnapshotSchema,
  pcTaskShown,
  pcTotals,
  pcTurnEnd,
  pcTurnGroups,
  pcTurnNote,
  pcTurnRecords,
  pcWaitCard,
  pcWaited,
  type PcReservation,
} from './pc-reservations';

const reservation = (overrides: Partial<PcReservation> = {}): PcReservation => ({
  id: 'pc-1',
  conversationId: 'bench',
  purpose: 'Benchmark of chunk meshing',
  scope: 'computer',
  phase: 'draining',
  askedAt: 1,
  waitingFor: [],
  held: 0,
  ...overrides,
});
const title = (id: string) => (id === 'bench' ? 'Chunk benchmark' : 'Another chat');
const GB = 2 ** 30;

describe('lulls, turns, build slots and what ran beside a measurement', () => {
  it('reads a reservation waiting for a lull, the turns and the builds waiting for a slot', () => {
    const snapshot = pcSnapshotSchema.parse({
      reservations: [{ ...reservation(), phase: 'lull', holdsAt: 180_001 }],
      turns: [
        {
          id: 'turn-1',
          name: 'the landing of github.com/simpx-tech/bluevox',
          landing: true,
          conversationId: 'bench',
          purpose: 'Final pipeline and push',
          askedAt: 1,
          grantedAt: 2,
        },
        {
          id: 'turn-2',
          name: 'the landing of github.com/simpx-tech/bluevox',
          landing: true,
          conversationId: 'ui',
          purpose: 'Final pipeline and push',
          askedAt: 3,
        },
      ],
      slots: [{ conversationId: 'ui', label: '`cargo build`', since: 4 }],
    });
    expect(snapshot.reservations[0].holdsAt).toBe(180_001);
    expect(pcReservationTitle(snapshot.reservations, title)).toBe(
      'Computer reserved: Benchmark of chunk meshing · Chunk benchmark · Waiting for a lull',
    );
    const groups = pcTurnGroups(snapshot.turns);
    expect(groups.map((group) => [group.name, group.turns.length])).toEqual([
      ['the landing of github.com/simpx-tech/bluevox', 2],
    ]);
    expect(pcQueueTitle(snapshot)).toBe('1 build waits for a slot · 1 chat waits for a turn');
    expect(pcBusy(snapshot)).toBe(true);
    // A turn held with nobody waiting, and nothing else, is no reason to show the indicator.
    expect(pcBusy({ reservations: [], turns: [snapshot.turns[0]], slots: [] })).toBe(false);
    // A host older than turns and slots sends neither, nor the chats waiting, the grants, what is
    // under way, the merge trains and the messages chats sent each other.
    expect(pcSnapshotSchema.parse({ reservations: [] })).toEqual({
      revision: 0,
      reservations: [],
      turns: [],
      slots: [],
      waiting: [],
      waits: [],
      grants: [],
      works: [],
      trains: [],
      messages: [],
    });
  });

  it('keeps turns apart from reservations in the history, and says whose work ran beside', () => {
    const history = [
      {
        id: 'pc-1',
        conversationId: 'bench',
        purpose: 'Frame timing',
        askedAt: 1,
        openedAt: 2,
        endedAt: 10,
        endedBy: 'release',
        lullMs: 0,
        contaminated: true,
        ranBeside: [
          { conversationId: 'ui', label: 'Build `cargo build`', ms: 4000 },
          {
            owner: { session: 'claude-cli' },
            name: 'cl.exe',
            ms: 6000,
            cpuAverage: 40,
            cpuPeak: 70,
          },
        ],
      },
      {
        kind: 'turn',
        id: 'turn-1',
        conversationId: 'bench',
        name: 'the landing of github.com/simpx-tech/bluevox',
        landing: true,
        purpose: 'Final pipeline and push',
        askedAt: 1,
        grantedAt: 1,
        endedAt: 20,
        endedBy: 'release',
        waitedMs: 0,
        heldMs: 19,
        waiting: 0,
      },
    ];
    const records = pcRecords(history);
    expect(records.map((record) => record.id)).toEqual(['pc-1']);
    expect(records[0].contaminated).toBe(true);
    expect(pcTotals(records).contaminated).toBe(1);
    expect(records[0].ranBeside.map((beside) => pcBesideText(beside, title))).toEqual([
      'Another chat · Build `cargo build`',
      'Claude Code outside Agent Studio · cl.exe',
    ]);
    expect(pcTurnRecords(history).map((turn) => [turn.id, turn.heldMs])).toEqual([['turn-1', 19]]);
    expect(pcOwner({ session: 'claude-app' }, title)).toBe('Claude app');
  });
});

describe('reservations of this computer', () => {
  it('reads the snapshot the host sends', () => {
    const parsed = pcSnapshotSchema.parse({
      reservations: [
        {
          id: 'pc-1',
          conversationId: 'bench',
          purpose: 'Profile',
          phase: 'open',
          askedAt: 1,
          openedAt: 2,
          waitingFor: [],
          held: 2,
        },
      ],
    });
    expect(parsed.reservations[0].phase).toBe('open');
    expect(() =>
      pcSnapshotSchema.parse({ reservations: [{ ...reservation(), phase: 'gone' }] }),
    ).toThrow();
  });

  it('says who holds the computer, what for and where it stands', () => {
    expect(pcReservationTitle([], title)).toBe('');
    expect(
      pcReservationTitle(
        [reservation({ waitingFor: [{ conversationId: 'ui', label: '`Build.bat`' }] })],
        title,
      ),
    ).toBe(
      'Computer reserved: Benchmark of chunk meshing · Chunk benchmark · Waiting for 1 command',
    );
    // A chat asked to hand over what it holds is no command.
    expect(
      pcReservationTitle(
        [
          reservation({
            waitingFor: [
              { conversationId: 'ui', label: '`Build.bat`' },
              { conversationId: 'art', label: 'handing over', handOver: true },
            ],
          }),
        ],
        title,
      ),
    ).toBe(
      'Computer reserved: Benchmark of chunk meshing · Chunk benchmark · Waiting for 1 command and 1 chat to hand over',
    );
    expect(
      pcReservationTitle(
        [reservation({ phase: 'open', held: 2 }), reservation({ id: 'pc-2', phase: 'queued' })],
        title,
      ),
    ).toBe(
      'Computer reserved: Benchmark of chunk meshing · Chunk benchmark · Measuring · 2 chats wait · 1 more in line',
    );
  });
});

describe('the history of reservations', () => {
  const record = (fields: Record<string, unknown>) => ({
    id: 'pc-1',
    conversationId: 'bench',
    purpose: 'Benchmark',
    askedAt: 1000,
    openedAt: 4000,
    endedAt: 9000,
    endedBy: 'release',
    waitedMs: 3000,
    windowMs: 5000,
    blockers: [],
    others: [],
    held: { chats: 1, ms: 2500, refused: 2, causes: [] },
    ...fields,
  });

  it('reads records newest first, leaving out what is not one and filling in older ones', () => {
    const records = pcRecords([
      record({ id: 'pc-1' }),
      'a line that is not a record',
      { id: 'pc-9' },
      // Kept before hand-overs and stops were recorded, and before held time was split.
      record({ id: 'pc-2', askedAt: 20_000, endedAt: 30_000, held: 'broken', machine: 'gone' }),
    ]);
    expect(records.map((r) => r.id)).toEqual(['pc-2', 'pc-1']);
    expect(records[0].asks).toEqual([]);
    expect(records[0].stopped).toEqual([]);
    expect(records[0].held).toEqual({ chats: 0, ms: 0, refused: 0, causes: [] });
    expect(records[0].machine).toBeNull();
    expect(records[0].idle).toEqual([]);
    expect(pcRecords('not a list')).toEqual([]);
  });

  it('keeps the idle work a window opened beside apart from what ran during it', () => {
    const watcher = { conversationId: 'ui', label: '`python3 watch-pr-comments.py`', ms: 420_000 };
    const [opened] = pcRecords([record({ idle: [watcher], contaminated: false })]);
    expect(opened.idle).toEqual([watcher]);
    expect(opened.others).toEqual([]);
    expect(opened.contaminated).toBe(false);
  });

  it('adds up what the reservations took, a window that never opened waiting to the end', () => {
    const records = pcRecords([
      record({}),
      record({ id: 'pc-2', openedAt: null, waitedMs: null, windowMs: null, endedAt: 13_000 }),
    ]);
    expect(pcWaited(records[0])).toBe(12_000);
    expect(pcTotals(records)).toEqual({
      count: 2,
      waitedMs: 15_000,
      windowMs: 5000,
      heldMs: 5000,
      refused: 4,
      contaminated: 0,
    });
  });

  it('names whose a program was and what became of one stopped', () => {
    const title = (id: string) => (id === 'art' ? 'Level art' : 'Another chat');
    expect(pcOwner({ chat: 'art' }, title)).toBe('Level art');
    expect(pcOwner('app', title)).toBe('Agent Studio');
    expect(pcOwner('system', title)).toBe('System');
    expect(pcOwner('wsl', title)).toBe('WSL');
    expect(pcOwner('user', title)).toBe('Yours');
    expect(pcOutcome('asking')).toBe('still open');
    expect(pcOutcome('something new')).toBe('something new');
  });
});

describe('where each chat stands, for its row in the sidebar and its running reply', () => {
  const snapshot = pcSnapshotSchema.parse({
    reservations: [
      reservation({ held: 1 }),
      reservation({ id: 'pc-2', conversationId: 'next', purpose: 'Profile the build', askedAt: 5 }),
    ],
    turns: [
      {
        id: 't1',
        name: 'the landing of github.com/simpx-tech/bluevox',
        landing: true,
        conversationId: 'lander',
        purpose: 'Final pipeline and push',
        askedAt: 1,
        grantedAt: 2,
      },
      {
        id: 't2',
        name: 'the landing of github.com/simpx-tech/bluevox',
        landing: true,
        conversationId: 'queued',
        purpose: 'Final pipeline and push',
        askedAt: 3,
      },
    ],
    slots: [
      { conversationId: 'builder', label: '`Tools\\Build.ps1 -Candidate`', since: 7 },
      { conversationId: 'gamer', label: '`Run-Game.ps1`', weight: 'run', since: 8 },
    ],
    waiting: ['held'],
  });
  const titles = (id: string) =>
    ({ bench: 'Chunk benchmark', lander: 'Square pin' })[id] ?? 'Another chat';

  it('marks the chat reserving, the chats waiting and the one holding a landing turn', () => {
    const marks = (id: string, of = snapshot) => pcMarks(of, [id], titles);
    expect(marks('bench')).toEqual([
      { kind: 'reserving', title: 'Reserving the computer: Benchmark of chunk meshing' },
    ]);
    expect(marks('bench', { ...snapshot, reservations: [reservation({ phase: 'open' })] })).toEqual(
      [{ kind: 'reserving', measuring: true, title: 'Measuring: Benchmark of chunk meshing' }],
    );
    expect(marks('held')).toEqual([
      {
        kind: 'waiting',
        title: 'Waiting for the computer: Chunk benchmark reserved it: Benchmark of chunk meshing',
      },
    ]);
    expect(marks('next').map((mark) => mark.kind)).toEqual(['waiting']);
    expect(marks('builder')[0].title).toBe(
      'Waiting for a build slot: First in line · Tools\\Build.ps1 -Candidate',
    );
    expect(marks('gamer')[0].title).toBe(
      'Waiting for room for a game or test run: 1 ahead in line · Run-Game.ps1',
    );
    expect(marks('queued')[0].title).toBe(
      'Waiting for its turn: Square pin holds the landing turn: Final pipeline and push',
    );
    expect(marks('lander')).toEqual([{ kind: 'turn', title: 'Holding the landing turn' }]);
    expect(marks('idle')).toEqual([]);
  });

  it("gives a waiting chat's reply its card, with when its wait began where known", () => {
    expect(pcWaitCard(snapshot, 'builder', titles)).toEqual({
      heading: 'Waiting for a build slot',
      detail: 'First in line · Tools\\Build.ps1 -Candidate',
      since: 7,
    });
    expect(pcWaitCard(snapshot, 'next', titles)).toEqual({
      heading: 'In line to reserve the computer',
      detail: 'Next, behind Chunk benchmark: Benchmark of chunk meshing',
      since: 5,
    });
    expect(
      pcWaitCard(
        { ...snapshot, slots: [{ ...snapshot.slots[0], granted: true }] },
        'builder',
        titles,
      )?.heading,
    ).toBe('A build slot is free');
    expect(pcWaitCard(snapshot, 'bench', titles)).toBeUndefined();
  });

  it('says when a held turn waits for its next reply or its work may have stalled', () => {
    const [held] = snapshot.turns;
    const now = 10 * 60_000;
    const kept = { ...held, keptUntil: now + 4 * 60_000 };
    const stalled = { ...held, stalledAt: now - 12 * 60_000 };
    expect(pcTurnNote(held, now)).toBeUndefined();
    expect(pcTurnNote(kept, now)).toBe('its reply ended: kept for its next reply, 4 min left');
    expect(pcTurnNote(stalled, now)).toBe('its work used no CPU for 12 min');
    expect(pcMarks({ ...snapshot, turns: [kept] }, ['lander'], titles)[0].title).toBe(
      'Holding the landing turn: its reply ended, and it waits a few minutes for the next',
    );
    expect(pcMarks({ ...snapshot, turns: [stalled] }, ['lander'], titles)[0].title).toBe(
      'Holding the landing turn: the work it runs uses no CPU and may have stalled',
    );
    const record = (endedBy: string) =>
      pcTurnRecords([{ kind: 'turn', ...held, endedAt: 9, endedBy, waitedMs: 0 }])[0];
    expect(pcTurnEnd(record('stalled'))).toBe('its work used no CPU');
    expect(pcTurnEnd(record('closed'))).toBe('its chat was closed');
    expect(pcTurnEnd(record('release'))).toBeUndefined();
  });

  it('says why a chat waits for the computer, on whose work, and what it waits to run', () => {
    // Requested 2026-11-28: "render a full card in warning, with the reason and what is waiting".
    const holding = pcSnapshotSchema.parse({
      reservations: [
        reservation({
          held: 2,
          scope: 'gpu',
          waitingFor: [
            {
              conversationId: 'stamina',
              label: 'Rebuild the merged candidate `Build.ps1 -Candidate`',
              since: 40,
            },
            { conversationId: 'editor', label: 'handing over', handOver: true, since: 50 },
          ],
        }),
      ],
      waiting: ['held', 'other'],
      waits: [
        { conversationId: 'held', since: 60, label: 'Run the unit tests `npm test`' },
        { conversationId: 'other', since: 70 },
      ],
    });
    const hold = pcHold(holding, 'held', titles);
    expect(hold).toMatchObject({
      kind: 'computer',
      heading: 'Waiting for the computer',
      detail: 'Chunk benchmark reserved it: Benchmark of chunk meshing',
      since: 60,
      holder: {
        conversationId: 'bench',
        does: 'reserved the GPU to measure',
        purpose: 'Benchmark of chunk meshing',
      },
      measure: { phase: 'draining' },
      workHeading: 'Its measurement waits for',
      facts: [
        { label: 'Waiting to run', value: 'Run the unit tests `npm test`' },
        { label: 'Also waiting', value: '1 chat' },
      ],
    });
    // The chain: this chat waits for the reservation, which waits for another chat's build.
    expect(hold?.work).toEqual([
      {
        conversationId: 'stamina',
        label: 'Rebuild the merged candidate `Build.ps1 -Candidate`',
        since: 40,
        handOver: undefined,
      },
      { conversationId: 'editor', label: 'handing over', since: 50, handOver: true },
    ]);
    // Once it measures, nothing else holds the wait up.
    const open = { ...holding, reservations: [reservation({ phase: 'open', openedAt: 80 })] };
    expect(pcHold(open, 'held', titles)).toMatchObject({
      measure: { phase: 'open', openedAt: 80 },
      work: [],
      holder: { since: 80 },
    });
    // The chat that reserved waits for its own window only, which the sidebar shows as reserving.
    expect(pcHold(holding, 'bench', titles)).toMatchObject({
      kind: 'window',
      heading: 'Waiting for other chats to finish',
      facts: [
        { label: 'To measure', value: 'Benchmark of chunk meshing' },
        { label: 'Holds', value: 'GPU work only' },
        { label: 'Chats waiting', value: '2' },
      ],
    });
    expect(pcHold(holding, 'bench', titles)?.work).toHaveLength(2);
    expect(
      pcHold(
        { ...holding, reservations: [reservation({ phase: 'lull', holdsAt: 9 })] },
        'bench',
        titles,
      )?.heading,
    ).toBe('Waiting for a lull to measure');
    expect(pcWaitCard(holding, 'bench', titles)).toBeUndefined();
    expect(pcMarks(holding, ['bench'], titles).map((mark) => mark.kind)).toEqual(['reserving']);
    // One in line names the reservation ahead of it and what that one waits for.
    expect(pcHold(snapshot, 'next', titles)).toMatchObject({
      kind: 'line',
      holder: { conversationId: 'bench' },
      facts: [
        { label: 'Place', value: 'Next' },
        { label: 'To measure', value: 'Profile the build' },
      ],
    });
  });

  it('says why a build or run waits for room, and whose builds and memory hold it', () => {
    const waiting = pcSnapshotSchema.parse({
      reservations: [],
      slots: [
        {
          conversationId: 'builder',
          label: 'Rebuild `Build.ps1`',
          since: 7,
          why: 'processor',
        },
        {
          conversationId: 'gamer',
          label: '`Run-Game.ps1`',
          weight: 'run',
          since: 8,
          why: 'room',
          need: 8 * GB,
        },
      ],
      grants: [
        {
          conversationId: 'stamina',
          weight: 'build',
          bytes: 12 * GB,
          since: 3,
          label: 'Rebuild the candidate `Build.ps1 -Candidate`',
        },
        { conversationId: 'gamer', weight: 'light', bytes: 2 * GB, since: 5 },
      ],
      builds: {
        running: [
          { conversationId: 'stamina', label: 'Rebuild the candidate `Build.ps1 -Candidate`' },
          { label: 'A build of yours: cl.exe with 20 compilers' },
        ],
        available: 5 * GB,
      },
    });
    expect(pcHold(waiting, 'builder', titles)).toMatchObject({
      kind: 'slot',
      heading: 'Waiting for a build slot',
      reason: 'The builds running keep the processor busy',
      workHeading: 'Builds running',
      work: [
        { conversationId: 'stamina', label: 'Rebuild the candidate `Build.ps1 -Candidate`' },
        { label: 'A build of yours: cl.exe with 20 compilers' },
      ],
      facts: [
        { label: 'Waiting to run', value: 'Rebuild `Build.ps1`' },
        { label: 'Place', value: 'First' },
      ],
    });
    expect(pcHold(waiting, 'gamer', titles)).toMatchObject({
      kind: 'room',
      reason: 'It needs 8.0 GB of free memory to start',
      workHeading: 'Memory held by',
      // What another agent of its own chat runs holds memory too.
      work: [
        { conversationId: 'stamina', bytes: 12 * GB, since: 3 },
        { conversationId: 'gamer', label: 'A build of a few files', bytes: 2 * GB, since: 5 },
      ],
      facts: [
        { label: 'Waiting to run', value: '`Run-Game.ps1`' },
        { label: 'Place', value: '1 ahead' },
        { label: 'Free now', value: '5.0 GB' },
      ],
    });
    const [build, game] = waiting.slots;
    const reason = (slot: Partial<typeof build>) =>
      pcSlotReason({ ...build, ...slot }, waiting.slots);
    expect(reason({ why: 'line' })).toBe('1 build waits ahead of it');
    expect(reason({ why: 'ramp' })).toBe('The last build started is still taking its memory');
    expect(reason({ why: 'memory', need: 9 * GB })).toBe(
      'It may need 9.0 GB of free memory beside the builds running',
    );
    expect(reason({ why: 'slots' })).toBe("As many builds run as this computer's cores allow");
    expect(reason({ why: 'busy' })).toBe('As many builds and tests run as may at once');
    expect(reason({ why: 'free', need: 8 * GB })).toBe(
      'Less than 8.0 GB of memory would stay free for you',
    );
    // Whatever it is, it stands in the one line all heavy work waits in.
    for (const weight of ['build', 'run', 'heavy'] as const) {
      const slots = [{ ...build, weight, why: 'busy' }];
      expect(pcHold({ ...waiting, slots }, 'builder', titles)).toMatchObject({
        heading: 'Waiting for its turn',
        work: [],
      });
    }
    expect(reason({ why: 'something new' })).toBeUndefined();
    expect(pcSlotReason({ ...game, granted: true }, waiting.slots)).toBeUndefined();
    // A slot kept for it is ready, not a wait.
    expect(
      pcHold({ ...waiting, slots: [{ ...build, granted: true }] }, 'builder', titles),
    ).toMatchObject({ ready: true, heading: 'A build slot is free', work: [] });
  });

  it('names the holder of the turn a chat waits for, and the place it waits in', () => {
    expect(pcHold(snapshot, 'queued', titles)).toMatchObject({
      kind: 'turn',
      holder: { conversationId: 'lander', does: 'holds the landing turn', since: 2 },
      turn: { id: 't1' },
      facts: [
        { label: 'Lands on', value: 'github.com/simpx-tech/bluevox' },
        { label: 'Place', value: 'Next' },
        { label: 'For', value: 'Final pipeline and push' },
      ],
    });
  });

  it('reads a snapshot from before grants and waiting chats', () => {
    const old = pcSnapshotSchema.parse({
      reservations: [{ ...reservation(), scope: undefined }],
      slots: [{ conversationId: 'x', label: 'l', since: 1 }],
    });
    expect(old.waiting).toEqual([]);
    expect(old.grants).toEqual([]);
    expect(old.works).toEqual([]);
    expect(old.trains).toEqual([]);
    expect(old.slots[0].weight).toBe('build');
    expect(old.reservations[0].scope).toBe('computer');
  });
});

// Requested 2026-12-16: "add both the icon and the info card while running the thing (not just
// while waiting)".
describe('what a chat has under way once its wait ended', () => {
  const titles = (id: string) =>
    ({ builder: 'Square pin', next: 'Fed rivers' })[id] ?? 'Another chat';
  const landing = 'the landing of github.com/simpx-tech/bluevox';
  const turn = (id: string, conversationId: string, grantedAt?: number) => ({
    id,
    name: landing,
    landing: true,
    conversationId,
    purpose: 'Final check and push',
    askedAt: 1,
    grantedAt,
  });
  const running = pcSnapshotSchema.parse({
    reservations: [],
    works: [
      {
        conversationId: 'builder',
        weight: 'build',
        label: 'Build the merged candidate `Tools/Build.ps1 -Candidate`',
        since: 100,
        bytes: 9 * GB,
        waitedMs: 21_400,
      },
      {
        conversationId: 'several',
        weight: 'build',
        label: '`cd "C:\\My games\\next" && cargo check`',
        since: 200,
      },
      { conversationId: 'several', weight: 'light', label: '`Tools/Build.ps1 -Check`', since: 150 },
      {
        conversationId: 'several',
        weight: 'run',
        run: 'tests',
        label: 'Run the suite `Tools/Run-Tests.ps1`',
        since: 300,
        bytes: 8 * GB,
      },
      { conversationId: 'player', weight: 'run', run: 'game', label: '`Run-Game.ps1`', since: 400 },
      {
        conversationId: 'maker',
        weight: 'run',
        run: 'editor',
        label: '`Run-Editor.ps1`',
        since: 500,
      },
    ],
    slots: [
      { conversationId: 'next', label: 'b', since: 1, why: 'processor' },
      { conversationId: 'short', label: 'r', weight: 'run', since: 1, why: 'room' },
      { conversationId: 'ready', label: 'k', since: 1, granted: true },
    ],
    turns: [turn('t1', 'builder', 50), turn('t2', 'next')],
  });

  it('says what a build runs, the memory it takes, the builds beside it, how long it waited and who waits', () => {
    const [build, held, ...rest] = pcActive(running, 'builder');
    expect(rest).toEqual([]);
    expect(build).toMatchObject({ kind: 'build', heading: 'Building', since: 100 });
    expect(build.tasks.map((task) => task.label)).toEqual([
      'Build the merged candidate `Tools/Build.ps1 -Candidate`',
    ]);
    expect(build.facts).toEqual([
      { label: 'Memory', value: '9.0 GB set aside' },
      { label: 'Builds running', value: '2' },
      { label: 'Waited', value: '21s' },
      // A slot kept for a chat is no wait any more.
      { label: 'Waiting for room', chats: ['next', 'short'] },
    ]);
    // Under the landing turn it holds, which another chat waits for.
    expect(held).toMatchObject({
      kind: 'turn',
      heading: 'Holding the landing turn',
      purpose: 'Final check and push',
      since: 50,
      turn: { id: 't1' },
      facts: [
        { label: 'Lands on', value: 'github.com/simpx-tech/bluevox' },
        { label: 'Waiting for it', chats: ['next'] },
      ],
    });
    expect(pcMarks(running, ['builder'], titles)).toEqual([
      { kind: 'build', title: 'Building: Build the merged candidate' },
      { kind: 'turn', title: 'Holding the landing turn' },
    ]);
  });

  it('gathers what a chat runs side by side by kind, and names a run by what it is', () => {
    const [builds, tests, ...rest] = pcActive(running, 'several');
    expect(rest).toEqual([]);
    expect(builds).toMatchObject({ kind: 'build', heading: 'Building', since: 150 });
    expect(builds.tasks).toHaveLength(2);
    // Each of several says its own memory beside it, rather than one of them for all.
    expect(builds.facts.map((fact) => fact.label)).toEqual(['Builds running', 'Waiting for room']);
    expect(tests).toMatchObject({ kind: 'tests', heading: 'Running tests', since: 300 });
    // Only what waits for memory waits on a run, which takes no slot.
    expect(tests.facts).toEqual([
      { label: 'Memory', value: '8.0 GB set aside' },
      { label: 'Waiting for room', chats: ['short'] },
    ]);
    expect(pcMarks(running, ['several'], titles).map((mark) => mark.title)).toEqual([
      'Building: cargo check, 1 more',
      'Running tests: Run the suite',
    ]);
    expect(pcActive(running, 'player')[0]).toMatchObject({
      kind: 'game',
      heading: 'Running a game',
    });
    expect(pcActive(running, 'maker')[0]).toMatchObject({
      kind: 'game',
      heading: 'Running an editor',
    });
    expect(
      pcActive(
        { ...running, works: running.works.filter((task) => task.weight === 'light') },
        'several',
      )[0],
    ).toMatchObject({ heading: 'Building a few files' });
    expect(pcActive(running, 'idle')).toEqual([]);
  });

  it('counts builds outside Agent Studio among those running, and says nothing of one alone', () => {
    const outside = { label: 'A build of yours: cl.exe with 6 compilers' };
    const beside = (running_: object[], works = running.works) =>
      pcActive(
        {
          ...running,
          works,
          builds: pcSnapshotSchema.parse({ reservations: [], builds: { running: running_ } })
            .builds,
        },
        'builder',
      )[0].facts.find((fact) => fact.label === 'Builds running')?.value;
    expect(beside([{ conversationId: 'builder', label: 'x' }, outside])).toBe('3');
    expect(beside([outside, outside, outside])).toBe('5');
    const alone = running.works.filter((work) => work.conversationId === 'builder');
    expect(beside([{ conversationId: 'builder', label: 'x' }], alone)).toBeUndefined();
  });

  it('takes what a chat runs while it measures as its measurement', () => {
    const measuring = {
      ...running,
      reservations: [
        reservation({
          conversationId: 'several',
          phase: 'open',
          openedAt: 90,
          minutes: 5,
          scope: 'gpu',
        }),
        reservation({ id: 'pc-2', conversationId: 'next' }),
      ],
      waiting: ['held'],
    };
    const items = pcActive(measuring, 'several');
    expect(items).toHaveLength(1);
    expect(items[0]).toMatchObject({
      kind: 'measuring',
      heading: 'Measuring',
      purpose: 'Benchmark of chunk meshing',
      since: 90,
      facts: [
        { label: 'Takes about', value: '5 min' },
        { label: 'Holds', value: 'GPU work only' },
        { label: 'Waiting for it', chats: ['held'] },
        { label: 'In line after it', chats: ['next'] },
      ],
    });
    expect(items[0].tasks).toHaveLength(3);
    expect(pcMarks(measuring, ['several'], titles)).toEqual([
      { kind: 'reserving', measuring: true, title: 'Measuring: Benchmark of chunk meshing' },
    ]);
    // Before its window opens it may still build what it measures, which comes first.
    const waiting = {
      ...measuring,
      reservations: [{ ...measuring.reservations[0], phase: 'lull' as const }],
    };
    expect(pcMarks(waiting, ['several'], titles).map((mark) => mark.kind)).toEqual([
      'build',
      'tests',
      'reserving',
    ]);
  });

  it('marks a comparison with what any of its runs has under way, waits for or holds, in that order', () => {
    expect(pcMarks(running, ['builder', 'next', 'player'], titles)).toEqual([
      { kind: 'build', title: 'Building: Build the merged candidate' },
      { kind: 'game', title: 'Running a game: Run-Game.ps1' },
      {
        kind: 'waiting',
        title: 'Waiting for a build slot: First in line · b',
      },
      { kind: 'turn', title: 'Holding the landing turn' },
    ]);
    // Of several things that run, what began first leads, whichever chat runs it.
    expect(pcMarks(running, ['maker', 'several'], titles).map((mark) => mark.kind)).toEqual([
      'build',
      'tests',
      'game',
    ]);
    expect(pcMarks(running, ['player', 'maker'], titles)).toEqual([
      { kind: 'game', title: 'Running a game: Run-Game.ps1 · Running an editor: Run-Editor.ps1' },
    ]);
  });

  it('shows a build once it has run a moment, or at once when it waited for its slot', () => {
    const [waited, , , tests] = running.works;
    expect(pcTaskShown(waited, 100)).toBe(true);
    expect(pcTaskShown(tests, 300 + 1999)).toBe(false);
    expect(pcTaskShown(tests, 300 + 2000)).toBe(true);
  });

  it('leaves the folder a command first goes to out of a single line', () => {
    expect(pcShortLabel('Lint `cd /c/Users/me/next && cargo clippy`')).toBe('Lint `cargo clippy`');
    expect(pcShortLabel('`Set-Location "D:\\My games"; Tools\\Build.ps1`')).toBe(
      '`Tools\\Build.ps1`',
    );
    expect(pcShortLabel("`cd '/home/me/a b' && make`")).toBe('`make`');
    // Going there is all it does, or not what comes first.
    expect(pcShortLabel('`cd /c/Users/me/next`')).toBe('`cd /c/Users/me/next`');
    expect(pcShortLabel('`cd /c/Users/me/next && `')).toBe('`cd /c/Users/me/next && `');
    expect(pcShortLabel('`make && cd out`')).toBe('`make && cd out`');
    expect(pcShortLabel('Go to cd x && y')).toBe('Go to cd x && y');
  });

  it('says in the footer what runs, which alone leaves the gauge quiet', () => {
    const alone = { ...running, slots: [], turns: [] };
    expect(pcBusy(alone)).toBe(false);
    expect(pcQueueTitle(alone)).toBe('3 builds run · 3 game or test runs');
    expect(pcQueueTitle({ ...alone, works: alone.works.slice(0, 1) })).toBe('1 build runs');
  });
});

describe('merge trains', () => {
  const train = 'train:github.com/simpx-tech/bluevox';
  const car = (conversationId: string, riding = false) => ({
    id: `car-${conversationId}`,
    conversationId,
    purpose: `Work of ${conversationId}`,
    branch: `worktree-${conversationId}`,
    sha: 'a'.repeat(40),
    queuedAt: 5,
    riding,
  });
  const titles = (id: string) => ({ rivers: 'Fed rivers', ui: 'Inventory' })[id] ?? 'Another chat';
  const snapshot = pcSnapshotSchema.parse({
    reservations: [],
    turns: [
      {
        id: 'turn-1',
        name: 'the landing of github.com/simpx-tech/bluevox',
        landing: true,
        conversationId: train,
        purpose: 'merge train of 1 branch',
        askedAt: 1,
        grantedAt: 2,
      },
      {
        id: 'turn-2',
        name: 'the landing of github.com/simpx-tech/bluevox',
        landing: true,
        conversationId: 'lander',
        purpose: 'Final check and push',
        askedAt: 3,
      },
    ],
    trains: [
      {
        id: train,
        repository: 'github.com/simpx-tech/bluevox',
        startedAt: 10,
        cars: [car('rivers', true), car('ui'), car('art')],
      },
    ],
  });

  it('names a train where its id stands for a chat', () => {
    expect(pcName(train, titles)).toBe('Merge train of github.com/simpx-tech/bluevox');
    expect(pcName('ui', titles)).toBe('Inventory');
  });

  it('reads the workflow, run or screen a job at the gate belongs to from its id', () => {
    const run = '11111111-1111-4111-8111-111111111111';
    const job = '22222222-2222-4222-8222-222222222222';
    expect(pcJob(`workflow:${run}:${job}`)).toEqual({ kind: 'workflow', owner: run });
    expect(pcJob(`screen:build-board:${job}`)).toEqual({ kind: 'screen', owner: 'build-board' });
    expect(pcJob(run)).toBeUndefined();
    expect(pcJob(train)).toBeUndefined();
    expect(pcJob('workflow:')).toBeUndefined();
  });

  it('gives a chat whose branch rides or waits its card, and a lander waiting behind the train its holder', () => {
    expect(pcWaitCard(snapshot, 'rivers', titles)).toBeUndefined();
    const works = pcSnapshotSchema.parse({
      reservations: [],
      works: [{ conversationId: train, weight: 'build', label: 'x', since: 10, bytes: 28 * GB }],
    }).works;
    expect(pcActive({ ...snapshot, works }, 'rivers')).toEqual([
      {
        id: train,
        kind: 'train',
        heading: 'Landing on the merge train',
        purpose: 'Work of rivers',
        since: 10,
        tasks: [],
        facts: [
          { label: 'Branch', value: '`worktree-rivers`' },
          { label: 'Lands on', value: 'github.com/simpx-tech/bluevox' },
          { label: 'Memory', value: '28 GB set aside' },
          { label: 'Waiting for the next', chats: ['ui', 'art'] },
        ],
      },
    ]);
    expect(pcMarks(snapshot, ['rivers'], titles)).toEqual([
      { kind: 'train', title: 'Landing on the merge train: Work of rivers' },
    ]);
    // With a newer commit queued behind the one on its way, it lands and waits.
    const both = {
      ...snapshot,
      trains: [{ ...snapshot.trains[0], cars: [...snapshot.trains[0].cars, car('rivers')] }],
    };
    expect(pcMarks(both, ['rivers'], titles).map((mark) => mark.kind)).toEqual([
      'train',
      'waiting',
    ]);
    expect(pcWaitCard(snapshot, 'ui', titles)?.detail).toBe(
      'Next, after the train running now · worktree-ui · github.com/simpx-tech/bluevox',
    );
    expect(pcWaitCard(snapshot, 'art', titles)?.detail).toMatch(/^1 ahead in line/);
    expect(pcWaitCard(snapshot, 'lander', titles)?.detail).toBe(
      'Merge train of github.com/simpx-tech/bluevox holds the landing turn: merge train of 1 branch',
    );
    expect(pcMarks(snapshot, ['ui'], titles).map((mark) => mark.kind)).toEqual(['waiting']);
    expect(pcBusy(snapshot)).toBe(true);
    // Nobody waits for a train whose cars all ride.
    expect(
      pcBusy({
        ...snapshot,
        turns: [],
        trains: [{ ...snapshot.trains[0], cars: [car('rivers', true)] }],
      }),
    ).toBe(false);
    expect(pcQueueTitle(snapshot)).toBe(
      '1 chat waits for a turn · 1 branch lands on a merge train · 2 branches wait for a merge train',
    );
  });

  it('keeps waits for a slot and trains out of the reservations of the history', () => {
    const wait = { kind: 'wait', conversationId: 'ui', askedAt: 1, endedAt: 2, endedBy: 'started' };
    const ridden = { kind: 'train', id: 'train-3', repository: 'r', startedAt: 1, endedAt: 2 };
    expect(pcRecords([wait, ridden])).toEqual([]);
    expect(pcTurnRecords([wait, ridden])).toEqual([]);
  });
});
