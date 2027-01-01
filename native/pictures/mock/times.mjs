// Eleven weeks of chats for the page Time of Usage (docs/standards/native-window.md): how long their replies took and what
// that went to. Commands and work in the background take more of it week by week, and the oldest recorded nothing. The
// design's own page has none of it, so the window alone is pictured (window.mjs); how it looks was picked on 2026-12-31
// from ways drawn over real times.
const HOUR = 3_600_000, DAY = 24 * HOUR;
const DAYS = 77;
/** How many days ago replies began to record what their time went to, and to tell reading from commands. */
const RECORDED = 48, READ = 27;

/** The same numbers each time. */
function dice(seed) {
  let at = seed;
  return () => (at = (at * 16807) % 2147483647) / 2147483647;
}

const DID = ['Draw', 'Read', 'Round', 'Compare', 'Import', 'Sort', 'Check', 'Write down', 'Speed up', 'Mend', 'Print', 'Translate'];
const WHAT = [
  'the tides of the week', 'the buoys of Porto Novo', 'ten years of readings', 'the wind by the hour', 'the map of the coast', 'the harbour lights', 'the table of the office',
  'the gusts of the night', 'the gaps in the archive', 'the page for the phone', 'the shelf at low water',
];

/** What `hours` of a reply went to, in milliseconds, `along` the weeks from 0 to 1. */
function spent(hours, along, ago, roll) {
  const near = (share) => share * (0.6 + 0.8 * roll());
  const parts = {
    thinking: near(0.24), writing: near(0.07), calls: near(0.11), commands: near(0.24 + 0.16 * along), user: near(0.05), held: near(0.02 + 0.08 * along),
    background: near(0.02 + 0.2 * along), startup: near(0.03), compaction: near(0.02),
  };
  if (ago <= READ) parts.reading = near(0.09);
  const all = Object.values(parts).reduce((sum, part) => sum + part, 0);
  return Object.fromEntries(Object.entries(parts).map(([kind, part]) => [kind, Math.round((part / all) * hours * HOUR)]));
}

/** What the replies of the sample world ran with, one for each model. */
function engines(world) {
  const known = new Map();
  for (const { messages } of world.conversations)
    for (const { role, settings, modelName, executionLabel } of messages)
      if (role === 'assistant' && settings && modelName && !known.has(modelName)) known.set(modelName, { settings, modelName, executionLabel });
  return ['Opus 5.6', 'Fable 5.5', 'Sol 6.2', 'Sonnet 5.6'].map((name) => known.get(name));
}

/** The chats, all of them put away, so that the list beside the page stays that of the sample. */
function chats(world) {
  const roll = dice(41), now = Date.parse(world.now), kinds = engines(world);
  const places = [...new Map(world.conversations.filter((own) => own.location?.path).map((own) => [own.location.path, own.location])).values()];
  const made = [];
  for (let ago = DAYS - 1; ago >= 0; ago--) {
    const along = 1 - ago / DAYS, free = [0, 6].includes(new Date(now - ago * DAY).getDay());
    const count = Math.floor(roll() * (free ? 2 : 3)) + (free ? 0 : 1);
    for (let nth = 0; nth < count; nth++) {
      const flows = roll() < 0.35, at = made.length, name = `${DID[at % DID.length]} ${WHAT[(at * 5) % WHAT.length]}`;
      // Most take an hour or three and a few a whole day, as they do.
      const long = flows ? 0.3 : (1.3 + 1.9 * along) * Math.exp((roll() + roll() + roll() - 1.5) * 1.7);
      const engine = kinds[Math.min(3, Math.floor(roll() * roll() * 5))], location = places[Math.floor(roll() * roll() * places.length)];
      const replies = flows ? 1 : 1 + Math.floor(roll() * 3), messages = [];
      for (let reply = 0; reply < replies; reply++) {
        const hours = (long / replies) * (0.7 + 0.6 * roll()), id = `time ${at} ${reply}`;
        // Each on a day of its own, the last one today at the latest and over by now.
        const began = Math.min(now - ago * DAY - (replies - 1 - reply) * DAY - roll() * 6 * HOUR, now - hours * HOUR - 60_000);
        const own = { createdAt: new Date(began).toISOString(), status: 'complete' };
        messages.push({ id: `${id} asked`, role: 'user', blocks: [{ type: 'markdown', text: name }], ...(flows ? { sentBy: 'workflow' } : {}), ...own });
        messages.push({
          id, role: 'assistant', runId: id, ...engine, durationMs: Math.round(hours * HOUR), blocks: [{ type: 'markdown', text: 'It is done.' }],
          ...(ago <= RECORDED ? { timeSpent: { version: 2, revision: 1, runId: id, spent: spent(hours, along, ago, roll) } } : {}), ...own,
        });
      }
      const [first, last] = [messages[0], messages.at(-1)];
      made.push({ id: `time ${at}`, title: name, createdAt: first.createdAt, updatedAt: last.createdAt, messages, location, settings: engine.settings, archived: true });
    }
  }
  return made;
}

/** The sample world's chats without their times, which are those of two weeks alone, and these. */
export const conversations = (world) => [
  ...world.conversations.map((own) => ({ ...own, messages: own.messages.map(({ durationMs: _, timeSpent: __, ...message }) => message) })),
  ...chats(world),
];

/** What is pressed for each place. A few of them have no more chats than a first day has. */
export const PLACES = {
  time: [],
  timecolumns: [['click', 'time/picture']],
  timeweek: [['click', 'time/piece/6']],
  timeweekcolumns: [['click', 'time/picture'], ['click', 'time/piece/5']],
  timemodels: [['click', 'tab/Models']],
  timemodel: [['click', 'tab/Models'], ['click', 'time/row/Opus 5.6']],
  timeprojects: [['click', 'tab/Projects']],
  timewaits: [['click', 'time/only/Waiting']],
  timetip: [['hover', 'time/over-time']],
  timetypical: [['click', 'time/Typical']],
  timeall: [['click', 'time/All']],
  timereplies: [['click', 'tab/Per reply']],
  timeday: [['click', 'tab/Today']],
  timedays: [['click', 'tab/7 days']],
  timequarter: [['click', 'tab/12 weeks']],
  timeever: [['click', 'tab/All']],
  timeempty: [],
  timeone: [],
};
/** The chats of a place, where they are not all of them. */
export const few = {
  timeempty: () => [],
  timeone: (world) => chats(world).slice(-1),
};
