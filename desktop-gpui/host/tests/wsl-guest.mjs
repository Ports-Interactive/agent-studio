// An opt-in Linux PID namespace is essential. A normal WSL process can see
// other applications' process markers during cancellation. Never fall back to it.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { readFile } from 'node:fs/promises';
import { join } from 'node:path';

const files = ['scope-transfer.sh', 'scope-launch.sh', 'scope-cancel.sh', 'test.sh'];

export async function guest(distribution, folder) {
  assert.equal(process.platform, 'win32');
  assert(/^[A-Za-z0-9][A-Za-z0-9._ -]*$/.test(distribution), 'Select one named WSL distribution');
  const scripts = await Promise.all(files.map((name) => readFile(join(folder, name), 'base64')));
  const lines = [
    'set -euo pipefail',
    'umask 077',
    // No lookup of a home directory, login scripts, CLI or system account.
    '[[ $BASHPID == 1 && $EUID == 0 ]]',
    'read -r inside outside count < /proc/self/uid_map',
    '[[ $inside == 0 && $count == 1 ]]',
    '[[ -d /proc/1 && -f /proc/sys/kernel/random/uuid && ! -L /tmp ]]',
    'set -- /proc/[0-9]*',
    '[[ $# == 1 && $1 == /proc/1 ]]',
    'mount -n -t tmpfs -o nosuid,nodev,mode=700 tmpfs /tmp',
    'cd /tmp',
    'mkdir guest home',
    'export HOME=/tmp/home TMPDIR=/tmp',
    'echo "Private WSL process list and temporary filesystem ready"',
    ...files.map((name, i) => 'printf %s ' + scripts[i] + ' | base64 -d > guest/' + name),
    '/bin/bash --noprofile --norc /tmp/guest/test.sh --synthetic /tmp/guest </dev/null',
    'echo "Disposable WSL account checks passed"',
  ];
  const wsl = spawn(join(process.env.SystemRoot, 'System32', 'wsl.exe'), [
    '--distribution', distribution, '--cd', '/', '--exec',
    '/usr/bin/env', '-i', 'PATH=/usr/bin:/bin', 'LANG=C', 'HOME=/nonexistent',
    '/usr/bin/unshare', '--user', '--map-root-user', '--mount', '--propagation', 'private',
    '--pid', '--fork', '--mount-proc', '--net', '--kill-child=KILL',
    '/bin/bash', '--noprofile', '--norc', '-s',
  ], { windowsHide: true, stdio: ['pipe', 'inherit', 'inherit'] });
  const result = new Promise((resolve, reject) => {
    wsl.once('error', reject);
    wsl.stdin.on('error', reject);
    wsl.once('close', resolve);
  });
  wsl.stdin.end(lines.join('\n') + '\n');
  assert.equal(await result, 0, 'WSL isolation or synthetic account check failed');
}
