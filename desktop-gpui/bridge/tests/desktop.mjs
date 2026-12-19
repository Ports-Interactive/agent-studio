// The only input to the desktop fixture is a pipe. Neither the launcher nor
// the relay saves the pairing key or passes it on the process command line.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { createInterface } from 'node:readline';
import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';

export async function until(read, name) {
  // This is a failed-test deadline. The production command has no expiry.
  const deadline = Date.now() + 45_000;
  while (Date.now() < deadline) {
    const answer = await read();
    if (answer) return answer;
    await delay(80);
  }
  throw new Error('No ' + name + ' in the test window');
}

export async function desktop(server, executable) {
  const cwd = fileURLToPath(new URL('../', import.meta.url));
  const child = spawn(executable, ['--pipe'], {
    cwd,
    stdio: ['pipe', 'pipe', 'inherit'],
    windowsHide: true,
  });
  const ended = once(child, 'exit');
  const lines = createInterface({ input: child.stdout });
  const pending = [];
  let cursor = 0;
  let ready = 0;
  lines.on('line', (line) => {
    const event = JSON.parse(line);
    Object.defineProperty(event, 'sequence', { value: ++cursor });
    if (event.kind === 'ready') ready++;
    if (event.kind !== 'presence') pending.push(event);
  });
  function send(value) {
    child.stdin.write(JSON.stringify(value) + '\n');
  }
  const wait = (kind, match = () => true) =>
    until(() => {
      if (child.exitCode != null) throw new Error('Desktop bridge process ended before ' + kind);
      const index = pending.findIndex((e) => e.kind === kind && match(e));
      if (index >= 0) return pending.splice(index, 1)[0];
      const failure = pending.find(
        (e) => e.kind === 'error' || (e.kind === 'phase' && e.value === 'Disconnected' && e.detail),
      );
      if (failure) throw new Error('Desktop bridge: ' + (failure.detail || failure.message));
      return false;
    }, kind);
  async function close() {
    if (child.exitCode == null) child.stdin.end('{"op":"stop"}\n');
    const [status] = await ended;
    lines.close();
    assert.equal(status, 0, 'isolated desktop bridge process');
  }
  const pair = () => send({ op: 'pair', origin: server.origin, key: server.key });
  pair();
  try {
    const ids = await wait('opened');
    await wait('ready');
    await wait('phase', (e) => e.value === 'Connected');
    return {
      ...ids,
      send,
      close,
      wait,
      pair,
      cursor: () => cursor,
      readyCount: () => ready,
      read: async (chat) => {
        send({ op: 'read', chat });
        return wait('read');
      },
    };
  } catch (error) {
    await close();
    throw error;
  }
}
