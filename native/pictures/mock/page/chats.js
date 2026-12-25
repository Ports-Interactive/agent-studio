// The chats of the sample world: what was said before, what each does as the page opens, and what comes by itself.

const call = (t, what, more = {}) => ({ t, id: uid('k'), what, from: 0, part: 1, took: 3, state: 'ok', ...(t === 'edit' ? { add: 12, del: 3, lines: madeUpLines(what, more.add ?? 12, more.del ?? 3) } : {}), ...more });
const W = (...calls) => ({ k: 'work', id: uid('w'), calls });
const P = (text) => ({ k: 'say', id: uid('s'), text, full: text });
const made_ = (...ids) => ({ k: 'made', id: uid('d'), ids, lines: -1 });
const T = (text, took = 5) => call('think', '', { text, took });
const H = (title) => ({ k: 'chapter', id: uid('e'), title });
const V = (show) => ({ k: 'show', id: uid('v'), show, part: 1 });
/** Lays a finished reply out in time: each step where it began, and where its seconds went. */
function lay(parts, took) {
  const calls = parts.flatMap((p) => (p.k === 'work' ? p.calls : [])), busy = calls.reduce((n, k) => n + k.took, 0), k_ = busy > took * 0.72 ? (took * 0.72) / busy : 1, gap = (took - busy * k_) / (parts.filter((p) => p.k === 'say').length + calls.length + 1), line = []; let t = 0, open = null;
  const go_ = (family, secs) => { const last = line.at(-1); if (last?.[0] === family) last[2] = t + secs; else line.push([family, t, t + secs]); t += secs; };
  for (const p of parts) {
    p.from = t; if (p.k === 'chapter') { if (open) open.to = t; open = p; }
    if (p.k === 'say') go_('model', gap);
    if (p.k === 'work') for (const k of p.calls) { go_('model', gap); k.from = t; k.took = Math.max(1, k.took * k_); go_(KIND[k.t][4], k.took); }
  }
  if (open) open.to = t; if (took - t > 0.5) go_('model', took - t); return line;
}
/** One finished exchange. */
function told(c, at, asked, parts, end = {}) {
  parts = parts.map((p) => (p.t ? W(p) : p)); c.log.push({ ...mine(asked), at });
  c.log.push({ k: 'reply', id: uid('r'), m: c.m, a: c.a, lvl: c.lvl, at, parts, v: 0, line: lay(parts, end.took || 48), earlier: callsOf(c), end: { took: 48, files: 0, add: 0, del: 0, cost: 0.12, how: 'ok', week: 0.1, n: c.replies, ...end } });
  c.replies++; c.cost += end.cost || 0.12; const t = end.took || 48; c.spent.model += t * 0.56; c.spent.tools += t * 0.33; c.spent.rest += t * 0.04; c.spent.hold += t * 0.07; c.last = parts.findLast((p) => p.k === 'say')?.full || c.last;
}
/** A chat, its past, and what it is doing, already some seconds in. */
function live(o, past, asked, beats, seconds = 0) {
  const c = newChat(o); CHATS.push(c); past?.(c);
  if (beats) { c.log.push(mine(asked)); begin(c, beats); for (let t = 0; t < seconds && c.run; t += 0.25) step(c, 0.25); }
  return c;
}

const HELP = {
  gaps: { name: 'Gaps in the wind', m: 'haiku', secs: 46, asked: 'Find the harbours whose readings of the wind have gaps.', steps: ['Reads the stations', 'Counts the hours without wind', 'Compares day and night', 'Writes what it found'], found: 'Two harbours have no wind at night: Barra Grande and Pedra Alta.' },
  narrow: { name: 'The page at 390 pixels', m: 'sonnet', secs: 70, asked: 'Take pictures of the page at 390 pixels and say what breaks.', steps: ['Opens the page', 'Takes 6 pictures', 'Measures the labels', 'Writes what it found'], found: 'The names of the hours overlap below 380 pixels.' },
};
/** Sub-agents of an earlier reply: they stay on the Work tab with what they found. */
const crewed = (c, list, hours) => { const r = c.log.at(-1); list.forEach(([name, m, secs, asked, steps, found], i) => c.crew.push({ id: uid('h'), name, m, secs, t: secs, asked, steps, found, reply: r.id, at: -hours * 3600 - i * 40, ended: -hours * 3600 + secs })); };
/** A chat another one started and that has ended: it is found on the Work tab of the one that started it. */
function endedSub(o, asked, parts, end, hours) { const c = newChat({ in: 'chats', ...o }); CHATS.push(c); c.log.push({ k: 'mail', id: uid('l'), way: 'in', with: o.under, text: asked, at: end.at || 'Yesterday 17:40' }); const at = end.at || 'Yesterday 17:41'; c.log.push({ k: 'reply', id: uid('r'), m: c.m, a: c.a, lvl: c.lvl, at, parts, v: 0, line: lay(parts, end.took), earlier: [], end: { files: 0, add: 0, del: 0, cost: 0.3, how: 'ok', week: 0.1, n: 0, ...end } }); c.replies = 1; c.cost = end.cost || 0.3; c.last = parts.findLast((p) => p.k === 'say')?.full; Object.assign(c, { state: '', why: 'Finished', ended: -hours * 3600 }); return c; }
const REVIEW = { id: 'review', title: 'Review the chart’s code', m: 'astra', a: 'c1', lvl: 'High', asked: 'Review `Wind.svelte` and `TideChart.svelte`. Look for hours that do not line up.', beats: [
  B.think('Two sources of hours in one drawing: that is where to look.', 6), B.read('src/lib/Wind.svelte', 4), B.read('src/lib/TideChart.svelte', 4), B.read('src/lib/stations.ts', 4), B.find('getUTCHours', 3, 5), B.think('windAt counts in UTC, the chart in local time.', 7), B.run('node -e "…"', 6, ['Porto Novo  04:12 local', 'Porto Novo  07:12 wind', 'off by 3 h']),
  B.mail('tide', 'One finding: `windAt` counts in UTC and the chart in local time. At Porto Novo the wind stands three hours late.', [B.think('The review is right. Seen by the hour it is plain.', 4), B.say('The review found one real thing: the wind counted in UTC. This is what the page showed, and what it should show:'), B.show('late', 6), B.say('I’ll count both in the harbour’s own time.'), B.edit('src/lib/stations.ts', 3, 1, [' export const windAt = (s: Station, day: Day) =>', '-  s.wind.map((w) => [w.at.getUTCHours(), w.speed]);', '+  s.wind.map((w) => [hourIn(s.zone, w.at), w.speed]);', '+', '+const hourIn = (zone: string, at: Date) =>'])]),
  B.say('One finding, and the chat that asked has it: the wind counted in UTC while the chart counts in local time. Everything else lines up.')] };

const TIDE_LINES = { chart: [' <svg viewBox="0 0 720 260" role="img">', '-  <path d={curve(points)} />', '+  <path class="tide" d={curve(points)} />', '+  <Wind {station} {day} top={180} />', ' </svg>'], wind: ['+<script lang="ts">', "+  import { windAt } from './stations';", '+  let { station, day, top } = $props();', '+  const hours = $derived(windAt(station, day));', '+</script>'], test: [" test('is as high as both charts', () => {", '-  expect(height).toBe(180);', '+  expect(height).toBe(260);', ' });'], night: ['   {#each hours as [hour, speed]}', '-    <rect x={at(hour)} height={speed} />', '+    {#if speed === null}<text>no readings</text>', '+    {:else}<rect x={at(hour)} height={speed} />{/if}', '   {/each}'] };

function makeWorld() {
  muted = true; CHATS.length = 0; S.clock = 0; S.feed = []; S.wires = []; S.alerts = []; S.panels = {}; wait = 14; at = 0;
  live({ id: 'week', title: 'The week on one sheet', p: 'logbook', m: 'fable', a: 'a5', pin: true, ctx: 96, made: ['week'], branch: 'main' }, (c) => {
    told(c, 'Mon 9:12', 'Put a week of the logbook on one sheet I can print.', [W(call('read', 'src/week.svelte'), call('edit', 'src/week.svelte', { add: 61, del: 9 }), call('run', 'npm run print', { out: ['1 page, A4'] })), P('It fits on one sheet now, with a small curve of the tide beside each day. This is the third version, with the weekend set apart.'), made_('week')], { took: 412, files: 1, add: 61, del: 9, cost: 3.1 });
  });
  live({ id: 'tide', title: 'Show the wind under the tide', p: 'tidepool', m: 'opus', a: 'a1', ctx: 132, made: ['notes', 'after', 'before', 'novo', 'farol', 'stations'], prs: [209], branch: 'wind-under-tide', worktree: '' }, (c) => {
    told(c, 'Yesterday 18:20', 'Open the page of a harbour with a chart of the day’s tide.', [T('The table knows when the water turns. Between two turns the height follows half a cosine, so four numbers a day are enough for the whole curve.', 9), P('The table already knows when the water turns, so the chart can draw its curve from that.'), H('Find what the table knows'), W(call('read', 'src/lib/tide.ts'), call('read', 'src/routes/harbour/+page.svelte'), call('find', 'turns', { hits: 7 }), call('agents', '4 agents', { took: 74 })), H('Draw the curve'), W(call('edit', 'src/lib/TideChart.svelte', { add: 214, del: 0, fresh: true, took: 41, lines: ['+<script lang="ts">', "+  import { turns } from './tide';", '+  let { station, day } = $props();', '+  // Half a cosine between one turn of the water and the next.', '+  const points = $derived(curveOf(turns(station, day), 96));', '+</script>', '+', '+<svg viewBox="0 0 720 180" role="img" aria-label="Tide of the day">', '+  <path d={curve(points)} />', '+  {#each turns(station, day) as turn}', '+    <text x={xOf(turn.at)} y={yOf(turn.height) - 9}>{clock(turn.at)}</text>', '+  {/each}', '+</svg>'] }), call('test', 'npm test', { n: 44, took: 21 })), H('Put it on the page'), W(call('edit', 'src/routes/harbour/+page.svelte', { add: 9, del: 4, took: 8, lines: [' <h1>{station.name}</h1>', '-<img src={station.photo} alt="" />', '+<TideChart {station} {day} />', ' <TideTable {station} {day} />'] }), call('build', 'npm run build', { n: 340, took: 13 })), P('The page opens with a chart. High and low water are marked on the curve, and the table stays below it.'), made_('before', 'after'), { k: 'pr', id: uid('p'), pr: 209 }], { took: 380, files: 4, add: 388, del: 61, cost: 4.2, steps: [['Find what the table knows', 'done'], ['Draw the curve', 'done'], ['Put it on the page', 'done']] });
    crewed(c, [['Heights against the table', 'haiku', 64, 'Compare the curve with the printed table of the harbour master, hour by hour.', ['Reads the table', 'Measures the curve', 'Compares 24 hours'], 'The curve stays within **3 cm** of the printed table on every hour.'], ['Four ways to draw a curve', 'sonnet', 118, 'Try four ways of drawing the curve and time each.', ['Straight lines', 'Cosine', 'Splines', 'A picture from the server'], 'Half a cosine is as close as a spline and three times as short to write.'], ['Names on a phone', 'haiku', 41, 'Do the names of the hours fit at 390 pixels?', ['Opens the page', 'Takes 4 pictures'], 'They fit down to 380 pixels.'], ['What screen readers say', 'sonnet', 87, 'Listen to the page the way a screen reader reads it.', ['Reads the page', 'Lists what has no name', 'Writes what to add'], 'The chart had no name. It says “Tide of the day” now.']], 17);
    endedSub({ id: 'round', title: 'Round the heights to a tenth', p: 'tidepool', m: 'sol', a: 'c1', lvl: 'High', under: 'tide', by: 'tide', ctx: 22 }, 'Round every height the page shows to a tenth of a meter.', [W(call('find', 'toFixed', { hits: 5 }), call('edit', 'src/lib/tide.ts', { add: 5, del: 5 }), call('test', 'npm test', { n: 44, took: 19 })), P('Every height on the page has one digit after the point now. The readings themselves keep all of theirs.')], { took: 96, files: 1, add: 5, del: 5, cost: 0.21 }, 16.4);
    endedSub({ id: 'photo', title: 'Is the photo still needed?', p: 'tidepool', m: 'neon', a: 'g1', lvl: 'High', under: 'tide', by: 'tide', ctx: 15 }, 'The photo above the table is gone from the page. Is the file used anywhere else?', [W(call('find', 'harbour.jpg', { hits: 1 }), call('read', 'README.md')), P('Only the readme still shows it. The file can stay.')], { took: 38, cost: 0.04 }, 16.1);
    told(c, '11:21', 'Write the release notes as a page I can send around.', [W(call('run', 'git log --oneline v1.3..', { why: 'What has changed since 1.3', out: ['4c1e0d2 Draw the curve', '9b7a5f1 Mark high and low water', 'e20c44a Round the heights to a tenth', '27 commits'] }), call('edit', 'release-notes.html', { add: 142, del: 0, fresh: true })), P('The page tells what is new in three short parts, and prints on one sheet.'), made_('notes'), P('The names of the harbours are as the readings spell them.')], { took: 131, files: 1, add: 142, del: 0, cost: 1.41 });
    c.changes = [{ path: 'src/lib/tide.ts', add: 2, del: 1, reply: 0, lines: [' export type Turn = { at: number; height: number };', '-export const turns = (s: Station) => s.turns;', '+export const turns = (s: Station, day: Day) =>', '+  s.turns.filter((turn) => isOn(turn.at, day));'] }];
  }, 'Now show the wind under the tide, on the same hours.', [
    B.think('The wind comes hourly, the tide by its turns. One line of hours has to carry both.', 5), B.say('The wind comes hourly, the tide by its turns. I’ll put both on one line of hours.'),
    B.plan(['Read what the chart draws today', 'Draw the wind under the tide', 'Keep both charts in step', 'Mend the tests for the new height', 'Show it on one page']),
    B.read('src/lib/stations.ts'), B.read('src/lib/TideChart.svelte'), B.find('windAt', 6), B.tick(), B.fresh('src/lib/Wind.svelte', 31, TIDE_LINES.wind, 5), B.edit('src/lib/TideChart.svelte', 2, 1, TIDE_LINES.chart, 5), B.tick(),
    B.agents([HELP.gaps, HELP.narrow]), B.start(REVIEW), B.back('npm run dev'), B.run('npm run check', 4, ['svelte-check found 0 errors', 'and 0 warnings in 41 files']), B.say('The hours line up. Two agents look at the harbours without wind and at the narrow page while I test.'),
    B.test('npm test', 48, 16, 2), B.think('Two tests still expect the old height.', 5), B.edit('tests/chart.test.ts', 4, 4, TIDE_LINES.test, 7), B.test('npm test', 48, 14), B.tick(), B.join(),
    B.say('Two harbours have no wind at night. Their hours say “no readings” instead of leaving a gap.'), B.edit('src/lib/Wind.svelte', 5, 1, TIDE_LINES.night, 7), B.tick(), B.build('npm run build', 14), B.make('tides', 214), B.tick(),
    B.say('The page shows any harbour on any day of this week, with the wind below. Press a harbour to change it.'), B.pr(214), B.mail('map', 'The chart is 260 pixels high now, with the wind below it. Does the map still stand beside it?', [B.read('src/lib/Map.svelte', 4), B.think('The map was as high as the old chart.', 5), B.edit('src/lib/Map.svelte', 6, 4), B.mail('tide', 'It does now: the map takes the height of the chart by itself.', [B.say('The map follows the height of the chart now. Nothing left to do here.')]), B.say('The map takes the height of the chart by itself now.')]),
    B.say('Both charts stand on one line of hours. The pull request is open and its checks run.'),
  ], 53);
  live({ id: 'map', title: 'Which map should the harbours use', p: 'tidepool', m: 'fable', a: 'a2', ctx: 61, branch: 'map' }, null, 'The harbours need a map. Which one would you take?', [
    B.think('Depths matter here, streets do not.', 5), B.web('open sea charts', [['Open sea charts, free for small sites', 'seacharts.example'], ['Tiles by satellite', 'tiles.example'], ['Drawing a coast yourself', 'coast.example']], 6), B.read('src/routes/harbour/+page.svelte'),
    B.say('Three would do. They differ in what they show of the coast.'),
    B.ask([{ ask: 'Which map should the harbours use?', options: [['Sea charts', 'Depths and buoys, free for small sites'], ['Satellite', 'Pretty, and nothing about the water'], ['Drawn by us', 'Only our harbours, 40 KB']] }, { ask: 'What does it show at first?', options: [['All harbours'], ['The last one opened']] }], (a) => [B.say(`**${a[0]}** it is, opening with ${String(a[1]).toLowerCase()}.`), B.plan(['Draw the coast', 'Place the harbours', 'Open a harbour by pressing it']), B.fresh('src/lib/Map.svelte', 88), B.tick(), B.read('src/lib/stations.ts'), B.edit('src/lib/Map.svelte', 24, 3), B.tick(), B.test('npm test', 51, 11), B.edit('src/routes/harbour/+page.svelte', 7, 2), B.tick(), B.make('mapview', 168), B.say('The map stands beside the chart. Press a harbour, and the chart follows.')]),
  ], 40);
  live({ id: 'forecast', title: 'Read the forecast twice a day', p: 'tidepool', m: 'sonnet', a: 'a2', ctx: 38, branch: 'forecast-twice', prs: [87], lvl: 'High' }, (c) => {
    told(c, '11:44', 'Read the forecast twice a day.', [W(call('find', 'forecast', { hits: 9 }), call('read', 'src/lib/tide.ts'), call('edit', 'src/lib/forecast.ts', { add: 58, del: 9 }), call('test', 'npm test', { n: 46, took: 18 })), P('It reads at 6:00 and at 18:00 now, and says so when the service does not answer.'), { k: 'pr', id: uid('p'), pr: 87 }], { took: 400, files: 3, add: 58, del: 9, cost: 0.92 });
    Object.assign(c, { state: 'done', why: 'Finished' }); c.changes = [{ path: 'src/lib/forecast.ts', add: 58, del: 9, reply: 0, lines: madeUpLines('src/lib/forecast.ts', 4, 2) }];
  });
  live({ id: 'offline', title: 'Plan the offline mode', p: 'lantern', m: 'opus', a: 'a4', ctx: 47 }, null, 'Plan how the lantern works without a network.', [
    B.read('src/light.rs'), B.read('src/offline.rs'), B.think('What must it know when the phone is alone? The last readings, and how old they are.', 6), B.say('This is how I would do it, in three steps:'),
    B.approve('Working without a network', ['Keep the last readings on the phone', 'Say how old they are', 'Send what was changed once online'], [B.say('Good. I’ll start with what the phone keeps.'), B.plan(['Keep the last readings on the phone', 'Say how old they are', 'Send what was changed once online']), B.edit('src/offline.rs', 64, 5), B.test('cargo test', 38, 9), B.tick(), B.edit('src/light.rs', 18, 6), B.tick(), B.edit('src/offline.rs', 41, 2), B.test('cargo test', 43, 11), B.tick(), B.make('plan', 60), B.say('The lantern works without a network now. How it does is written down in `offline.md`.')]),
  ], 24);
  live({ id: 'icon', title: 'An icon for the lantern', p: 'lantern', m: 'neon', a: 'g1', ctx: 19, made: ['lantern'], lvl: 'High' }, null, 'Make an icon for the lantern. Show me a few before you decide.', [
    B.think('A lantern reads by its handle and its glow.', 5), B.say('Three drawings of the same lantern, from plain to night.'), B.make(['iconA', 'iconB', 'iconC'], 3),
    B.ask([{ ask: 'Which one?', pics: ['iconA', 'iconB', 'iconC'], options: [['Flat'], ['With glow'], ['Night']] }], (a) => [B.say(`**${a[0]}**. I’ll draw it at every size.`), B.fresh('assets/icon.svg', 46), B.run('node icons.mjs', 6, ['16  32  48', '128  256  512', '6 files written']), B.say('The icon is in place at six sizes. At 16 pixels the handle is one pixel thicker, so that it stays.')]),
  ], 4);
  live({ id: 'last', title: 'Keep the last station on the phone', p: 'lantern', m: 'fable', a: 'a3', ctx: 88 }, null, 'Keep the last station on the phone.', [
    B.read('src/offline.rs'), B.find('station', 11), B.edit('src/offline.rs', 9, 2), B.limit({ of: 'fable', then: [B.say('Going on where it stopped.'), B.edit('src/light.rs', 12, 1), B.test('cargo test', 38, 9), B.say('The phone remembers the last station, and opens with it.')] }),
  ], 30);
  live({ id: 'export', title: 'The export cuts the last line of a week', p: 'logbook', m: 'sonnet', a: 'a5', ctx: 52, branch: 'pdf-last-line' }, null, 'The export to PDF cuts the last line of a week.', [
    B.find('pageHeight', 4), B.read('export/pdf.ts'), B.think('The height of the footer is never taken off.', 6), B.edit('export/pdf.ts', 6, 2, ['   const lines = week.flatMap(linesOf);', '-  const room = page.height - margin;', '+  const room = page.height - margin - footer.height;', '   while (lines.length) {'], 8), B.test('npm test', 31, 12, 3),
    B.say('The line is back, but three tests measured the page with the mistake in it.'), B.think('They compare against saved pages.', 6), B.edit('tests/export.test.ts', 9, 9, null, 8), B.run('npm run pages -- --save', 7, ['week-51.pdf  2 pages', 'week-52.pdf  1 page', 'saved']), B.test('npm test', 31, 12), B.build('npm run build', 12, 120), B.say('No line is lost any more. Weeks of 58 lines and more go on to a second page.'),
  ], 26);
  live({ id: 'readings', title: 'Bring the readings of the buoys in', p: 'buoys', m: 'sol', a: 'c4', lvl: 'High', ctx: 73 }, null, 'Bring the readings of the buoys in from the radio files.', [
    B.plan(['Read the radio files', 'Build the importer', 'Import a month', 'Show what came in']), B.read('importer/radio.rs'), B.fresh('importer/read.rs', 96), B.tick(), B.hold('Waits for a build slot', 34, { what: 'cargo build --release', by: 'tide' }), B.build('cargo build --release', 22, 212), B.tick(), B.run('./import data/december', 8, ['B1  310 readings', 'B2  298 readings', 'B3  288 readings', 'B4  308 readings']), B.test('cargo test', 64, 12), B.tick(), B.make('readings', 40), B.tick(), B.say('1,204 readings came in from four buoys. B3 has a gap of six hours on the 11th.'),
  ], 15);
  live({ id: 'radio', title: 'Listen to the buoys over the radio', p: 'buoys', m: 'fable', a: 'a8', ctx: 118, watch: 'Listens to the radio' }, (c) => {
    told(c, '10:36', 'How does a reading get from a buoy to the page?', [W(call('read', 'importer/radio.rs'), call('read', 'importer/read.rs'), call('find', 'readings', { hits: 14 })), P('In four steps. Press one to see what happens there, or send a reading along the way:'), V('way'), P('The slowest part is the radio itself. Everything after it takes less than half a second.')], { took: 64, cost: 0.41 });
    told(c, '10:40', 'Listen to the radio and tell me when a buoy falls silent.', [W(call('read', 'importer/radio.rs'), call('run', 'tail -f radio.log', { out: ['listening on 156.8 MHz'] })), P('I listen in the background and write here when a buoy is silent for more than 30 minutes.')], { took: 96, cost: 0.8 });
    Object.assign(c, { state: 'wait', why: c.watch }); c.back = [{ id: uid('b'), name: 'tail -f radio.log', t: 4700 }];
  });
  live({ id: 'server', title: 'Move the site to the new server', p: 'harbour', m: 'opus', a: 'a12', ctx: 66 }, null, 'Move the site to the new server.', [
    B.read('nginx.conf'), B.read('deploy/site.sh'), B.run('rsync -a site/ new:/srv/site/', 6, ['Permission denied (publickey).'], true), B.fail('The server refused the key. Nothing was changed on it.', () => [B.run('rsync -a site/ new:/srv/site/', 6, ['sent 4,118,220 bytes', '212 files']), B.edit('nginx.conf', 14, 6), B.run('nginx -t', 3, ['syntax is ok', 'test is successful']), B.say('This time the key was taken. The site runs on the new server, and the old one still answers until you change the name.')]),
  ], 26);
  live({ id: 'photos', title: 'Take the photos out of git', p: 'harbour', m: 'opus', a: 'a13', ctx: 361, branch: 'main' }, null, 'Take the photos out of git, and keep them on the server.', [
    B.run('git count-objects -vH', 4, ['size-pack: 3.81 GiB']), B.think('Most of it is photos nobody links to any more.', 6), B.run('git filter-repo --path photos --invert-paths', 18, ['Parsed 1,911 commits', 'New history written in 9.4 s', 'Repacking your repo']), B.compact(368), B.say('The history is 31 MB now, from 3.8 GB. The photos lie in `/srv/photos`.'), B.show('repo', 5), B.edit('site/index.html', 22, 22), B.run('deploy/site.sh --dry-run', 7, ['would copy 14 files', 'would remove 0 files']), B.say('The site reads the photos from the server. Nothing was pushed yet: everybody who has a copy must fetch it again.'),
  ], 9);
  live({ id: 'neap', title: 'What is a neap tide?', p: '', m: 'opus', a: 'a4', ctx: 16 }, (c) => {
    told(c, '9:40', 'What is a neap tide? The table shows small ones next week and I don’t see why.', [T('Best shown with the moon itself: they can move it and see the water follow.', 6), P('Twice a month the sun and the moon pull at right angles, and the water moves the least. That is a **neap tide**. Drag the moon around the earth and watch the range:'), V('neap'), P('Next Wednesday the moon is in its last quarter, day 22. That is why the table shows the smallest range of the month.')], { took: 52, cost: 0.31 });
  });
  live({ id: 'names', title: 'Names of the islands in both languages', p: '', m: 'haiku', a: 'a4', ctx: 14, made: ['islands'], lvl: 'High' }, (c) => {
    told(c, '10:40', 'I need the names of the islands in both languages.', [W(call('web', 'islands of the coast', { pages: [['Chart 1402', 'charts.example'], ['Names of islands', 'names.example']] })), P('Fourteen names, each found in at least two sources. **Ilha Rasa** is in one only.'), made_('islands')], { took: 158, cost: 0.06 });
  });
  live({ id: 'left', title: 'What is left before tidepool 2.0?', p: '', m: 'opus', a: 'a1', ctx: 31 }, (c) => {
    told(c, 'Yesterday 21:14', 'What is left before tidepool 2.0?', [W(call('find', 'TODO', { hits: 12 }), call('read', 'README.md')), P('Three things: the map, reading the forecast twice a day, and a page that works on a phone. The rest is written down as done.')], { took: 74, cost: 0.38 });
  });
  Object.assign(chatOf('tide'), { cost: 9.02 });
  S.start = fresh(); S.drafts = [{ ...fresh(), id: 'dr1', p: 'logbook', text: 'Find words in old entries, also in the photos of pages' }];
  S.feed = [['circle-alert', 'server', 'failed', 640], ['circle-check', 'forecast', 'has finished', 840], ['mail', 'names', 'wrote to “What is left before tidepool 2.0?”', 4200]].map(([icon, c, text, ago]) => ({ id: uid('f'), at: -ago, icon, c, text }));
  foldDone(chatOf(S.chat)); muted = false;
}
/** A new chat before it is sent: the project last used, and whichever account has the most room. */
const fresh = () => ({ id: uid('dr'), p: chatOf()?.p ?? 'tidepool', m: 'opus', a: 'least', lvl: 'Max', text: '', images: [], branch: 'main', tree: false, runs: null });

// What comes by itself while nobody touches the window. Each returns true once it has begun something.
const quiet = (id) => { const c = chatOf(id); return c && c.in === 'chats' && !c.run && !c.mailed && !c.asleep ? c : null; };
STORY.push(
  () => { const c = quiet('radio'); if (!c || S.clock < 30) return false; begin(c, [B.read('radio.log', 4), B.say(pickFrom(['B3 answers again after 40 minutes. Its clock was an hour ahead.', 'All four buoys were heard in the last ten minutes.', 'B2 sent the same reading twice. I kept the first.'], c.replies)), B.think('Goes on listening.', 3)]); return true; },
  () => { const c = quiet('forecast'); if (!c || S.clock < 60 || c.replies > 3) return false; const p = PRS[87]; begin(c, [B.think('The check of #87 failed.', 4), B.run('npm test -- forecast', 6, ['✗ says so when the service is away', '  expected 18:00, got 17:00'], true), B.edit('src/lib/forecast.ts', 4, 2), B.test('npm test', 46, 10), B.say('The clock change was the reason. The check of #87 runs again.')]); p.checks.forEach((k) => { if (k[1] === 'bad') (k[1] = 'wait'), (k[3] = 0), (p.breaks = ''); }); return true; },
  () => { const c = quiet('left'), f = chatOf('tide'); if (!c || !f || f.run || S.clock < 90 || c.replies > 4) return false; carry('tide', 'left', 'The wind stands under the tide now. That was the last thing on your list for the chart.', [B.read('README.md', 3), B.edit('README.md', 2, 1), B.say('Taken off the list. What is left: the map, and a page that works on a phone.')]); return true; },
  () => { if (S.clock < 45 || CHATS.some((c) => c.id.startsWith('morning') && c.run)) return false; const id = uid('morning'), n = S.feed.length; const c = newChat({ id, title: `Stations at ${hm()}`, p: 'harbour', m: 'haiku', a: 'a13', lvl: 'High', flow: 'morning', once: true, ctx: 12 }); CHATS.push(c); c.log.push({ ...mine('Look at every station and write what changed.'), by: 'Check the harbours each morning' }); begin(c, [B.run('./stations --all', 7, ['14 stations', '13 answer', 'Pedra Alta: no answer']), B.think('One is silent.', 4), B.read('site/index.html'), B.say('13 of 14 stations answer. Pedra Alta has been silent since 9:20.')]); return n >= 0; },
  () => { const c = quiet('names'); if (!c || S.clock < 120 || c.replies > 4) return false; carry('map', 'names', 'How is the island at the harbour mouth spelled, Farol or Faról?', [B.web('Ilha do Farol', [['Chart 1402', 'charts.example']], 4), B.say('Farol, without an accent. All three sources agree.')]); return true; },
  () => { const c = quiet('export'); if (!c || c.replies > 5 || S.clock < 150) return false; carry('week', 'export', 'The sheet of the week is A4 across now. Does the export still fit?', [B.read('export/pdf.ts'), B.run('npm run pages -- --across', 6, ['week-52.pdf  1 page']), B.say('It fits, with room for two lines more.')]); return true; },
);

/** Work that comes from another chat, for whichever chat has been quiet the longest. */
const ERRANDS = [['The stations have a zone of their own now. Take it from there.', 'zone'], ['A station can be closed for the winter now. Say so where it is shown.', 'closed'], ['The readings carry the direction of the wind now.', 'direction'], ['Heights are in centimeters now, not in meters.', 'height'], ['The names of the harbours may be longer than 30 letters.', 'names']];
let errand = 0;
STORY.push(() => {
  const free = chats().filter((c) => quiet(c.id) && c.p && !c.under && !c.flow && !c.hidden && !c.runs && c.state !== 'done' && !watched(c) && !c.typed).sort((a, b) => (a.ended || 0) - (b.ended || 0)), c = free[0], f = c && chats().find((x) => x !== c && x.p === c.p && !x.hidden && !x.flow); if (!c || !f || S.clock < 100) return false;
  const [text, word] = ERRANDS[errand++ % ERRANDS.length], files = FILES[c.p], a = pickFrom(files, errand), b = pickFrom(files, errand + 1), rust = /rs$/.test(a);
  carry(f.id, c.id, text, [B.think('Where does that touch this chat?', 5), B.find(word, 4 + (errand % 6)), B.read(a), B.plan(['Read where it is used', 'Change it', 'Test it']), B.tick(), B.edit(a, 9 + (errand % 20), 2 + (errand % 5)), B.read(b), B.edit(b, 5, 2), B.tick(), B.test(rust ? 'cargo test' : 'npm test', 48, 16, errand % 3 ? 0 : 1), ...(errand % 3 ? [] : [B.think('One test still thinks the old way.', 5), B.edit(files.find((x) => /test/.test(x)) || a, 3, 3), B.test(rust ? 'cargo test' : 'npm test', 48, 14)]), B.tick(), B.build(rust ? 'cargo build' : 'npm run build', 15), B.say(`Taken over in \`${a}\` and \`${b}\`. Every test passes.`)]); return true;
});

// ---------- chats from the history ----------
const OLD = { asked: (t) => t + (/\?$/.test(t) ? '' : '.'), said: ['Done as asked. The tests pass.', 'It was one line in the end.', 'That took two tries; the second one holds.', 'Both ways would work. I took the one that is easier to read.', 'Nothing was wrong with it. The readings themselves were late.'] };
/** Opens a chat of the history as it was left. It comes back to Chats only with the next message. */
function oldChat(h) {
  const had = chatOf(h.id); if (had) return had;
  const c = newChat({ id: h.id, title: h.title, p: h.p, m: h.m, a: h.a, lvl: levelFor(h.m, 'Max'), in: 'history', when: h.when, ctx: 20 + (h.seed % 140) }), files = FILES[h.p] || FILES[''];
  const f = pickFrom(files, h.seed), g = pickFrom(files, h.seed + 2), add = 8 + (h.seed % 90), del = h.seed % 17;
  told(c, h.when, OLD.asked(h.title), h.p ? [W(call('find', h.title.split(' ').at(-1).toLowerCase(), { hits: 1 + (h.seed % 9) }), call('read', f), call('edit', f, { add, del }), call('test', 'npm test', { n: 40 + (h.seed % 12), took: 14 })), P(pickFrom(OLD.said, h.seed))] : [W(call('web', h.title, { pages: [['Two sources', 'pages.example']] })), P(pickFrom(OLD.said, h.seed + 3))], { took: 90 + (h.seed % 900), files: h.p ? 1 : 0, add: h.p ? add : 0, del, cost: 0.2 + (h.seed % 300) / 100 });
  if (h.seed % 2) told(c, h.when, 'And the same for the other page.', [W(call('read', g), call('edit', g, { add: 6, del: 2 })), P('The other page does it the same way now.')], { took: 60 + (h.seed % 200), files: 1, add: 6, del: 2, cost: 0.4 });
  if (h.p) c.changes = [{ path: f, add, del, reply: 0, lines: madeUpLines(f, add, del) }];
  c.state = ''; CHATS.push(c); return c;
}
