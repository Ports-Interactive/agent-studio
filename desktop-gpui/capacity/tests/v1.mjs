// Test against the source modules used by the 1.x window, without mounting
// Svelte or importing its storage or transport.
import { readFileSync } from 'node:fs';
import { registerHooks } from 'node:module';
import { extname } from 'node:path';

registerHooks({
  resolve(name, context, next) {
    if (context.parentURL?.endsWith('.ts') && name.startsWith('./') && !extname(name))
      return next(name + '.ts', context);
    return next(name, context);
  },
});
const broker = await import('../../../src/lib/pc-reservations.ts');
const resources = await import('../../../src/lib/resource-usage.ts');
const energy = await import('../../../src/lib/shutdown-watch.ts');
const { rowIcon } = await import('../../../src/lib/row-icon.ts');
const motion = await import('../../../src/lib/sidebar-motion.ts');
const title = (id) =>
  broker.pcName(id, (key) => {
    const job = broker.pcJob(key);
    if (job) return job.kind === 'screen' ? 'Screen one' : 'Workflow one';
    return 'Chat ' + key;
  });
function oracle(f) {
  if (f.case === 'flight') {
    const from = f.from ?? (f.to?.shown && motion.dropFrom(f.to));
    const to = f.to ?? (f.from?.shown && motion.liftTo(f.from));
    if (!from || !to) return null;
    const rail = motion.wireRail([f.from, f.to].filter(Boolean).map((e) => e.left));
    const flight = motion.wireFlight(from, to, rail, { x: 0, y: 0, ratio: f.ratio });
    if (!flight) return null;
    return {
      arrives: flight.arrives,
      line: flight.line,
      total: flight.total,
      lands: flight.lands,
      head: flight.head.map(({ transform, opacity }) => [
        ...transform.match(/-?[\d.]+(?=px)/g).map(Number),
        opacity,
      ]),
    };
  }
  if (f.case === 'glyph')
    return f.rows.map((row) => {
      const picked = rowIcon({ ...row, marks: f.marks });
      return picked && f.marks.includes(picked) ? picked : null;
    });
  if (f.case === 'snapshot') {
    const result = broker.pcSnapshotSchema.safeParse(f.raw);
    if (!result.success) return null;
    const snapshot = result.data;
    snapshot.works = snapshot.works.filter((t) => broker.pcTaskShown(t, f.now));
    return {
      snapshot,
      busy: broker.pcBusy(snapshot),
      reservations: broker.pcReservationTitle(snapshot.reservations, title),
      queue: broker.pcQueueTitle(snapshot),
      holds: f.ids.map((id) => broker.pcHold(snapshot, id, title)),
      active: f.ids.map((id) => broker.pcActive(snapshot, id)),
      marks: broker.pcMarks(snapshot, f.ids, title),
      groups: broker.pcTurnGroups(snapshot.turns).map((g) => g.turns),
      notes: snapshot.turns.map((t) => broker.pcTurnNote(t, f.now)),
      reasons: snapshot.slots.map((s) => broker.pcSlotReason(s, snapshot.slots, snapshot.builds)),
    };
  }
  if (f.case === 'history') {
    const records = broker.pcRecords(f.raw);
    const turns = broker.pcTurnRecords(f.raw);
    return {
      totals: broker.pcTotals(records),
      turns: turns.map((t) => [t.id, t.waitedMs, t.waiting, broker.pcTurnEnd(t)]),
      records: records.map((r) => [
        r.id,
        broker.pcWaited(r),
        broker.pcEndedBy(r),
        r.ranBeside.map((b) => broker.pcBesideText(b, title)),
        r.frozen.map((p) => p.processes),
        r.stopped.flatMap((p) => p.programs.map((s) => broker.pcOutcome(s.outcome))),
        (r.machine?.programs ?? []).map((p) => broker.pcOwner(p.owner, title)),
      ]),
    };
  }
  if (f.case === 'resources') {
    const u = resources.resourceUsage(f.raw);
    if (!u) return null;
    const names = (row) => resources.ownerName(row.owner, title);
    const owners = u.details?.owners ?? [];
    const path = (of) => resources.chartPaths(u.history ?? [], of, 600);
    return {
      meters: resources.resourceMeters(u),
      point: resources.resourcePoint(u),
      owners: owners.map((o) => [
        resources.ownerId(o.owner),
        names(o),
        resources.ownerChat(o.owner),
      ]),
      orders: ['cpu', 'memory', 'gpu', 'gpuMemory'].map((col) =>
        resources.byColumn(owners, col, names).map((o) => resources.ownerId(o.owner)),
      ),
      profiles: [
        path((p) => [p[1] / 100, p[2] / 100]),
        path((p) => [p[3] / u.memory.total, p[4] / u.memory.total]),
        ...(u.gpu
          ? [path((p) => (p[5] === null ? undefined : [p[5] / 100, (p[6] ?? 0) / 100]))]
          : []),
      ],
    };
  }
  if (f.case === 'display')
    return {
      bytes: f.bytes.map(resources.memoryText),
      percent: f.percent.map(resources.percentText),
      labels: f.labels.map(broker.pcShortLabel),
      engines: f.engines.map(resources.engineName),
      waiting: f.waiting.map(energy.waitingText),
    };
  if (f.case === 'states')
    return f.inputs.map(({ state, ...input }) => energy.watchStep(state, input));
  throw new Error('Unexpected case ' + f.case);
}
const fixtures = JSON.parse(readFileSync(0, 'utf8'));
process.stdout.write(JSON.stringify(fixtures.map(oracle)));
