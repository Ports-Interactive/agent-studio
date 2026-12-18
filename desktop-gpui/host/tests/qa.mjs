// Compile normally, then start the produced tests with an isolated HOME. Keep the
// original opt-in provider, platform and live-network tests opt-in. Never forward CLI
// settings, login data, sign-in environment, a user's git config or an OS temp path.
import { spawn } from "node:child_process";
import { once } from "node:events";
import { lstat, mkdir, mkdtemp, realpath, rm } from "node:fs/promises";
import { delimiter, dirname, join, parse } from "node:path";
import { tmpdir } from "node:os";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";

const cwd = dirname(dirname(fileURLToPath(import.meta.url)));
const windows = process.platform === "win32";
const binaries = new Map();

async function execute(program, args, env = process.env, records = false) {
  const child = spawn(program, args, {
    cwd,
    env,
    stdio: ["ignore", records ? "pipe" : "inherit", "inherit"],
    windowsHide: true,
  });
  const finished = once(child, "close");
  if (records) {
    for await (const line of createInterface({ input: child.stdout })) {
      const data = JSON.parse(line);
      if (data.reason === "compiler-artifact" && data.profile.test && data.executable) {
        binaries.set(data.target.name, data.executable);
      }
    }
  }
  const [code, signal] = await finished;
  if (code !== 0) throw new Error(program + " failed with " + (signal || code));
}

export function environment(dir) {
  const env = {};
  for (const key of [
    "SystemRoot", "WINDIR", "COMSPEC", "COMPUTERNAME", "HOSTNAME", "OS", "PATHEXT",
    "PROCESSOR_ARCHITECTURE", "PROCESSOR_IDENTIFIER", "NUMBER_OF_PROCESSORS",
    "ProgramFiles", "ProgramFiles(x86)", "ProgramW6432", "ProgramData",
    "CommonProgramFiles", "CommonProgramFiles(x86)", "CommonProgramW6432",
    "USERDOMAIN", "USERNAME", "USER", "LANG", "LC_ALL", "TZ",
  ]) if (process.env[key]) env[key] = process.env[key];
  const search = windows ? [
    join(env.SystemRoot, "system32"),
    env.SystemRoot,
    join(env.SystemRoot, "System32", "WindowsPowerShell", "v1.0"),
    join(env.ProgramFiles, "Git", "cmd"),
    join(env.ProgramFiles, "PowerShell", "7"),
  ] : ["/usr/bin", "/bin", "/usr/local/bin"];
  const home = join(dir, "home");
  return {
    ...env,
    PATH: [dirname(process.execPath), ...search].join(delimiter),
    HOME: home, USERPROFILE: home, TMPDIR: dir, TEMP: dir, TMP: dir,
    APPDATA: join(dir, "roaming"), LOCALAPPDATA: join(dir, "local"),
    CLAUDE_CONFIG_DIR: join(home, ".claude"), CODEX_HOME: join(home, ".codex"),
    AGY_CLI_FORCE_FILE_TOKEN_STORAGE: "1", AGY_CLI_DISABLE_AUTO_UPDATE: "true",
    DISABLE_AUTOUPDATER: "1", GIT_CEILING_DIRECTORIES: dir, GIT_CONFIG_NOSYSTEM: "1",
    RUST_MIN_STACK: "8388608",
  };
}

export async function build({ check = false, optimized = false } = {}) {
  const buildTemp = join(cwd, "target", "tmp");
  await mkdir(buildTemp, { recursive: true });
  const env = { ...process.env, TEMP: buildTemp, TMP: buildTemp, TMPDIR: buildTemp };
  const args = ["test", "--locked", "--no-run", "--message-format=json-render-diagnostics"];
  if (optimized) args.push("--release");
  if (check) {
    await execute("cargo", ["fmt", "--all", "--check"], env);
    await execute("cargo", ["clippy", "--all-targets", "--locked", "--", "-D", "warnings"], env);
  } else {
    args.push("--test", "journeys");
  }
  await execute("cargo", args, env, true);
  return binaries;
}

async function underRepository(dir) {
  for (;;) {
    try {
      await lstat(join(dir, ".git"));
      return true;
    } catch (error) {
      if (error.code !== "ENOENT") throw error;
    }
    if (dirname(dir) === dir) return false;
    dir = dirname(dir);
  }
}

export async function testRoot() {
  // Several inherited tests explicitly need to be outside any git tree and outside
  // every project's instruction search path. Prefer the checkout volume to a cramped
  // Windows system drive when this checkout has its own drive.
  // A short 8.3 TEMP path and its full physical name are intentionally different to
  // the desktop's redirection guard. Always request the full physical path in QA.
  const disk = parse(cwd).root;
  const differentDisk = windows && disk.toLowerCase() !== parse(tmpdir()).root.toLowerCase();
  const explicit = process.env.STUDIO_HOST_QA_TEMP;
  const base = await realpath(explicit || (differentDisk ? disk : tmpdir()));
  if (!(await underRepository(base))) return base;
  if (!explicit) {
    const fallback = await realpath(windows ? disk : "/tmp");
    if (!(await underRepository(fallback))) return fallback;
  }
  throw new Error("Set STUDIO_HOST_QA_TEMP to a directory outside any Git repository.");
}

export async function runClean(test, args) {
  if (!test) throw new Error("Missing test executable");
  const temp = await mkdtemp(join(await testRoot(), "studio-host-qa-"));
  try {
    const env = environment(temp);
    await Promise.all([env.APPDATA, env.LOCALAPPDATA, env.HOME].map(dir => mkdir(dir)));
    await execute(test, args, env);
  } finally {
    await rm(temp, { recursive: true, force: true, maxRetries: 5 });
  }
}
