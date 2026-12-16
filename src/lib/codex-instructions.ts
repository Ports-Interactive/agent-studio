import { z } from 'zod';

// Workspace-wide text that Agent Studio gives every interactive Codex chat as developer
// instructions, after any its profile's own config sets (requested 2026-12-16: Claude chats had
// such a setting and Codex chats none). Unlike Claude's, it has no default text: absent or empty,
// it adds nothing.
export const codexInstructionsSchema = z
  .string()
  .refine((text) => !text.includes('\0'), 'Instructions cannot contain null characters.');

export const codexInstructions = (workspace: { codexInstructions?: string }) =>
  workspace.codexInstructions ?? '';

/** The stored form of edited text: nothing written keeps nothing. */
export const storedCodexInstructions = (text: string) => (text.trim() ? text : undefined);

/** Only a side that changed since the shared base replaces the other side's value. */
export function mergeCodexInstructions(
  base: string | undefined,
  local: string | undefined,
  remote: string | undefined,
) {
  return local !== base ? local : remote;
}
