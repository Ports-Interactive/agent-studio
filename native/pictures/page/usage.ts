// What 1.x's page works out of workspaces/usage.json for the components that show usage, as
// src/routes/+page.svelte does.
import { accountColorIndex } from '$lib/account-colors';
import type { PoolReading } from '$lib/account-balance';
import type { ChatSettings, Conversation, ProviderId } from '$lib/domain';
import type { Fleet } from '$lib/fleet';
import { accountKeys, estimateLimitUse } from '$lib/limit-use';
import { createReplyReader } from '$lib/limit-replies';
import { fallbackModels, type ModelInfo } from '$lib/models';
import { snapshotFor, usageKey, type UsageSnapshot } from '$lib/usage';
import saved from '../workspaces/usage.json';

/** When every scene of it takes place. */
export const NOW = Date.parse('2026-12-22T15:00:00.000Z');
Date.now = () => NOW;

type Accounts = {
  usage: Record<string, UsageSnapshot>;
  fails: Record<string, string>;
  waits: string[];
  models: Record<string, ModelInfo[]>;
};
export const workspace = saved as unknown as {
  fleet: Fleet;
  conversations: Conversation[];
  accounts: Accounts;
  accountColors: { accountId: string; color: string }[];
  preferences: { idleCompactTokens: number };
};
const { fleet, accounts } = workspace;
export const colors = accountColorIndex(workspace.accountColors as never);

export const connections = fleet.connections.map((connection) => connection.id);
export const accountOf = (connection: string) => {
  const { accountId } = fleet.connections.find((known) => known.id === connection)!;
  return fleet.accounts.find((account) => account.id === accountId)!;
};

const snapshots: Record<string, UsageSnapshot> = {};
for (const [connectionId, snapshot] of Object.entries(accounts.usage)) {
  const { provider } = accountOf(connectionId);
  snapshots[usageKey({ provider, model: '', connectionId })] = snapshot;
}
export const errorOf = (connection: string) => accounts.fails[connection] ?? '';
export const loadingOf = (connection: string) => accounts.waits.includes(connection);
export const readingOf = (settings: Pick<ChatSettings, 'provider' | 'model' | 'connectionId'>) =>
  snapshotFor(snapshots, settings);

export const modelOf = (settings: ChatSettings): ModelInfo => {
  const listed = accounts.models[settings.connectionId ?? ''] ?? fallbackModels[settings.provider];
  // One its catalog does not list has no window of its own.
  return listed.find((model) => model.id === settings.model) ?? listed[0];
};

/** An account as `usageReading` has it: every one can be read. */
export const poolReading = (connectionId: string): PoolReading & { provider: ProviderId } => {
  const { provider } = accountOf(connectionId);
  const snapshot = readingOf({ provider, model: '', connectionId });
  const failed = !!errorOf(connectionId);
  return {
    ...{ provider, connectionId, snapshot, failed },
    loading: loadingOf(connectionId) || (!snapshot && !failed),
  };
};

const reading = createReplyReader()(workspace.conversations);
let step = reading.next();
while (!step.done) step = reading.next();
export const records = step.value.flatMap((chat) => chat.records);
export const keys = accountKeys(fleet);
export const readings = Object.values(snapshots);
export const estimate = estimateLimitUse(
  records,
  keys,
  readings.map((snapshot) => ({
    ...{ connectionId: snapshot.connectionId, provider: snapshot.provider, snapshot },
  })),
  NOW / 1000,
);
