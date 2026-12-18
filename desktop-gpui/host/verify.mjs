// Compile normally, then start the produced tests with an isolated HOME. Keep the
// original opt-in provider, platform and live-network tests opt-in. Never forward CLI
// settings, login data, sign-in environment, a user's git config or an OS temp path.
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdir, mkdtemp, realpath, rm } from "node:fs/promises";
import { delimiter, dirname, join, parse } from "node:path";
import { tmpdir } from "node:os";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";

const cwd = dirname(fileURLToPath(import.meta.url));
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

function environment(dir) {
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

const buildTemp = join(cwd, "target", "tmp");
await mkdir(buildTemp, { recursive: true });
const buildEnv = { ...process.env, TEMP: buildTemp, TMP: buildTemp, TMPDIR: buildTemp };
await execute("cargo", ["fmt", "--all", "--check"], buildEnv);
await execute("cargo", ["clippy", "--all-targets", "--locked", "--", "-D", "warnings"], buildEnv);
await execute("cargo", ["test", "--locked", "--no-run", "--message-format=json-render-diagnostics"], buildEnv, true);
for (const name of ["studio_host", "journeys"]) {
  const test = binaries.get(name);
  if (!test) throw new Error("Did not build " + name);
  // Several inherited tests explicitly need to be outside any git tree and outside
  // every project's instruction search path. Prefer the checkout volume to a cramped
  // Windows system drive when this checkout has its own drive.
  // A short 8.3 TEMP path and its full physical name are intentionally different to
  // the desktop's redirection guard. Always request the full physical path in QA.
  const disk = parse(cwd).root;
  const differentDisk = windows && disk.toLowerCase() !== parse(tmpdir()).root.toLowerCase();
  const base = process.env.STUDIO_HOST_QA_TEMP || (differentDisk ? disk : tmpdir());
  const temp = await mkdtemp(join(await realpath(base), "studio-host-qa-"));
  try {
    const env = environment(temp);
    await Promise.all([env.APPDATA, env.LOCALAPPDATA, env.HOME].map(dir => mkdir(dir)));
    // This upstream integration test would write to the logged-in user's Credential
    // Manager. Compile it unchanged and leave its execution to an isolated OS account.
    const options = name === "studio_host" ? [
      "--test-threads=8", "--skip", "relay::credentials::tests::protected_pairing_roundtrips_isolates_replaces_and_forgets",
    ] : [];
    await execute(test, options, env);
  } finally {
    await rm(temp, { recursive: true, force: true, maxRetries: 5 });
  }
}
