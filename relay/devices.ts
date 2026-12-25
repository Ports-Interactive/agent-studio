// The phones and browsers signed in to a workspace, which its computers list in Settings: what each
// is, and when it last asked for something here. Computers tell of themselves with their heartbeats
// (server.ts). Nothing more is kept of one: no address, version or name of whoever uses it.
import { closeSync, fsyncSync, openSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { z } from 'zod';

const deviceSchema = z.object({
  kind: z.enum(['phone', 'tablet', 'computer']),
  name: z.string(),
  seen: z.number(),
});
const diskSchema = z.object({
  version: z.literal(1),
  // Each by the identity of its session.
  devices: z.array(z.tuple([z.string(), deviceSchema])),
});
type Device = z.infer<typeof deviceSchema>;
/** An open page asks every few seconds: that it was here is written down this often at most. */
const writeEvery = 5 * 60_000;

/** What a browser says it runs on. */
export function deviceOf(agent = ''): Pick<Device, 'kind' | 'name'> {
  if (/iPhone|iPod/.test(agent)) return { kind: 'phone', name: 'iPhone' };
  if (/iPad/.test(agent)) return { kind: 'tablet', name: 'iPad' };
  if (/Android/.test(agent))
    return /Mobile/.test(agent)
      ? { kind: 'phone', name: 'Android phone' }
      : { kind: 'tablet', name: 'Android tablet' };
  const systems: [RegExp, string][] = [
    [/Windows/, 'Windows'],
    [/Macintosh/, 'macOS'],
    [/CrOS/, 'ChromeOS'],
    [/Linux/, 'Linux'],
  ];
  const system = systems.find(([mark]) => mark.test(agent))?.[1];
  return { kind: 'computer', name: system ? `Browser on ${system}` : 'Browser' };
}

export function signedInDevices({
  directory,
  now,
  sessionActive,
}: {
  directory: string;
  now: () => number;
  sessionActive: (session: string) => boolean;
}) {
  const file = join(directory, 'browser-devices.json');
  let devices = new Map<string, Device>();
  let written = 0;
  try {
    devices = new Map(diskSchema.parse(JSON.parse(readFileSync(file, 'utf8'))).devices);
  } catch {
    // Each comes back as it next asks for something.
  }
  function write() {
    written = now();
    devices = new Map([...devices].filter(([session]) => sessionActive(session)));
    const temporary = `${file}.tmp`;
    try {
      writeFileSync(temporary, JSON.stringify({ version: 1, devices: [...devices] }), {
        mode: 0o600,
      });
      const fd = openSync(temporary, 'r+');
      try {
        fsyncSync(fd);
      } finally {
        closeSync(fd);
      }
      renameSync(temporary, file);
    } catch {
      // What was last seen is no reason to refuse what a browser asks.
    }
  }
  return {
    /** The browser of `session` asked for something. */
    seen(session: string, agent: string | undefined) {
      const known = devices.has(session);
      devices.set(session, { ...deviceOf(agent), seen: now() });
      if (!known || now() - written >= writeEvery) write();
    },
    /** Those still signed in, the one last here first. */
    list: () =>
      [...devices]
        .filter(([session]) => sessionActive(session))
        .map(([session, device]) => ({ session, ...device }))
        .sort((a, b) => b.seen - a.seen),
  };
}
