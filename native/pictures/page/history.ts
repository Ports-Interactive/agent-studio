// The dialogs of a chat's history, over the workspaces the native side stages.
import type { Conversation } from '$lib/domain';
import fixtures from '../workspaces/history.json';
import { open, type Fixture } from './fixtures';
import { plain, PLAIN } from './plain';
import { stand } from './transport';

// The time the native side has it.
const NOW = Date.parse('2026-12-22T15:00:00.000Z');
Date.now = () => NOW;

/** What the native side names in them. */
export const measures = Object.fromEntries([
  ['rewind', 'dialog[open]'],
  ['undo-files', 'dialog[open]'],
  ['import-chats', 'dialog[open]'],
  ['rewind/message', 'dialog[open] form [role=combobox]'],
  ['undo-files/cancel', 'dialog[open] form .dialog-actions .secondary'],
  ['undo-files/confirm', 'dialog[open] form .dialog-actions .primary'],
  ['undo-files/files', '.undo-files'],
  ['import/search', '.import-search input'],
  ['import/account', '.import-account [role=combobox]'],
  ['import/studio/box', '.import-studio input'],
  ['import/again', '.import-toolbar .icon-button'],
  ['import/all/box', '.import-list-head input'],
  ...[1, 2, 3, 4, 5, 6].map((at) => [`chat at ${at}`, `.import-row:nth-child(${at})`]),
  ['import/failures', '.import-chats .error-banner'],
  ['import/confirm', '.import-chats .dialog-actions .primary'],
]);

/** The scene's own names, of those above. */
export const named = (names: string[]) =>
  Object.fromEntries(
    Object.entries(measures).filter(([name]) => names.includes(name.split(/\/| at /)[0])),
  );

export async function ready() {
  plain(PLAIN);
}

export function props(name: keyof typeof fixtures) {
  const fixture = fixtures[name] as unknown as Fixture & { listings?: Record<string, unknown> };
  const { chat } = open(fixture);
  stand({ ...fixture.answers, list_importable_chats: fixture.listings });
  return { chat: chat as Conversation, fleet: fixture.fleet, close: () => {} };
}
