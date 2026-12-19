// What this computer's CPU, memory and GPU are doing and how much of it is Agent Studio's, as the
// desktop app reads it (src-tauri/core/src/resources.rs), for the tracker at the foot of the sidebar and
// its details (requested 2026-12-16: "add a small CPU, memory and GPU tracker on the side menu,
// also separate between what comes from Agent Studio (and it's agents, commands, etc) and
// everything else, by clicking on it you can get full details").
import { z } from 'zod';
import { pcJob, pcSessions, pcTrain } from './pc-reservations';

const split = z.object({ total: z.number(), studio: z.number() });
const ownerKey = z.union([
  z.enum(['app', 'user', 'system', 'wsl']),
  z.object({ chat: z.string() }),
  z.object({ session: z.string() }),
]);
const program = z.object({
  name: z.string(),
  distribution: z.string().optional(),
  processes: z.number(),
  cpu: z.number(),
  memory: z.number(),
  gpu: z.number().optional(),
  gpuMemory: z.number().optional(),
});
const owner = z.object({
  owner: ownerKey,
  studio: z.boolean(),
  processes: z.number(),
  cpu: z.number(),
  memory: z.number(),
  gpu: z.number().optional(),
  gpuMemory: z.number().optional(),
  ended: z.number(),
  programs: z.array(program),
});
const adapter = z.object({
  name: z.string(),
  utilization: z.number(),
  studio: z.number(),
  engines: z.array(z.object({ kind: z.string(), utilization: z.number() })),
  memoryUsed: z.number().optional(),
  memoryTotal: z.number().optional(),
  studioMemory: z.number(),
});
const point = z.tuple([
  z.number(),
  z.number(),
  z.number(),
  z.number(),
  z.number(),
  z.number().nullable(),
  z.number().nullable(),
]);
export const resourceUsageSchema = z.object({
  at: z.number(),
  cores: z.number(),
  cpu: split,
  memory: z.object({ total: z.number(), used: z.number(), studio: z.number() }),
  gpu: split.optional(),
  history: z.array(point).optional(),
  details: z.object({ owners: z.array(owner), adapters: z.array(adapter) }).optional(),
});

/** All of a resource in use and Agent Studio's part of it, in percent. */
export type ResourceSplit = z.infer<typeof split>;
export type ResourceOwnerKey = z.infer<typeof ownerKey>;
export type ResourceProgram = z.infer<typeof program>;
export type ResourceOwner = z.infer<typeof owner>;
export type ResourceAdapter = z.infer<typeof adapter>;
/**
 * A reading's totals: when, the CPU and Agent Studio's part of it, the memory in use and Agent
 * Studio's, and the GPU and Agent Studio's part of it (null where it was not read).
 */
export type ResourcePoint = z.infer<typeof point>;
export type ResourceUsage = z.infer<typeof resourceUsageSchema>;

/** What the app answered, or nothing where it could not read the computer or answered otherwise. */
export function resourceUsage(value: unknown): ResourceUsage | undefined {
  const parsed = resourceUsageSchema.safeParse(value);
  return parsed.success ? parsed.data : undefined;
}

/** A reading's totals, as the history keeps them. */
export const resourcePoint = (usage: ResourceUsage): ResourcePoint => [
  usage.at,
  usage.cpu.total,
  usage.cpu.studio,
  usage.memory.used,
  usage.memory.studio,
  usage.gpu?.total ?? null,
  usage.gpu?.studio ?? null,
];

/** The readings of the last ten minutes, the details' charts' span, a reading every two seconds. */
export const RESOURCE_SPAN_MS = 10 * 60_000;

/**
 * The history with a newer reading: a reading already kept, as an ask within two seconds of the
 * last is told, changes nothing; what is older than the charts' span goes.
 */
export function withPoint(history: ResourcePoint[], next: ResourcePoint): ResourcePoint[] {
  const last = history.at(-1);
  if (last && last[0] >= next[0]) return history;
  return [...history.filter((p) => p[0] >= next[0] - RESOURCE_SPAN_MS), next];
}

/** A share in percent: whole above ten, a tenth below, as Task Manager's columns read. */
export function percentText(value: number): string {
  if (value <= 0) return '0%';
  if (value < 0.1) return '<0.1%';
  return value < 10 ? `${value.toFixed(1)}%` : `${Math.round(value)}%`;
}

/** Bytes of memory: a tenth of a gigabyte above one, whole megabytes below. */
export function memoryText(bytes: number): string {
  const gb = bytes / 2 ** 30;
  if (gb >= 100) return `${Math.round(gb)} GB`;
  if (gb >= 1) return `${gb.toFixed(1)} GB`;
  return `${Math.round(bytes / 2 ** 20)} MB`;
}

export type ResourceKind = 'cpu' | 'memory' | 'gpu';

/** A meter of the sidebar's tracker: how full it is, and Agent Studio's part, as fractions. */
export type ResourceMeter = {
  kind: ResourceKind;
  name: string;
  value: string;
  total: number;
  studio: number;
  /** What it holds, said in full. */
  text: string;
};

// Four places are as fine as a bar is drawn.
const fraction = (value: number) =>
  Number.isFinite(value) ? Math.round(Math.min(1, Math.max(0, value)) * 10_000) / 10_000 : 0;

/** The sidebar tracker's meters: CPU, memory, and the GPU where it was read. */
export function resourceMeters(usage: ResourceUsage): ResourceMeter[] {
  const { cpu, memory, gpu } = usage;
  const memoryTotal = memory.total || 1;
  const meters: ResourceMeter[] = [
    {
      kind: 'cpu',
      name: 'CPU',
      value: `${Math.round(cpu.total)}%`,
      total: fraction(cpu.total / 100),
      studio: fraction(Math.min(cpu.studio, cpu.total) / 100),
      text: `CPU ${percentText(cpu.total)} · Agent Studio ${percentText(cpu.studio)}`,
    },
    {
      kind: 'memory',
      name: 'RAM',
      value: `${Math.round((memory.used / memoryTotal) * 100)}%`,
      total: fraction(memory.used / memoryTotal),
      studio: fraction(Math.min(memory.studio, memory.used) / memoryTotal),
      text: `Memory ${memoryText(memory.used)} of ${memoryText(memory.total)} · Agent Studio ${memoryText(memory.studio)}`,
    },
  ];
  if (gpu)
    meters.push({
      kind: 'gpu',
      name: 'GPU',
      value: `${Math.round(gpu.total)}%`,
      total: fraction(gpu.total / 100),
      studio: fraction(Math.min(gpu.studio, gpu.total) / 100),
      text: `GPU ${percentText(gpu.total)} · Agent Studio ${percentText(gpu.studio)}`,
    });
  return meters;
}

/** An owner as text, for keys. */
export const ownerId = (owner: ResourceOwnerKey) =>
  typeof owner === 'string'
    ? owner
    : 'chat' in owner
      ? `chat:${owner.chat}`
      : `session:${owner.session}`;

/** Who an owner is, naming a chat, a workflow's or a screen's command by `title`. */
export function ownerName(owner: ResourceOwnerKey, title: (id: string) => string): string {
  if (typeof owner === 'object')
    return 'chat' in owner ? title(owner.chat) : (pcSessions[owner.session] ?? 'Another session');
  return { app: 'App', user: 'Your programs', system: 'System', wsl: 'WSL' }[owner];
}

/** A chat's own id, where an owner is a chat rather than a workflow's or a screen's command or a merge train. */
export const ownerChat = (owner: ResourceOwnerKey) =>
  typeof owner === 'object' && 'chat' in owner && !pcJob(owner.chat) && !pcTrain(owner.chat)
    ? owner.chat
    : undefined;

export type ResourceColumn = 'cpu' | 'memory' | 'gpu' | 'gpuMemory';

const columnValue = (row: { [key in ResourceColumn]?: number }, column: ResourceColumn) =>
  row[column] ?? 0;

/** Rows by a column, the largest first, then by CPU and memory, then by name. */
export function byColumn<
  T extends { cpu: number; memory: number; gpu?: number; gpuMemory?: number },
>(rows: T[], column: ResourceColumn, name: (row: T) => string): T[] {
  return [...rows].sort(
    (a, b) =>
      columnValue(b, column) - columnValue(a, column) ||
      b.cpu - a.cpu ||
      b.memory - a.memory ||
      name(a).localeCompare(name(b)),
  );
}

/** What everything but Agent Studio used: the computer's totals less Agent Studio's. */
export function otherUse(usage: ResourceUsage) {
  return {
    cpu: Math.max(0, usage.cpu.total - usage.cpu.studio),
    memory: Math.max(0, usage.memory.used - usage.memory.studio),
    gpu: usage.gpu ? Math.max(0, usage.gpu.total - usage.gpu.studio) : undefined,
  };
}

/** An engine's kind as Task Manager names it. */
export function engineName(kind: string): string {
  const names: Record<string, string> = {
    '3D': '3D',
    Copy: 'Copy',
    Compute: 'Compute',
    VideoDecode: 'Video decode',
    VideoEncode: 'Video encode',
    VideoProcessing: 'Video processing',
    Security: 'Security',
    Cuda: 'CUDA',
    VR: 'VR',
  };
  return names[kind] ?? kind.replace(/([a-z])([A-Z])/g, '$1 $2');
}

/**
 * A chart of the history: a stacked area of Agent Studio's part under the rest, each a path in a
 * box `width` wide over the charts' span and 100 high, a gap where no reading was taken for more
 * than ten seconds (the window was hidden). `value` gives a point's total and Agent Studio's part,
 * as fractions of the whole.
 */
export function chartPaths(
  history: ResourcePoint[],
  value: (point: ResourcePoint) => [number, number] | undefined,
  width: number,
  now = history.at(-1)?.[0] ?? 0,
): { total: string; studio: string; line: string } {
  const start = now - RESOURCE_SPAN_MS;
  const x = (at: number) => (((at - start) / RESOURCE_SPAN_MS) * width).toFixed(1);
  const y = (share: number) => (100 - fraction(share) * 100).toFixed(1);
  const runs: { at: number; total: number; studio: number }[][] = [];
  let previous: number | undefined;
  for (const point of history) {
    if (point[0] < start) continue;
    const found = value(point);
    if (!found) {
      previous = undefined;
      continue;
    }
    const [total, studio] = found;
    if (previous === undefined || point[0] - previous > 10_000) runs.push([]);
    runs.at(-1)!.push({ at: point[0], total, studio: Math.min(studio, total) });
    previous = point[0];
  }
  const area = (run: { at: number }[], top: (index: number) => number) =>
    run.length < 2
      ? ''
      : `M${x(run[0].at)},100 ` +
        run.map((p, i) => `L${x(p.at)},${y(top(i))}`).join(' ') +
        ` L${x(run.at(-1)!.at)},100 Z`;
  const line = (run: { at: number; total: number }[]) =>
    run.length < 2 ? '' : run.map((p, i) => `${i ? 'L' : 'M'}${x(p.at)},${y(p.total)}`).join(' ');
  return {
    total: runs
      .map((run) => area(run, (i) => run[i].total))
      .join(' ')
      .trim(),
    studio: runs
      .map((run) => area(run, (i) => run[i].studio))
      .join(' ')
      .trim(),
    line: runs.map(line).join(' ').trim(),
  };
}
