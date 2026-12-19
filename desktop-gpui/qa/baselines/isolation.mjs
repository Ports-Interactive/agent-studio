// No installer, app workspace or provider home participates in the native
// comparison. Every case starts in a new, marked, physical child directory.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { join, delimiter } from 'node:path';
import { fileURLToPath } from 'node:url';
import { randomBytes } from 'node:crypto';

export const root = fileURLToPath(new URL('../../../', import.meta.url));
export const out = join(root, 'artifacts', 'gpui');
export const title = 'Agent Studio Desktop QA';
export const marker = 'agent-studio/benchmark/1';
export const names = ['home', 'local', 'roaming', 'tmp', 'webview', 'commands'];
export function fresh(prefix) {
  assert.equal(process.platform, 'win32');
  assert(/^[a-z-]+-$/.test(prefix));
  fs.mkdirSync(out, { recursive: true });
  assert.equal(fs.realpathSync.native(out), out, 'Use a physical worktree');
  const dir = fs.mkdtempSync(join(out, prefix));
  assert.equal(fs.realpathSync.native(dir), dir);
  fs.writeFileSync(join(dir, '.studio-reference'), marker, { flag: 'wx' });
  return dir;
}
export function profile(kind = 'tauri') {
  assert(['tauri', 'gpui'].includes(kind));
  const dir = fresh(kind + '-sample-');
  for (const name of names) fs.mkdirSync(join(dir, name));
  return dir;
}

export function environment(dir) {
  assert.equal(fs.realpathSync.native(dir), dir);
  assert.equal(fs.readFileSync(join(dir, '.studio-reference'), 'utf8'), marker);
  const system = Object.fromEntries(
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
    ].flatMap((k) => (process.env[k] ? [[k, process.env[k]]] : [])),
  );
  return {
    ...system,
    PATH: [
      join(dir, 'commands'),
      join(system.SystemRoot, 'System32'),
      system.SystemRoot,
      join(system.SystemRoot, 'System32', 'WindowsPowerShell', 'v1.0'),
    ].join(delimiter),
    APPDATA: join(dir, 'roaming'),
    LOCALAPPDATA: join(dir, 'local'),
    HOME: join(dir, 'home'),
    USERPROFILE: join(dir, 'home'),
    PSModuleAnalysisCachePath: join(dir, 'tmp', 'ModuleAnalysisCache'),
    TMP: join(dir, 'tmp'),
    TEMP: join(dir, 'tmp'),
    WEBVIEW2_USER_DATA_FOLDER: join(dir, 'webview'),
    STUDIO_REFERENCE_ROOT: dir,
  };
}

export function newIdentifier() {
  return 'com.agentstudio.benchmark.s' + randomBytes(8).toString('hex');
}

// A process launched outside the fixture, without a marker, or with a junction
// pointing into a real profile must fail BEFORE Tauri constructs the application.
// Resolve known folders once. There must be no per-read disk cost.
export function directories() {
  return [
    'fn reference_folder(kind:&str) -> Option<PathBuf> {',
    '  use std::os::windows::fs::MetadataExt;',
    '  static ROOT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();',
    '  let root=ROOT.get_or_init(|| {',
    '    let path=PathBuf::from(std::env::var_os("STUDIO_REFERENCE_ROOT").unwrap_or_default());',
    '    let require=|ok:bool| if !ok { std::process::exit(84) };',
    '    let base=PathBuf::from(' + JSON.stringify(out) + ');',
    '    require(path.parent()==Some(base.as_path()) && path.file_name().and_then(|n|n.to_str()).is_some_and(|n|n.starts_with("tauri-sample-")));',
    '    for entry in ["", ".studio-reference",' +
      names.map((n) => JSON.stringify(n)).join(',') +
      '] {',
    '       let p=if entry.is_empty(){path.clone()}else{path.join(entry)};',
    '       require(std::fs::symlink_metadata(&p).is_ok_and(|m| m.file_attributes() & 0x400 == 0));',
    '    }',
    '    require(std::fs::read_to_string(path.join(".studio-reference")).is_ok_and(|v|v==' +
      JSON.stringify(marker) +
      '));',
    '    for (key,sub) in [("HOME","home"),("USERPROFILE","home"),("APPDATA","roaming"),("LOCALAPPDATA","local"),("WEBVIEW2_USER_DATA_FOLDER","webview"),("TEMP","tmp"),("TMP","tmp")] {',
    '       require(std::env::var_os(key).is_some_and(|v| PathBuf::from(v)==path.join(sub)));',
    '    }',
    '    path',
    '  });',
    '  Some(root.join(kind))',
    '}',
  ].join('\n');
}
