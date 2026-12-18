// Seed a new Git project in the profile created by fixture.mjs. Each profile
// receives at most one seed. No CLI, provider account or outside repository.
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { build, runClean } from "./tests/qa.mjs";

export async function createProject(profile, binaries) {
  if (!profile?.trim()) throw new Error("Specify the disposable profile directory.");
  const root = resolve(profile);
  await runClean((binaries ?? await build()).get("journeys"), ["--project", root]);
  return {
    path: resolve(root, "projects", "Orchard"),
    subfolder: resolve(root, "projects", "Orchard", "app"),
    empty: resolve(root, "projects", "Empty"),
    folder: resolve(root, "projects", "Storage"),
    current: "main",
    other: "feature/apricot",
  };
}

if (process.argv[1] && pathToFileURL(process.argv[1]).href === import.meta.url) {
  if (process.argv.length !== 3) throw new Error("Specify one disposable profile.");
  await createProject(process.argv[2]);
}
