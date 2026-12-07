import { z } from 'zod';

// The auto-compaction size new Claude and Codex chats start with, the same on every device of the
// workspace (Settings → Auto-compaction). An agent without one follows its CLI's own (Automatic).
// A chat keeps the size it started with, which its usage panel changes for that chat alone.
const size = z.number().int().positive();
// Unknown agents are dropped rather than refused, so an agent a later release adds never makes
// this release refuse the workspace.
export const autoCompactDefaultsSchema = z.object({
  claude: size.optional(),
  codex: size.optional(),
});
export type AutoCompactDefaults = z.infer<typeof autoCompactDefaultsSchema>;
export type AutoCompactAgent = keyof AutoCompactDefaults;
export const autoCompactAgents: readonly AutoCompactAgent[] = ['claude', 'codex'];

/** Whether chats of `provider` take an auto-compaction size: Claude's and Codex's. */
export const takesAutoCompact = (provider: string): provider is AutoCompactAgent =>
  provider === 'claude' || provider === 'codex';

/** The size a new chat of `provider` starts with, or none to follow its CLI. */
export const autoCompactDefault = (
  defaults: AutoCompactDefaults | undefined,
  provider: string,
): number | undefined => (takesAutoCompact(provider) ? defaults?.[provider] : undefined);

/** The order every device stores the defaults in, so equal defaults compare equal as text. */
const stored = (defaults: AutoCompactDefaults): AutoCompactDefaults => ({
  ...(defaults.claude ? { claude: defaults.claude } : {}),
  ...(defaults.codex ? { codex: defaults.codex } : {}),
});

/** The defaults with `agent`'s set to `tokens`, or back to Automatic without a size. */
export function withAutoCompactDefault(
  defaults: AutoCompactDefaults | undefined,
  agent: AutoCompactAgent,
  tokens: number | undefined,
): AutoCompactDefaults {
  return stored({ ...defaults, [agent]: tokens });
}

/**
 * `settings` with the size new chats of their agent start with, in place of any they had: none
 * for Automatic and for agents without auto-compaction.
 */
export function withStartingSize<T extends { provider: string; autoCompactTokens?: number }>(
  settings: T,
  defaults: AutoCompactDefaults | undefined,
): T {
  const copy = { ...settings };
  delete copy.autoCompactTokens;
  const tokens = autoCompactDefault(defaults, settings.provider);
  return tokens ? { ...copy, autoCompactTokens: tokens } : copy;
}

/** Whether two copies hold the same sizes; none at all is every agent on Automatic. */
export const sameAutoCompactDefaults = (a?: AutoCompactDefaults, b?: AutoCompactDefaults) =>
  a?.claude === b?.claude && a?.codex === b?.codex;

/**
 * Keeps each agent's size as the side that changed it since the shared base has it, this device's
 * when both did. A side without the defaults predates them (an older relay or app drops them), so
 * its absence removes nothing.
 */
export function mergeAutoCompactDefaults(
  base: AutoCompactDefaults | undefined,
  local: AutoCompactDefaults | undefined,
  remote: AutoCompactDefaults | undefined,
): AutoCompactDefaults | undefined {
  if (!remote) return local;
  if (!local) return remote;
  const merged: AutoCompactDefaults = {};
  for (const agent of autoCompactAgents)
    merged[agent] = local[agent] !== base?.[agent] ? local[agent] : remote[agent];
  return stored(merged);
}
