import { build, runClean } from "./tests/qa.mjs";

const binaries = await build({ check: true });
// This upstream integration test would write to the logged-in user's Credential
// Manager. Compile it unchanged and leave its execution to an isolated OS account.
await runClean(binaries.get("studio_host"), [
  "--test-threads=8",
  "--skip", "relay::credentials::tests::protected_pairing_roundtrips_isolates_replaces_and_forgets",
]);
await runClean(binaries.get("journeys"), []);
