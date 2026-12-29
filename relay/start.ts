/**
 * Runs the relay: `npm run build` once for the phone's page, then `npm run relay`, with a random key of
 * at least 32 characters in AGENT_STUDIO_RELAY_TOKEN. One process for each data folder. The key and that
 * folder whole are the relay's identity, which every computer keeps to: to move a relay, stop it, take
 * the folder, key and address along, and never let paired computers meet an empty one instead.
 */
import { resolve } from 'node:path';
import { createRelay } from './server.ts';
const token = process.env.AGENT_STUDIO_RELAY_TOKEN ?? '';
const host = process.env.AGENT_STUDIO_RELAY_HOST ?? '127.0.0.1';
const port = Number(process.env.AGENT_STUDIO_RELAY_PORT ?? 4317);
const server = createRelay({
  token,
  directory: resolve(process.env.AGENT_STUDIO_RELAY_DATA ?? '.relay-data'),
  webDirectory: resolve(process.env.AGENT_STUDIO_WEB_DIR ?? 'build'),
  downloadsDirectory: process.env.AGENT_STUDIO_DOWNLOADS_DIR
    ? resolve(process.env.AGENT_STUDIO_DOWNLOADS_DIR)
    : undefined,
});
server.listen(port, host, () =>
  process.stdout.write(
    `Agent Studio relay listening on ${host}:${port}. Pairing key is supplied through the environment.\n`,
  ),
);
