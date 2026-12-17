import { describe, expect, it } from 'vitest';
import {
  RESOURCE_SPAN_MS,
  byColumn,
  chartPaths,
  engineName,
  memoryText,
  otherUse,
  ownerChat,
  ownerId,
  ownerName,
  percentText,
  resourceMeters,
  resourcePoint,
  resourceUsage,
  withPoint,
  type ResourcePoint,
  type ResourceUsage,
} from './resource-usage';

const GB = 2 ** 30;

const answer = (extra: Partial<ResourceUsage> = {}): ResourceUsage => ({
  at: 1_000_000,
  cores: 32,
  cpu: { total: 23.4, studio: 9.1 },
  memory: { total: 64 * GB, used: 26 * GB, studio: 4.2 * GB },
  gpu: { total: 12, studio: 3 },
  ...extra,
});

describe('resource usage', () => {
  it('reads what the app answers and nothing else', () => {
    const native = {
      at: 1_765_900_000_000,
      cores: 32,
      cpu: { total: 50, studio: 37.5 },
      memory: { total: 68719476736, used: 25769803776, studio: 2093796352 },
      gpu: { total: 60, studio: 45 },
      history: [[1_765_900_000_000, 50, 37.5, 25769803776, 2093796352, null, null]],
      details: {
        owners: [
          {
            owner: { chat: 'chat-a' },
            studio: true,
            processes: 2,
            cpu: 30,
            memory: 1493172224,
            gpu: 40,
            gpuMemory: 6442450944,
            ended: 15,
            programs: [
              { name: 'cargo.exe', processes: 1, cpu: 12.5, memory: 1073741824 },
              {
                name: 'Ubuntu',
                distribution: 'Ubuntu',
                processes: 12,
                cpu: 25,
                memory: 2147483648,
              },
            ],
          },
          {
            owner: 'app',
            studio: true,
            processes: 2,
            cpu: 7.5,
            memory: 524288000,
            ended: 0,
            programs: [],
          },
          {
            owner: { session: 'codex' },
            studio: false,
            processes: 1,
            cpu: 1,
            memory: 1,
            ended: 0,
            programs: [],
          },
        ],
        adapters: [
          {
            name: 'NVIDIA GeForce RTX 5080',
            utilization: 60,
            studio: 45,
            engines: [{ kind: '3D', utilization: 60 }],
            memoryUsed: 9663676416,
            memoryTotal: 17179869184,
            studioMemory: 6442450944,
          },
        ],
      },
    };
    const read = resourceUsage(native);
    expect(read?.details?.owners[0].programs[1].distribution).toBe('Ubuntu');
    expect(read?.history?.[0][5]).toBeNull();
    // An app that cannot read its computer answers nothing; anything else is not a reading.
    expect(resourceUsage(null)).toBeUndefined();
    expect(resourceUsage(undefined)).toBeUndefined();
    expect(resourceUsage({ at: 1, cores: 4, cpu: { total: 1 } })).toBeUndefined();
    expect(
      resourceUsage({ ...native, details: { owners: [{ owner: 'robot' }], adapters: [] } }),
    ).toBeUndefined();
  });

  it('writes shares and memory as Task Manager does', () => {
    expect(percentText(0)).toBe('0%');
    expect(percentText(0.04)).toBe('<0.1%');
    expect(percentText(2.44)).toBe('2.4%');
    expect(percentText(9.96)).toBe('10.0%');
    expect(percentText(23.4)).toBe('23%');
    expect(memoryText(512 * 2 ** 20)).toBe('512 MB');
    expect(memoryText(4.24 * GB)).toBe('4.2 GB');
    expect(memoryText(128 * GB)).toBe('128 GB');
  });

  it('has a meter for the CPU, the memory and a GPU that was read, Agent Studio within each', () => {
    const meters = resourceMeters(answer());
    expect(meters.map((m) => [m.name, m.value])).toEqual([
      ['CPU', '23%'],
      ['RAM', '41%'],
      ['GPU', '12%'],
    ]);
    expect(meters[0].total).toBeCloseTo(0.234);
    expect(meters[0].studio).toBeCloseTo(0.091);
    expect(meters[1].studio).toBeCloseTo(4.2 / 64);
    expect(meters[1].text).toBe('Memory 26.0 GB of 64.0 GB · Agent Studio 4.2 GB');
    expect(meters[2].text).toBe('GPU 12% · Agent Studio 3.0%');
    // No GPU read, no meter of it; Agent Studio's part never more than the whole.
    const without = resourceMeters(answer({ gpu: undefined, cpu: { total: 10, studio: 12 } }));
    expect(without.map((m) => m.kind)).toEqual(['cpu', 'memory']);
    expect(without[0].studio).toBe(without[0].total);
  });

  it('names owners, and opens chats only', () => {
    const title = (id: string) => `«${id}»`;
    expect(ownerName('app', title)).toBe('App');
    expect(ownerName('user', title)).toBe('Your programs');
    expect(ownerName('wsl', title)).toBe('WSL');
    expect(ownerName({ chat: 'a1' }, title)).toBe('«a1»');
    expect(ownerName({ session: 'claude-app' }, title)).toBe('Claude app');
    expect(ownerName({ session: 'later' }, title)).toBe('Another session');
    expect(ownerId({ chat: 'a1' })).toBe('chat:a1');
    expect(ownerId('system')).toBe('system');
    expect(ownerChat({ chat: '4d7c2a10-3b4f-4f61-9a3c-1f2e3d4c5b6a' })).toBe(
      '4d7c2a10-3b4f-4f61-9a3c-1f2e3d4c5b6a',
    );
    expect(ownerChat({ chat: 'workflow:run-1:job-2' })).toBeUndefined();
    expect(ownerChat({ chat: 'screen:s1:job-2' })).toBeUndefined();
    expect(ownerChat('app')).toBeUndefined();
  });

  it('sorts by the chosen column, then CPU, memory and name', () => {
    const rows = [
      { name: 'b', cpu: 1, memory: 5, gpu: 9 },
      { name: 'a', cpu: 1, memory: 5, gpu: 9 },
      { name: 'c', cpu: 4, memory: 1 },
    ];
    expect(byColumn(rows, 'cpu', (r) => r.name).map((r) => r.name)).toEqual(['c', 'a', 'b']);
    expect(byColumn(rows, 'gpu', (r) => r.name).map((r) => r.name)).toEqual(['a', 'b', 'c']);
    expect(byColumn(rows, 'memory', (r) => r.name).map((r) => r.name)).toEqual(['a', 'b', 'c']);
  });

  it('tells what everything else used and names engines', () => {
    expect(otherUse(answer())).toEqual({ cpu: 23.4 - 9.1, memory: 21.8 * GB, gpu: 9 });
    expect(otherUse(answer({ gpu: undefined })).gpu).toBeUndefined();
    expect(engineName('VideoDecode')).toBe('Video decode');
    expect(engineName('LegacyOverlay')).toBe('Legacy Overlay');
  });

  it('keeps ten minutes of readings, each once', () => {
    const at = (seconds: number): ResourcePoint => [seconds * 1000, 1, 0, 1, 0, null, null];
    let history: ResourcePoint[] = [];
    history = withPoint(history, at(1));
    history = withPoint(history, at(3));
    // The same reading told again.
    expect(withPoint(history, at(3))).toBe(history);
    history = withPoint(history, at(3 + RESOURCE_SPAN_MS / 1000));
    expect(history.map((p) => p[0] / 1000)).toEqual([3, 3 + RESOURCE_SPAN_MS / 1000]);
    expect(resourcePoint(answer())).toEqual([1_000_000, 23.4, 9.1, 26 * GB, 4.2 * GB, 12, 3]);
  });

  it('charts Agent Studio’s part under the rest, with a gap where nothing was read', () => {
    const now = RESOURCE_SPAN_MS;
    const point = (at: number, total: number, studio: number): ResourcePoint => [
      at,
      total,
      studio,
      0,
      0,
      null,
      null,
    ];
    const history = [
      // Older than the charts' span.
      point(now - RESOURCE_SPAN_MS - 2_000, 90, 90),
      point(now - 30_000, 50, 10),
      point(now - 28_000, 100, 20),
      // Twenty-six seconds without a reading: another run.
      point(now - 2_000, 0, 0),
      point(now, 20, 40),
    ];
    const paths = chartPaths(history, (p) => [p[1] / 100, p[2] / 100], 600, now);
    expect(paths.total).toBe(
      'M570.0,100 L570.0,50.0 L572.0,0.0 L572.0,100 Z M598.0,100 L598.0,100.0 L600.0,80.0 L600.0,100 Z',
    );
    // Agent Studio's part, never above the whole.
    expect(paths.studio).toBe(
      'M570.0,100 L570.0,90.0 L572.0,80.0 L572.0,100 Z M598.0,100 L598.0,100.0 L600.0,80.0 L600.0,100 Z',
    );
    expect(paths.line).toBe('M570.0,50.0 L572.0,0.0 M598.0,100.0 L600.0,80.0');
    // Nothing read of a kind, nothing drawn.
    expect(chartPaths(history, () => undefined, 600, now)).toEqual({
      total: '',
      studio: '',
      line: '',
    });
  });
});
