// An unhandled Playwright route rejection can terminate Node before a
// surrounding try/finally runs. Restrict the fallback to the exact copy of
// the program in this journey's fresh, physical output directory.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { realpathSync } from 'node:fs';
import { join, basename, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';

export function guardFixture(exe) {
  const directory = dirname(exe);
  assert.equal(realpathSync.native(exe), exe);
  assert.equal(basename(exe), 'studio-gpui.exe');
  assert.match(basename(directory), /^product-[a-zA-Z0-9]{6}$/);
  assert.equal(
    dirname(directory),
    join(fileURLToPath(new URL('../../', import.meta.url)), 'artifacts', 'gpui'),
  );
  const children = new Set();
  function close() {
    if (!children.size) return;
    // Opening the process handle first pins the instance across the image
    // check and Kill. A reused PID or a different executable is left alone.
    const command = [
      "$ErrorActionPreference='Stop'",
      "foreach($child in $env:STUDIO_QA_PIDS.Split(',')){",
      '  try { $app=Get-Process -Id ([int]$child) -ErrorAction Stop } catch {',
      "    if ($_.FullyQualifiedErrorId -eq 'NoProcessFoundForGivenId,Microsoft.PowerShell.Commands.GetProcessCommand') {continue}",
      '    throw',
      '  }',
      '  try {',
      '    $null=$app.Handle',
      '    if ($app.HasExited) {continue}',
      '    $image=$app.MainModule.FileName',
      "    if (!$image) {throw 'Cannot check disposable process image'}",
      '    if ($image -eq $env:STUDIO_QA_EXE) {',
      '      $app.Kill()',
      "      if (!$app.WaitForExit(10000)) {throw 'Disposable window still running'}",
      '    }',
      '  } catch {if (!$app.HasExited) {throw}} finally {$app.Dispose()}',
      '}',
      // PowerShell otherwise exits 1 after a missing last PID.
      'exit 0',
    ].join('\n');
    execFileSync(
      join(process.env.SystemRoot, 'System32/WindowsPowerShell/v1.0/powershell.exe'),
      ['-NoProfile', '-NonInteractive', '-Command', command],
      {
        windowsHide: true,
        env: {
          SystemRoot: process.env.SystemRoot,
          USERPROFILE: directory,
          HOME: directory,
          LOCALAPPDATA: directory,
          APPDATA: directory,
          PSModuleAnalysisCachePath: join(directory, 'GuardModuleAnalysisCache'),
          TEMP: directory,
          TMP: directory,
          STUDIO_QA_PIDS: [...children].join(','),
          STUDIO_QA_EXE: exe,
        },
      },
    );
    children.clear();
  }
  process.once('exit', close);
  return {
    watch(pid) {
      assert(Number.isSafeInteger(pid) && pid > 0);
      children.add(pid);
      return pid;
    },
    exited: (pid) => children.delete(pid),
    close,
  };
}
