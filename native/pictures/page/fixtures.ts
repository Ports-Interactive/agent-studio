// What the scenes of an area show on both sides (workspaces/<area>.json): the chat, account and answers
// the native side stages, given to 1.x's own components.
import type { Conversation, Workspace } from '$lib/domain';
import { stand } from './transport';

export type Fixture = Workspace & {
  accounts: { models: Record<string, { id: string; name: string; contextWindow?: number }[]> };
  answers: Record<string, unknown>;
  /** Why the inventory cannot be read again, after it was once. */
  fails?: string;
};

/** Has the page's calls answered as the scene's are, and gives what of it its component is given. */
export function open(fixture: Fixture) {
  const chat = fixture.conversations[0] as Conversation;
  const { connectionId = '', model } = chat.settings;
  const connection = fixture.fleet.connections.find((c) => c.id === connectionId);
  const account = fixture.fleet.accounts.find((a) => a.id === connection?.accountId);
  const listed = fixture.accounts.models[connectionId]?.find((m) => m.id === model);
  stand(fixture.answers, fixture.fails);
  return {
    chat,
    accountName: account?.name ?? 'Existing CLI login',
    computerName: fixture.fleet.computers[0].name,
    modelName: listed?.name ?? model,
    contextWindow: listed?.contextWindow,
  };
}
