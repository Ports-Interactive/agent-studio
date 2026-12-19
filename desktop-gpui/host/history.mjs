// A real QA workspace with isolated CLI transcripts and a disposable Undo checkpoint.
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { build, runClean } from "./tests/qa.mjs";

export async function createHistory(area, binaries, {device = false} = {}) {
  if (!area?.trim()) throw new Error("Specify a new disposable directory.");
  const root = resolve(area);
  await runClean((binaries ?? await build()).get("journeys"), [device ? "--history-device" : "--history", root]);
  return JSON.parse(await readFile(resolve(root, "history.json"), "utf8"));
}

if (process.argv[1] && pathToFileURL(process.argv[1]).href === import.meta.url) {
  if (process.argv.length !== 3) throw new Error("Specify one disposable directory.");
  console.log(JSON.stringify(await createHistory(process.argv[2])));
}
