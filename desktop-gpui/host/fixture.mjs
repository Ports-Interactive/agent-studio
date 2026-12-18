// Stages a new disposable native workspace. The fixture never opens a user profile.
import { resolve } from "node:path";
import { build, runClean } from "./tests/qa.mjs";

if (process.argv.length !== 3 || !process.argv[2].trim()) {
  throw new Error("Expected one new directory for the test profile and CLI fixtures.");
}
const binaries = await build();
await runClean(binaries.get("journeys"), ["--prepare", resolve(process.argv[2])]);
