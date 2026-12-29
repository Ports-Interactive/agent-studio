// What stops the chats of a computer from outside (native/src/stops; docs/BACKGROUND.md, After a restart): chats a
// restart cut off, one that went on after it, commands that wait for a PowerShell that does not start, and the restart
// before which each chat saves where it stands. The design's own page has none of it, so the window alone is pictured
// (window.mjs), beside the drawings picked for it on 2026-12-28.
const STOPPED = '2026-12-24T14:57:40.000Z';
const WAITS = '2026-12-24T14:51:00.000Z';
const INTERRUPTED = 'This response was interrupted when the app closed.';

const last = (one) => one.messages.at(-1);
const runs = (one) => last(one)?.status === 'running';
const ends = (one, reply) => ({ ...one, messages: [...one.messages.slice(0, -1), { ...last(one), ...reply }] });
const lasted = (reply) => Math.max(1_000, Date.parse(STOPPED) - Date.parse(reply.createdAt));
const cut = (one, more = {}) => ends(one, { status: 'cancelled', error: INTERRUPTED, durationMs: lasted(last(one)), cutOff: { at: STOPPED, by: 'computer' }, ...more });
const saved = (one, words) => ends(one, {
  ...{ status: 'complete', durationMs: lasted(last(one)), cutOff: { at: STOPPED, by: 'computer', saved: true } },
  ...(words ? { blocks: [...last(one).blocks.filter((block) => block.type !== 'markdown'), { type: 'markdown', text: words }] } : {}),
});
/** The message the app sends a chat that goes on, and the reply to it. */
const goesOn = (one, by, now, words) => {
  const { settings, modelName } = last(one), at = { createdAt: now };
  return { ...one, messages: [
    ...one.messages,
    { id: `${one.id} after`, role: 'user', status: 'complete', ...at, afterStop: { by }, blocks: [{ type: 'markdown', text: 'The computer stopped. Go on from where you stopped.' }] },
    { id: `${one.id} went`, role: 'assistant', runId: `${one.id} went run`, status: 'running', ...at, settings, modelName, blocks: [{ type: 'activity', text: words, progress: { id: 'went', revision: 1 } }] },
  ] };
};

/** The chats of the world that work and are their user's, unlike those of its workflows. */
const atWork = (world) => {
  const named = Object.values(world.names);
  return world.conversations.filter((one) => runs(one) && !one.archived && (named.includes(one.id) || one.startedBy));
};
/** Those of them whose command waits for PowerShell. */
const hanging = (world) => {
  const waits = atWork(world).filter((one, at) => one.id === world.names.tide || at % 3 === 1);
  return Object.fromEntries(waits.map((one) => [one.id, Date.parse(WAITS)]));
};

/** What the window's workspace holds at each of these places, over the sample `world`. */
export function places(world) {
  const { conversations, now } = world, tide = world.names.tide;
  const all = (change) => conversations.map((one) => (runs(one) ? change(one) : one));
  const answers = (computer) => ({ ...world.answers, restart_computer: true, go_on_after_stop: [], stop_waiting_command: null, computer_state: computer });
  const stopped = { conversations: all((one) => cut(one)), answers: answers({}) };
  const twice = all((one) => {
    if (one.id !== tide) return cut(one);
    const at = { createdAt: '2026-12-24T14:31:00.000Z', durationMs: 1_060_000 };
    const again = goesOn(cut(one, { ...at, cutOff: { at: '2026-12-24T14:48:40.000Z', by: 'app' } }), 'app', '2026-12-24T14:50:00.000Z', 'The wind stands under the tide. The tests come next.');
    return cut(again, { cutOff: { at: STOPPED, by: 'app' } });
  });
  const hangs = { conversations, answers: answers({ powershell: { hangs: true, since: Date.parse(WAITS), chats: hanging(world) } }) };
  return {
    cut: stopped,
    cutnow: stopped,
    cuttwice: { ...stopped, conversations: twice },
    savedcut: { ...stopped, conversations: all((one) => saved(one, one.id === tide ? 'The wind stands under the tide, and its tests are next: `npm test -- --run wind`.' : undefined)) },
    wenton: { ...stopped, conversations: all((one) => (one.id === tide ? goesOn(cut(one), 'computer', now, 'I look at what the last command left before I run it again.') : cut(one))) },
    hangs,
    hangsnow: hangs,
    restarts: hangs,
    restartslater: hangs,
  };
}

/** How far each chat is with the restart, as the app tells it. */
export function restart(world, later) {
  const waits = hanging(world);
  const steps = later ? ['saved', 'saves', 'saved', 'works', 'ended'] : ['works', 'saves', 'asks', 'works', 'deaf'];
  const others = atWork(world).filter((one) => !waits[one.id]);
  const chats = Object.fromEntries([...Object.keys(waits).map((id) => [id, 'hangs']), ...others.map((one, at) => [one.id, steps[at % steps.length]])]);
  return { powershell: { hangs: true, since: Date.parse(WAITS), chats: waits }, restart: { chats, now: false } };
}
