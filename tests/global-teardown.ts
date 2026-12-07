import { existsSync, readFileSync, rmSync } from 'node:fs';

// Fails the run when a test's page made a copy of a conversation that differs from a full parse
// of it (src/lib/chat-snapshots.ts): something edited a message or a block in place, or changed a
// message without saying so, and saves and syncs would have missed that change. It also fails when
// an icon went on moving by itself rather than in a box that moves (src/lib/components/
// Spinner.svelte), for which the window draws all of itself again at every frame.
export default function globalTeardown() {
  const log = process.env.STUDIO_SNAPSHOT_LOG;
  if (!log || !existsSync(log)) return;
  const found = [...new Set(readFileSync(log, 'utf8').split('\n'))].filter(Boolean);
  rmSync(log, { force: true });
  const icons = found.filter((line) => line.includes('[icon-animation]'));
  const copies = found.filter((line) => !icons.includes(line));
  const problems = [
    { what: 'Copies of conversations differed from their live data:', lines: copies },
    { what: 'Icons went on moving by themselves:', lines: icons },
  ].filter(({ lines }) => lines.length);
  if (problems.length)
    throw new Error(
      problems.map(({ what, lines }) => [what, ...lines.slice(0, 20)].join('\n')).join('\n\n'),
    );
}
