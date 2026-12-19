// Keep login handling in the selected CLI. Never pass inherited provider settings,
// app data, workspace paths, API keys, or an agent session into the host.
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import assert from 'node:assert/strict';

export function installedEnvironment(output) {
  const temp = join(output, 'temp');
  mkdirSync(temp);
  const env = Object.fromEntries(
    [
      'SystemDrive',
      'SystemRoot',
      'windir',
      'ComSpec',
      'PATHEXT',
      'OS',
      'PROCESSOR_ARCHITECTURE',
      'ProgramData',
      'ProgramFiles',
      'ProgramFiles(x86)',
      'ProgramW6432',
      'USERDOMAIN',
      'USERNAME',
      'NUMBER_OF_PROCESSORS',
      'PSModulePath',
      'PATH',
      'USERPROFILE',
    ].flatMap((k) => (process.env[k] ? [[k, process.env[k]]] : [])),
  );
  assert(env.USERPROFILE && env.PATH);
  const test = {
    ...env,
    HOME: join(output, 'home'),
    TMP: temp,
    TEMP: temp,
    LOCALAPPDATA: join(output, 'local'),
    APPDATA: join(output, 'roaming'),
    PSModuleAnalysisCachePath: join(temp, 'ModuleAnalysisCache'),
  };
  for (const key of ['HOME', 'LOCALAPPDATA', 'APPDATA']) mkdirSync(test[key]);
  return test;
}
