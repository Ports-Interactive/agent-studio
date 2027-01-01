import { z } from 'zod';
import { Channel, convertFileSrc, isTauri } from '@tauri-apps/api/core';
// Tauri's invoke, naming each call and remembering the calls the app has not answered yet.
import {
  answerBytes,
  callsUsePostMessage,
  invoke,
  type IpcFallback,
  type WindowStall,
} from './window-answers';
import type { WindowHealth } from './window-health';
import { createReplyFeeds, type Delivery, type FeedChannel } from './reply-feed';
import { mentionRequestSchema, mentionResultSchema, type MentionResult } from './mentions';
import { getVersion } from '@tauri-apps/api/app';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { listen } from '@tauri-apps/api/event';
import { version as packageVersion } from '../../package.json';

import { appUpdateStatusSchema, type AppUpdateStatus, type UpdateChannel } from './app-updates';
import { signInViewSchema, type SignInView } from './sign-in';
import { cliUpdatesSchema, type CliUpdates, type UpdatedCli } from './cli-updates';
import { windowBehaviorSchema, type WindowBehavior } from './window-behavior';
import { createDesktopNotificationTracker } from './desktop-notifications';
import {
  applyAppBadge,
  asksTheUser,
  closeNotifications,
  readSince,
  staleAlerts,
} from './notifications';
import { listedPendingCount } from './comparisons';
import {
  peerReplySchema,
  peerTurnSchema,
  reportTurnSchema,
  type PeerReply,
  type PeerTurn,
  type ReportTurn,
} from './peer-replies';
import { fallbackModels, type ModelCatalog } from './models';
import type { FolderEntry, FolderPlace } from './folders';
import { folderIconContext } from './folder-icons';
import type { InstalledFont } from './fonts';
import { draftImageHashes, type SavedDrafts } from './drafts';
import { RefusedImage, type DraftAnswer, type DraftStore, type SentDraft } from './draft-exchange';
import type { UsageSnapshot } from './usage';
import {
  AccountUpdateGate,
  accountUpdateSchema,
  accountActionSchema,
  type AccountUpdate,
  type AccountAction,
} from './live-usage';
import { retainRunEvent } from './activity';
import { resourceUsage, type ResourceUsage } from './resource-usage';
import {
  blobBase64,
  imageByteLength,
  imageHash,
  imageHashes,
  imageLists,
  inlineBytes,
  isInline,
  storedImage,
  type ChatImage,
  type DraftImage,
  type InlineImage,
  type StoredImage,
} from './images';
import {
  createFetchCache,
  keptModelViewsSchema,
  modelBytes,
  modelViewCount,
  modelViewsRenderer,
  modelViewsSchema,
  toolOutputImageSchema,
  toolOutputModelSchema,
  toolOutputSchema,
  tablePageSchema,
  documentTextSchema,
  toolOutputFileSchema,
  base64Bytes,
  type TablePage,
  type DocumentText,
  type ModelViews,
  type ToolOutput,
  type ToolOutputImage,
} from './tool-output';
import { renderModelViews, type ModelFormat } from './model-scene';
import { backgroundWorkEventSchema, type BackgroundWorkEvent } from './background-work';
import {
  pcRecords,
  pcSnapshotSchema,
  pcTurnRecords,
  type PcRecord,
  type PcSnapshot,
  type PcTurnRecord,
} from './pc-reservations';
import { answerSchema, type QuestionAnswer } from './questions';
import { elicitationInputSchema, type ElicitationInput } from './elicitations';
import { steeringMessageSchema, type SteeringMessage } from './steering';
import type { ConsoleShell } from './code-blocks';
import {
  screenDetailSchema,
  screenGroupSchema,
  screenGroupsSchema,
  screenJobSchema,
  screenOutcomeSchema,
  screenOutputSchema,
  screenServersSchema,
  screenSummarySchema,
  screenToolResultSchema,
  type ScreenCommand,
  type ScreenDetail,
  type ScreenGroup,
  type ScreenGroups,
  type ScreenJob,
  type ScreenOutcome,
  type ScreenOutput,
  type ScreenRequest,
  type ScreenServers,
  type ScreenSummary,
  type ScreenToolResult,
} from './screens';
import {
  heldSchema,
  madeWorktreeSchema,
  repositorySchema,
  switchedSchema,
  type ChangesHandling,
  type HeldWork,
  type MadeWorktree,
  type Repository,
  type RepositoryRequest,
  type Switched,
} from './chat-worktrees';
import { createContextCache, type ContextSnapshot, type NativeInstructions } from './context';
import {
  importedChatSchema,
  importSourceSchema,
  sourceChatsSchema,
  type ImportedChat,
  type ImportSource,
  type SourceChats,
} from './imports';
import { followOutput, livePartSchema, type LivePlace, type LiveText } from './live-output';
import { mcpActionSchema, type McpAction, type McpResult } from './mcp';
import { pluginActionSchema, type PluginAction, type PluginResult } from './plugins';
import {
  adoptBrowserStorage,
  browserScopeKey,
  browserSessionSignal,
  browserWorkspaceFromServer,
  clearBrowserWorkspace,
  discardOtherBrowserWorkspaces,
  keepDraftImage,
  pruneDraftImages,
  readBrowserIndex,
  readBrowserWorkspace,
  readDraftImage,
  saveBrowserWorkspace,
  type BrowserWorkspaceScope,
  type Unpublished,
} from './browser-workspace';
import { browserWorkspaceStore } from './browser-store';
import {
  executionHost,
  sharedContextChoice,
  type Fleet,
  type Installation,
  type WslDiscovery,
  type CliInstallation,
} from './fleet';
import {
  emptyShared,
  mergeShared,
  mergeSince,
  metaOf,
  onlyRepliesMoved,
  sameMeta,
  sameShared,
  sharedChatSchema,
  sharedMetaSchema,
  sharedOf,
  sharedSchema,
  sharedWorkspace,
  type MergeOptions,
  type SharedMeta,
  type SharedWorkspace,
  type Presence,
  type RelayJob,
} from './sync';
import {
  asHeld,
  chatsAnswerSchema,
  involvedChats,
  manifestSchema,
  mergeInvolved,
  metaAnswerSchema,
  nextBaselineChats,
  piecesAnswerSchema,
  shareBaseline,
  syncPlan,
  uploadBatches,
  type Manifest,
} from './incremental-sync';
import { holdsMessage } from './queue';
import type { ChangeSet } from './change-marks';
import { chatList, chatSize, joinBytes, jsonWith, keepChatBytes } from './chat-bytes';
import { detached, liveField } from './detached';
import {
  aheadArguments,
  chatChunks,
  fileMoved,
  readChats,
  sendAhead,
  type Opened,
} from './saved-parts';
import { sameData } from './json-equal';
import { markUndone, undoneMarksSchema, type UndoneMark } from './undone-edits';
import {
  aheadChanges,
  askArguments,
  changeChunks,
  changeSince,
  type ChatChange,
} from './chat-changes';
import {
  holdsWork,
  lightChat,
  messageIds,
  messagesById,
  restoreChat,
  workIds,
} from './light-chats';
import {
  MissingPiece,
  contents,
  eachMessage,
  messagesOf,
  namesOf,
  placesIn,
  wholeMessage,
  type NamingChat,
} from './pieces';
import { withSavedWork } from './kept-work';
import {
  begunReplySchema,
  createWithheld,
  queuedWaitsSchema,
  sendAnswerSchema,
  type BegunReply,
  type SendAnswer,
  type SendAsk,
  type WorkflowChats,
} from './app-sends';
import {
  chatSettingsSchema,
  initialWorkspace,
  providerIds,
  restoreWorkspace,
  unreachedError,
  type ProviderStatus,
  type ProviderId,
  type RunEvent,
  type RunRequest,
  type Workspace,
  type ChatSettings,
  type ChatLocation,
  type Conversation,
  type Message,
} from './domain';
import { sendDeviceSettingsWith } from './device-storage';

export const desktop = () => isTauri();
// The desktop app keeps this device's settings, which the page asks it to change
// (src-tauri/core/src/device_settings.rs).
sendDeviceSettingsWith((changes, copied) => invoke('change_device_settings', { changes, copied }));

/** The version this frontend was built from. */
export const buildVersion: string = packageVersion;
/** The running app's version: the desktop app's native version, or this build's in the Viewer. */
export async function appVersion(): Promise<string> {
  if (!desktop()) return buildVersion;
  try {
    const version: unknown = await getVersion();
    if (typeof version === 'string' && /^\d+\.\d+\.\d+\S*$/.test(version)) return version;
  } catch {
    // The desktop app bundles this frontend, so the build's version describes it too.
  }
  return buildVersion;
}

export async function desktopInstallerAvailable(): Promise<boolean> {
  const response = await fetch('/downloads/manifest.json', {
    credentials: 'omit',
    cache: 'no-store',
    signal: AbortSignal.timeout(10000),
  });
  if (!response.ok) throw new Error('Unable to check desktop downloads.');
  const value: unknown = await response.json();
  if (
    !value ||
    typeof value !== 'object' ||
    !('windows' in value) ||
    typeof value.windows !== 'boolean'
  )
    throw new Error('Unable to check desktop downloads.');
  return value.windows;
}
export { BrowserWorkspaceStorageError } from './browser-workspace';

export type DesktopNotificationSettings = {
  enabled: boolean;
  sound: boolean;
  lastError?: string;
  lastSent?: number;
};
export const desktopNotificationSettings = (): Promise<DesktopNotificationSettings> =>
  invoke('desktop_notification_settings');
export const setDesktopNotifications = (
  enabled: boolean,
  sound: boolean,
): Promise<DesktopNotificationSettings> => invoke('set_desktop_notifications', { enabled, sound });
export const testDesktopNotification = (): Promise<void> =>
  invoke('desktop_notification', { notice: { kind: 'test', tag: `test:${crypto.randomUUID()}` } });
export async function watchDesktopNotifications(
  open: (conversationId: string) => void,
): Promise<() => void> {
  if (!desktop()) return () => {};
  return listen<string>('studio-notification-open', ({ payload }) => open(payload));
}
export type { AppUpdateStatus, UpdateChannel } from './app-updates';
export const checkForAppUpdate = async (): Promise<AppUpdateStatus> =>
  appUpdateStatusSchema.parse(await invoke('check_app_update'));
/** Replaces this app with the downloaded update; the installer closes and reopens it. */
export const installAppUpdate = (): Promise<void> => invoke('install_app_update');
/** Chooses the releases this device installs; the new channel is checked at once. */
export const setAppUpdateChannel = async (channel: UpdateChannel): Promise<AppUpdateStatus> =>
  appUpdateStatusSchema.parse(await invoke('set_app_update_channel', { channel }));
export async function watchAppUpdates(
  onChange: (status: AppUpdateStatus) => void,
): Promise<() => void> {
  if (!desktop()) return () => {};
  let latest: AppUpdateStatus | undefined;
  let revision = 0;
  const apply = (value: unknown) => {
    const status = appUpdateStatusSchema.safeParse(value);
    if (!status.success) return;
    latest = status.data;
    onChange(status.data);
  };
  const refresh = async () => {
    const current = ++revision;
    try {
      const value = await invoke<unknown>('app_update_status');
      // A native event that arrived meanwhile is newer than this reading.
      if (current === revision) apply(value);
    } catch {
      // Update status is informational; chat and saving continue without it.
    }
  };
  const unlisten = await listen<unknown>('studio-app-update', ({ payload }) => {
    ++revision;
    apply(payload);
  });
  await refresh();
  // Running replies change without an update event; keep Restart to update accurate.
  const timer = setInterval(() => {
    if (latest?.phase === 'ready') void refresh();
  }, 5000);
  return () => {
    clearInterval(timer);
    unlisten();
  };
}
export type { CliUpdates, CliUpdateStatus } from './cli-updates';
/** Turns this computer's automatic updates of one CLI on or off. */
export const setCliAutoUpdate = async (
  provider: UpdatedCli,
  automatic: boolean,
): Promise<CliUpdates> =>
  cliUpdatesSchema.parse(await invoke('set_cli_auto_update', { provider, automatic }));
/** Checks every CLI installation on this computer for an update now. */
export const checkCliUpdates = async (): Promise<CliUpdates> =>
  cliUpdatesSchema.parse(await invoke('check_cli_updates'));
/**
 * Installs Claude Code or Codex inside one of this computer's WSL distributions with its
 * provider's own installer, and returns the version it installed.
 */
const createdWorktreesSchema = z.object({
  snapshot: z.string(),
  worktrees: z.array(z.object({ path: z.string(), branch: z.string() })),
});
/**
 * Has this computer make a git worktree for each run of a comparison in a project folder, from
 * one snapshot of the folder (src-tauri/core/src/worktrees.rs).
 */
export async function createComparisonWorktrees(
  environmentId: string,
  path: string,
  comparisonId: string,
  count: number,
) {
  if (!desktop()) throw new Error('Compare in a project folder from Agent Studio on its computer.');
  return createdWorktreesSchema.parse(
    await invoke('create_comparison_worktrees', { environmentId, path, comparisonId, count }),
  );
}
const changesSchema = z.array(z.object({ path: z.string(), status: z.string() }));
/** The files a comparison's run changed, and with `apply` those changes put into its folder. */
export async function comparisonChanges(comparisonId: string, run: number, apply: boolean) {
  if (!desktop()) throw new Error('Open this comparison on the computer that ran it.');
  return changesSchema.parse(await invoke('comparison_changes', { comparisonId, run, apply }));
}
/** Removes a comparison's worktrees and their branches, with the changes in them. */
export async function removeComparisonWorktrees(comparisonId: string) {
  if (!desktop()) throw new Error('Open this comparison on the computer that ran it.');
  await invoke('remove_comparison_worktrees', { comparisonId });
}
export async function installCli(provider: UpdatedCli, environmentId: string): Promise<string> {
  if (!desktop()) throw new Error('Install CLIs from Agent Studio on the computer that runs them.');
  return z.string().parse(await invoke('install_cli', { provider, environmentId }));
}
/**
 * Asks Windows once to let this computer's separate Claude accounts share settings.json and
 * CLAUDE.md with the Claude app (`linking.rs`). Agent Studio itself keeps running as the user.
 */
export async function shareClaudeFiles(): Promise<void> {
  if (!desktop())
    throw new Error('Allow this from Agent Studio on the computer of these accounts.');
  await invoke('share_claude_files');
}
export async function watchCliUpdates(
  onChange: (updates: CliUpdates) => void,
): Promise<() => void> {
  if (!desktop()) return () => {};
  let revision = 0;
  const apply = (value: unknown) => {
    const updates = cliUpdatesSchema.safeParse(value);
    if (updates.success) onChange(updates.data);
  };
  const unlisten = await listen<unknown>('studio-cli-update', ({ payload }) => {
    ++revision;
    apply(payload);
  });
  const current = ++revision;
  try {
    const value = await invoke<unknown>('cli_update_status');
    // A native event that arrived meanwhile is newer than this reading.
    if (current === revision) apply(value);
  } catch {
    // Update status is informational; chats keep using the installed CLI without it.
  }
  return unlisten;
}
export type { WindowBehavior } from './window-behavior';
/** Whether closing this computer's window keeps Agent Studio running in the tray. */
export const windowBehavior = async (): Promise<WindowBehavior> =>
  windowBehaviorSchema.parse(await invoke('window_behavior'));
/** Keeps Agent Studio running in the tray when its window closes, or quits on close. */
export const setCloseToTray = async (enabled: boolean): Promise<WindowBehavior> =>
  windowBehaviorSchema.parse(await invoke('set_close_to_tray', { enabled }));
/** Shows this computer's window as its page looks, and keeps that for the next time it opens. */
export const setWindowLook = async (look: {
  background: string;
  zoom: number;
  /** Null follows the system. */
  theme: 'dark' | 'light' | null;
}): Promise<void> => {
  await invoke('set_window_look', { look });
};
const installedFontsSchema = z.array(z.object({ family: z.string().min(1), mono: z.boolean() }));
/** The fonts installed on this computer, by family. */
export const installedFonts = async (): Promise<InstalledFont[]> =>
  installedFontsSchema.parse(await invoke('installed_fonts'));
// Shut down when chats finish (src/lib/shutdown-watch.ts, src-tauri/core/src/shutdown.rs).
const shutdownStatusSchema = z.object({ armed: z.boolean(), running: z.array(z.string()) });
export type ShutdownStatus = z.infer<typeof shutdownStatusSchema>;
/** Whether this computer turns off once its chats finish, and the chats whose replies it runs. */
export async function shutdownWatchStatus(): Promise<ShutdownStatus> {
  if (!desktop()) return { armed: false, running: [] };
  return shutdownStatusSchema.parse(await invoke('shutdown_watch'));
}
/** Turns the watch on or off; while it is on, the computer stays awake. */
export async function setShutdownWatch(armed: boolean): Promise<ShutdownStatus> {
  if (!desktop()) throw new Error('Only the desktop app turns its computer off.');
  return shutdownStatusSchema.parse(await invoke('set_shutdown_watch', { armed }));
}
/** Turns this computer off, unless a reply began on it meanwhile (`running`). */
export async function shutDownComputer(): Promise<'shuttingDown' | 'running'> {
  if (!desktop()) throw new Error('Only the desktop app turns its computer off.');
  return z.enum(['shuttingDown', 'running']).parse(await invoke('shut_down_computer'));
}
/** The desktop alert that the countdown began, for a reader in another app. */
export const notifyShutdownSoon = (): Promise<void> =>
  invoke('desktop_notification', {
    notice: { kind: 'shutdown', tag: `shutdown:${crypto.randomUUID()}` },
  });
// An alert waiting for its question asks for another look once the wait is over, taken at
// the workspace this window last saved.
let noticeWorkspace: Pick<Workspace, 'conversations'> | undefined;
let noticeTimer: ReturnType<typeof setTimeout> | undefined;
const desktopNotices = createDesktopNotificationTracker(Date.now, (delay) => {
  clearTimeout(noticeTimer);
  noticeTimer = setTimeout(() => {
    if (noticeWorkspace) notifyDesktop(noticeWorkspace);
  }, delay);
});
function notifyDesktop(workspace: Pick<Workspace, 'conversations'>) {
  // No one sits at a server's screen; its replies reach phones through the relay instead.
  if (serverHost()) return;
  noticeWorkspace = workspace;
  for (const notice of desktopNotices(workspace, monitored.keeps)) {
    // Consume all lifecycle events, including suppressed ones, so switching
    // chats later cannot replay an alert the reader already saw.
    const shown = foregroundConversation();
    if (
      notice.conversationId === shown ||
      (!!shown && !!notice.conversationId && shownTogether(shown).includes(notice.conversationId))
    )
      continue;
    // A workflow's chats end quietly, and the chats of its runs ask nothing of their own: the
    // workflow alerts for what matters (docs/promises/workflows.md).
    if (
      notice.conversationId &&
      (isolatedChats().has(notice.conversationId) ||
        (notice.kind !== 'attention' && quietChats().has(notice.conversationId)))
    )
      continue;
    // Notification/audio failure must never fail saving or interrupt a CLI run.
    // Native delivery retains an actionable error in Connections.
    void invoke('desktop_notification', { notice }).catch(() => {});
  }
}
let notificationConversationId: () => string | undefined = () => undefined;
// Chats read together with the one on screen, such as the runs of a comparison shown side by side,
// whose alerts the reader needs no more than its own.
let shownTogether: (id: string) => readonly string[] = () => [];
export function setShownTogether(chats: (id: string) => readonly string[]) {
  shownTogether = chats;
}
let notificationViewId = '';
let notificationViewRevision = 0;
/** This desktop app runs as a server, with no one at its window (`src-tauri/core/src/server.rs`). */
const serverHost = () => !!runtime?.installation.server;
function foregroundConversation(): string | undefined {
  // A server's window is never read: a chat it shows must not hold back or close phone alerts.
  if (serverHost()) return undefined;
  return typeof document !== 'undefined' &&
    document.visibilityState === 'visible' &&
    windowFocused()
    ? notificationConversationId()
    : undefined;
}
let shownConversation: string | null = null;
// Closes this browser's phone alerts that `stale` picks. Desktop alerts are native.
async function closeAlerts(stale: Parameters<typeof closeNotifications>[1]) {
  if (desktop() || !('serviceWorker' in navigator)) return;
  try {
    const registration = await navigator.serviceWorker.getRegistration('/');
    if (registration) await closeNotifications(registration, stale);
  } catch {
    // An alert left showing is harmless; reading the chat goes on.
  }
}
// A short, transient lease lets the relay suppress a push before it reaches a
// userVisibleOnly service worker. Each tab has its own revisioned identity.
export async function publishNotificationView(hidden = false): Promise<void> {
  const conversationId = hidden ? null : (foregroundConversation() ?? null);
  // The chat on screen is read here, so its alerts on this device are stale.
  if (conversationId !== shownConversation) {
    shownConversation = conversationId;
    if (conversationId)
      void closeAlerts(
        (alert) =>
          (alert.data as { conversationId?: unknown } | null)?.conversationId === conversationId,
      );
  }
  if (!relayConnected) return;
  notificationViewId ||= crypto.randomUUID();
  try {
    const result = await relayApi<{ close?: unknown } | undefined>('POST', 'v1/notification-view', {
      viewId: notificationViewId,
      revision: ++notificationViewRevision,
      conversationId,
    });
    // This device's alerts for chats read on another device since they arrived.
    const stale = staleAlerts(result?.close);
    if (stale.length) void closeAlerts((alert) => readSince(alert, stale));
  } catch {
    // Older/offline relays keep delivering normally; never block chat or saving.
  }
}
export function watchNotificationView(current: () => string | undefined): () => void {
  notificationConversationId = current;
  const refresh = () => {
    void publishNotificationView();
  };
  const hide = () => {
    void publishNotificationView(true);
  };
  window.addEventListener('focus', refresh);
  window.addEventListener('blur', hide);
  window.addEventListener('pagehide', hide);
  document.addEventListener('visibilitychange', refresh);
  const heartbeat = setInterval(refresh, 5000);
  const stopRelay = watchRelayConnection((ready) => {
    if (ready) refresh();
  });
  return () => {
    notificationConversationId = () => undefined;
    hide();
    stopRelay();
    clearInterval(heartbeat);
    window.removeEventListener('focus', refresh);
    window.removeEventListener('blur', hide);
    window.removeEventListener('pagehide', hide);
    document.removeEventListener('visibilitychange', refresh);
  };
}
/**
 * Tells the desktop app this window still calls it, whether it is shown, how it fares and the
 * chat it shows (watchdog.rs, window_health.rs).
 */
export async function windowHeartbeat(
  shown: boolean,
  health?: WindowHealth,
  chat?: string,
): Promise<void> {
  if (desktop()) await invoke('window_heartbeat', { visible: shown, health, chat });
}
/**
 * Lets this window save what it holds when the app is about to build it again
 * (window_recovery.rs): `save` saves, and names the chat the new window opens.
 */
export function onWindowReloading(save: () => Promise<string | undefined>): () => void {
  if (!desktop()) return () => {};
  let stopped = false;
  let stop: (() => void) | undefined;
  void listen<unknown>('studio-reloading', async () => {
    const chat = await save().catch(() => undefined);
    await invoke('window_reload_ready', { chat }).catch(() => {});
  }).then((unlisten) => {
    if (stopped) unlisten();
    else stop = unlisten;
  });
  return () => {
    stopped = true;
    stop?.();
  };
}
/** Keeps this window's record of a time the app did not answer it with the app's diagnostics. */
export async function recordWindowStall(stall: WindowStall): Promise<void> {
  if (desktop()) await invoke('record_window_stall', { stall });
}
/** Keeps the moment Tauri moved this window's calls to `postMessage` with the app's diagnostics. */
export async function recordIpcFallback(fallback: IpcFallback): Promise<void> {
  if (desktop()) await invoke('record_ipc_fallback', { fallback });
}
// The chats Monitors keep at work, here and on other computers, which have not finished though
// their replies ended (`MonitorWatch` in src/lib/monitor-watch.svelte.ts).
let monitored: {
  readonly chats: ReadonlySet<string>;
  keeps: (id: string) => boolean | undefined;
} = { chats: new Set(), keeps: () => false };
export function setMonitoredChats(watch: typeof monitored) {
  monitored = watch;
}
/**
 * Those chats changed. One they no longer keep at work has finished, which its alert says now, and
 * the relay hears at once which ones this computer's keep: before the reply that armed a Monitor
 * ends, which would otherwise alert a phone.
 */
export function noteMonitoredChats() {
  if (noticeWorkspace) notifyDesktop(noticeWorkspace);
  tellMonitoring();
}
// This computer's, as its last heartbeat named them. An app that answers the other devices knows
// those its Monitors keep at work, and hears from this window which wait for chats they started.
let monitoringTold = '';
const monitoringHere = () =>
  (desktop() && (answersHere() ? runtime?.awaiting?.() : runtime?.monitoring?.())) || [];
function tellMonitoring() {
  if (!desktop() || !relayConnected || !runtime) return;
  if (monitoringHere().join() === monitoringTold) return;
  // A heartbeat already under way may have read them before they changed.
  if (heartbeating) void heartbeating.then(tellMonitoring);
  else beat();
}
let badgeQueue = Promise.resolve();
let lastBadgeCount: number | undefined;
// The chats the chat lists leave out, a workflow's, which the app's icon leaves out of its count as
// the sidebar does (docs/promises/workflows.md).
let unlistedChats: () => ReadonlySet<string> = () => new Set();
export function setUnlistedChats(chats: () => ReadonlySet<string>) {
  unlistedChats = chats;
}
/** The pending count the app's icon shows: the sidebar's (`listedPendingCount`). */
const iconCount = (workspace: Pick<Workspace, 'conversations' | 'comparisons'>) =>
  listedPendingCount(
    workspace.conversations,
    workspace.comparisons,
    unlistedChats(),
    undefined,
    monitored.chats,
  );
/** Shows the sidebar's pending count on the app's icon as it changes, as between saves. */
export function showPendingCount(count: number) {
  updatePendingBadge(count);
}
function updatePendingBadge(count: number) {
  if (serverHost()) return;
  // Serialize writes so an older count cannot land after a newer checkpoint.
  badgeQueue = badgeQueue
    .catch(() => {})
    .then(async () => {
      // A background service worker can also change a PWA's badge. Reapply the
      // current workspace count when it syncs, even if this page's value is unchanged.
      if (desktop() && lastBadgeCount === count) return;
      if (desktop()) await invoke('set_pending_chat_badge', { count });
      else await applyAppBadge(navigator, count);
      lastBadgeCount = count;
    });
  // Badge failures are independent of workspace persistence and agent execution.
  void badgeQueue.catch(() => {});
}

/**
 * The sandboxed renderer: offline (`frame`) for visualizations and screens, and with pinned
 * CDNs and Google Fonts (`page`) for artifact pages.
 */
export async function artifactPreviewUrl(kind: 'frame' | 'page' = 'frame'): Promise<string> {
  if (!desktop()) return kind === 'page' ? '/artifact-page' : '/artifact-preview';
  const { convertFileSrc } = await import('@tauri-apps/api/core');
  return convertFileSrc(kind === 'page' ? 'page' : '', 'studio-artifact');
}

export async function downloadArtifact(source: string, filename: string, language: 'html' | 'svg') {
  if (desktop()) return await invoke<string>('save_artifact', { source, filename, language });
  const url = URL.createObjectURL(
    new Blob([source], { type: language === 'svg' ? 'image/svg+xml' : 'text/html' }),
  );
  const link = document.createElement('a');
  link.href = url;
  link.download = filename;
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 10000);
}

export type WindowAction = 'minimize' | 'toggleMaximize' | 'close';

export async function controlWindow(action: WindowAction): Promise<void> {
  if (!desktop()) return;
  await getCurrentWindow()[action]();
}

export async function watchWindowMaximized(
  onChange: (maximized: boolean) => void,
  onError: (error: unknown) => void,
): Promise<() => void> {
  if (!desktop()) return () => {};
  const appWindow = getCurrentWindow();
  let disposed = false;
  let revision = 0;
  const refresh = async () => {
    const current = ++revision;
    try {
      const maximized = await appWindow.isMaximized();
      if (!disposed && current === revision) onChange(maximized);
    } catch (error) {
      if (!disposed && current === revision) onError(error);
    }
  };
  const unlisten = await appWindow.onResized(refresh);
  await refresh();
  return () => {
    disposed = true;
    unlisten();
  };
}

type RuntimeContext = {
  installation: Installation;
  /** A copy of the whole workspace, which is slow for a large one. */
  workspace: () => Workspace;
  /**
   * The replicated part of the workspace alone. Validating the live data already detaches it,
   * so this costs about half of a whole-workspace copy followed by the same validation.
   */
  shared: () => SharedWorkspace;
  /** The replicated form of one conversation, or undefined when this device no longer holds it. */
  chat: (id: string) => Conversation | undefined;
  /** Every conversation id this device holds, in its own order. */
  chatIds: () => string[];
  /** The replicated fields other than the conversations, which move together. */
  meta: () => SharedMeta;
  /**
   * Takes what changed here since the last call, so a sync publishes it while changes made during
   * it wait for the next one: the conversations (all of them when undefined) and the settings.
   */
  takeUnsynced: () => ChangeSet;
  /** Returns them unpublished, so the next sync tries again. */
  restoreUnsynced: (changes: ChangeSet) => void;
  /**
   * The sync that took changes ended, having published them or handed them back. Called after
   * each one, so what counts as changed here (`pendingChanges`) leaves out what it published.
   */
  settleUnsynced?: () => void;
  /**
   * What changed here that the relay may not hold yet: the conversations, `undefined` while that
   * is not known, and whether the replicated settings changed.
   */
  pendingChanges?: () => { chats: Set<string> | undefined; meta: boolean };
  /**
   * Writes every unsaved change to this device's storage. A sync checkpoint must never hold data
   * the saved workspace lacks: after a crash, the older saved copy would win the next merge.
   */
  flush?: () => Promise<void>;
  /**
   * Applies conversations and replicated settings that arrived for part of the workspace. A light
   * connection also hands over the whole copies it read, such as the open chat's, to show.
   */
  applyChats: (
    upsert: Conversation[],
    remove: string[],
    meta?: SharedMeta,
    wholes?: Map<string, Conversation>,
  ) => Promise<void>;
  /** The conversation shown, which a light connection reads whole. */
  openChat?: () => string | undefined;
  /**
   * Whether this window left a message's recorded work to this computer's files, which keep it
   * (`storeKeepsWork`). A copy of a conversation holds such a message light.
   */
  kept?: (messageId: string) => boolean;
  /** Whether this window holds the conversation whole now, as one it shows or one at work. */
  wholeHere?: (chatId: string) => boolean;
  /** A copy of the computer and account registry alone, for routing and ownership checks. */
  fleet: () => Fleet;
  /**
   * Counts changes made on this device to the shared workspace, excluding what `apply`
   * receives from the relay. Without it, every poll syncs the whole workspace.
   */
  revision?: () => number;
  statuses: () => Record<string, ProviderStatus>;
  localRuns: () => string[];
  /**
   * The chats that have not finished though their reply ended, which this computer's heartbeat
   * names: those its Monitors keep at work, and those of `awaiting`.
   */
  monitoring?: () => string[];
  /** The chats that go on once chats their agents started have ended (src/lib/chat-calls.ts). */
  awaiting?: () => string[];
  apply: (value: SharedWorkspace) => Promise<void>;
  /**
   * Replaces the Viewer's workspace. `unpublished` names what it changed and had not published,
   * saved with its copy; without it, every conversation counts as changed. `unsaved` names the
   * conversations its saved copy does not hold as they are now, when that copy was read; without
   * it, every conversation is saved again.
   */
  replaceBrowserWorkspace?: (
    value: Workspace,
    reason?: string,
    preserveInitialNotification?: boolean,
    unpublished?: Unpublished,
    unsaved?: string[],
  ) => Promise<void>;
  checkpointRun: (
    request: RunRequest,
    event?: RunEvent,
    status?: 'complete' | 'cancelled' | 'error',
    error?: string,
  ) => Promise<void>;
  /**
   * Follows a reply this computer runs for another device whose request the relay no longer
   * holds, after this window reloaded: it ends here, like a reply of this window's own.
   */
  followReply?: (runId: string) => void;
  /**
   * Takes in what this computer's app synced: the chats it saved and removed, and the settings
   * when `meta` (`appSyncsChats`). Resolves once the window took what it could; a chat it holds
   * changes of that it has not saved waits for its next change, which the app merges.
   */
  adoptSynced?: (chats: string[], removed: string[], meta: boolean) => Promise<void>;
};
type RelayState = { instanceId: string; revision: number; workspace: SharedWorkspace };
// Whether this computer's app syncs the chats with the relay itself (src-tauri/core/src/relay_sync.rs,
// docs/decisions/one-core.md), as it says by answering `relay_sync`. The window then only takes in
// what the app's sync saved (`adoptSynced`); a change it asks for meanwhile is merged there with the
// sync's. An app that does not answer, as the browser tests' mocks, and a relay without
// per-conversation revisions leave the sync to this file, as the Viewer's is.
let appSyncs = false;
/** Whether this computer's app syncs the chats with the relay, rather than this window. */
export const appSyncsChats = () => appSyncs;
const appOutcomeSchema = z.object({
  left: z.number().int().nonnegative(),
  notice: z.string(),
  changed: z.array(z.string()),
  removed: z.array(z.string()),
  meta: z.boolean(),
  probe: z.unknown().optional(),
  whole: z.boolean(),
});
type AppOutcome = z.infer<typeof appOutcomeSchema>;
/** One poll by this computer's app, or nothing when the app leaves the sync to this window. */
async function appPoll(urgent: boolean): Promise<AppOutcome | undefined> {
  const read = appOutcomeSchema.safeParse(await invoke<unknown>('relay_sync', { urgent }));
  if (!read.success || read.data.whole) return undefined;
  // The relay's revision answer, which names the stores of workflows and drafts.
  if (read.data.probe) noteImageStore({ status: 200, body: read.data.probe });
  syncLeft = read.data.left;
  syncNotice = read.data.notice;
  return read.data;
}
// The copies of chats this window took from the app's sync since its last change, by the file
// each was read from, and the settings, by the number of their reading: its next change names them,
// and builds on them (src-tauri/core/src/relay_sync/window.rs).
let adoptedChats = new Map<string, string | null>();
let adoptedMeta: number | undefined;
/** This window took the app's copy of a chat, read from `file`, or took it as gone. */
export function noteAdopted(id: string, file: string | null) {
  adoptedChats.set(id, file);
}
/** This window took the app's copy of the replicated settings, of the reading `read`. */
export function noteAdoptedMeta(read: number | undefined) {
  adoptedMeta = read;
}
function takeAdopted() {
  const taken = {
    adopted: [...adoptedChats].map(([id, file]) => ({ id, file })),
    adoptedMeta,
  };
  adoptedChats = new Map();
  adoptedMeta = undefined;
  return taken;
}
function restoreAdopted(taken: ReturnType<typeof takeAdopted>) {
  for (const { id, file } of taken.adopted) if (!adoptedChats.has(id)) adoptedChats.set(id, file);
  adoptedMeta ??= taken.adoptedMeta;
}
const adoptedAnswerSchema = z.object({
  chats: z.array(
    z.object({
      id: z.string(),
      file: z.string().nullable(),
      chat: z.unknown(),
      kept: z.array(z.string()).optional(),
    }),
  ),
  index: z.record(z.string(), z.unknown()).optional(),
  read: z.number().optional(),
});
/**
 * The app's copies of chats its sync saved, for this window to take: `whole` and `light` as the
 * window holds them, the latter without their replies' work, whose ids `kept` names; one that
 * is not saved comes as `null`. With `meta`, the workspace without its conversations too, and the
 * number of that reading, by which the window tells that it took it (`noteAdoptedMeta`).
 */
export async function readAdopted(whole: string[], light: string[], meta: boolean) {
  const answer = adoptedAnswerSchema.parse(
    JSON.parse(decoder.decode(answerBytes(await invoke('adopt_chats', { whole, light, meta })))),
  );
  return {
    chats: answer.chats.map((item) => ({
      id: item.id,
      file: item.file,
      chat: item.chat === null ? null : sharedChatSchema.parse(item.chat),
      kept: item.kept ?? [],
    })),
    meta: answer.index ? sharedMetaSchema.parse(answer.index) : undefined,
    read: answer.read,
  };
}
/** Hears what the app's sync saved, for this window to take. */
export function watchAppSync(
  listener: (chats: string[], removed: string[], meta: boolean) => void,
): () => void {
  if (!desktop()) return () => {};
  let stopped = false;
  let stop: (() => void) | undefined;
  const told = z.object({
    chats: z.array(z.string()),
    removed: z.array(z.string()),
    meta: z.boolean(),
  });
  void listen<unknown>('studio-sync', ({ payload }) => {
    const read = told.safeParse(payload);
    if (read.success && !stopped) listener(read.data.chats, read.data.removed, read.data.meta);
  }).then((unlisten) => {
    if (stopped) unlisten();
    else stop = unlisten;
  });
  return () => {
    stopped = true;
    stop?.();
  };
}
let runtime: RuntimeContext | undefined;
let relayUrl = '';
let relayInstance = '';
let baseline = emptyShared();
// The relay revision `baseline` came from, and the local revision whose data it matched when
// a poll left both sides equal. Later polls then only ask whether the relay moved.
let baselineRevision: number | undefined;
let settledRevision: number | undefined;
// The relay's revision for each conversation and for the rest of the workspace at the baseline,
// and whether this relay answers the incremental routes. Without them, polls take the whole-state
// path below.
let baselineChats: Record<string, number> = {};
let baselineMetaRevision = 0;
// Whether those are the relay's own revisions at `baselineRevision`, so a poll that finds the
// relay still there knows its manifest without asking for it.
let baselineManifest = false;
let manifestEndpoint = true;
// How many conversations the last poll left for the next, those the polls have read since one
// first did, and those the last one could not send for their images.
let syncLeft = 0;
const caughtUp = new Set<string>();
let heldChats = new Set<string>();
// Whether this computer has yet to compare everything it holds with a relay it has no baseline of.
let firstLook = false;
/** How many conversations the sync under way has yet to look at. */
export const relaySyncLeft = () => syncLeft;
function leaveForNextPoll(count: number) {
  syncLeft = count;
  if (!count) caughtUp.clear();
  keepChatBytes(!count);
}
// Whether the relay reads and keeps chats light (src/lib/light-chats.ts), as its revision answer
// says, and whether this connection holds them so: the Viewer does from its first read on, since
// a phone cannot hold every reply's recorded work. A light connection never syncs with a relay
// that stops keeping that work, which would store its light chats as they are.
let relayLight = false;
let lightSession = false;
// Whether the relay also keeps the source of the pages replies showed out of light chats and puts
// it back into uploads, and whether this connection holds chats without it
// (src/lib/light-chats.ts).
let relayPages = false;
let lightPages = false;
// Whether the relay keeps what replies recorded and the pages they showed as pieces, which a chat can name
// (src/lib/pieces.ts), and those of the chat this page shows, by their hashes: so a step of its reply loads
// what came with it, and not all of the chat again, as 4 MB every eight seconds were (2027-01-01).
let relayPieces = false;
let shownPieces: { chat?: string; held: Map<string, unknown> } = { held: new Map() };
// The chat that was last read and lacked some of its pieces, and which: the relay lost them, and is asked for
// those alone until it has them again.
let brokenChat: { id: string; title: string; lacks: string[] } | undefined;
const lightRelayGone = 'The relay no longer keeps chats light. Reload this page to continue.';
// The messages the relay holds, those of the baseline. A light connection leaves their recorded
// work out of what it syncs and stores, as the relay keeps it; a message only this device holds,
// such as a new fork's, goes out whole.
let relayHeld = new Set<string>();
const noteBaseline = () => {
  relayHeld = lightSession ? messageIds(baseline.conversations) : new Set();
};
/** A conversation as this device syncs and stores it. */
function syncedChat(conversation: Conversation): Conversation {
  return lightSession
    ? lightChat(conversation, (m) => !relayHeld.has(m.id), lightPages)
    : conversation;
}
/** What this device changed and has not published, as the Viewer saves it, while that is known. */
function unpublishedHere(): Unpublished | undefined {
  const pending = runtime?.pendingChanges?.();
  return pending?.chats ? { chats: [...pending.chats], meta: pending.meta } : undefined;
}
/** Whether this Viewer holds chats light, and reads a chat whole to show it. */
export const holdsLightChats = () => lightSession;
/** Whether this Viewer also holds chats without the source of their pages, as it reads them. */
export const holdsLightPages = () => lightPages;
/** Whether the relay holds this message, so this device may leave its recorded work out. */
export const relayHolds = (messageId: string) => relayHeld.has(messageId);
// Whether this window holds its conversations light, as the Viewer does, with this computer's app
// keeping the work of every reply in the conversation's file (src-tauri/core/src/light.rs). Almost all
// of a workspace is that work, 851 of 878 MB on 2026-12-07, in chats nobody has open, and the
// window held all of it several times over (docs/standards/performance.md). Decided as the workspace
// is read: an app that reads conversations light, and a workspace it can take apart. The window
// then holds whole only the conversations it shows and those replying; a sync reads the ones it
// looks at whole from the files, and a save names the messages whose work the files keep.
let storeLight = false;
/** Whether this computer's files keep the recorded work this window leaves out of its chats. */
export const storeKeepsWork = () => storeLight;
// Whether the baseline in memory is what the saved checkpoint holds, with `checkpointWholes`
// over it, so this computer's files can tell what changed here since (`unsynced_chats`).
let baselineSaved = false;
// Where the baseline in memory is light: the whole copies of its conversations that changed
// since the checkpoint was last written, which the next write sends.
const checkpointWholes = new Map<string, Conversation>();
// The conversations a sync merged and handed to the window, whole, until a save wrote them: the
// window takes each in light, and the save that follows gives it the work from here.
const arrived = new Map<string, Conversation>();
const savedWorkGone = 'The saved work of a chat could not be read, so its sync waits.';
const checkpointLost = 'The sync checkpoint is being rebuilt.';
const decoder = new TextDecoder();
/** The JSON list this computer's app answers a read of saved conversations by id with. */
async function storedList(command: string, ids: string[]): Promise<unknown[]> {
  const list: unknown = JSON.parse(decoder.decode(answerBytes(await invoke(command, { ids }))));
  if (!Array.isArray(list) || list.length !== ids.length)
    throw new Error('The app answered without the conversations asked for.');
  return list;
}
/**
 * These conversations whole, as this computer's app saved them or as its sync checkpoint holds
 * them, each handed to `each` as it is read, a few at a time. One that is not there is left out.
 * `checked` validates each, which a sync compares with what the relay sent.
 */
async function readStored(
  command: 'read_saved_chats' | 'read_checkpoint_chats',
  ids: string[],
  each: (conversation: Conversation) => void,
  checked = true,
) {
  for (let at = 0; at < ids.length; at += 8)
    for (const chat of await storedList(command, ids.slice(at, at + 8)))
      if (chat) each(checked ? sharedChatSchema.parse(chat) : (chat as Conversation));
}
/** The ids of the messages of a copy whose work this window left to the files. */
function keptIn(conversation: Conversation): string[] {
  const kept = runtime?.kept;
  if (!storeLight || !kept) return [];
  const ids: string[] = [];
  for (const message of conversation.messages) if (kept(message.id)) ids.push(message.id);
  for (const message of conversation.rewind?.removed ?? [])
    if (kept(message.id)) ids.push(message.id);
  return ids;
}
/**
 * The conversations this window holds, whole, as a sync reads them: `read` has each as the window
 * holds it, and `whole` each with the work the files keep for it. A conversation whose saved work
 * is gone is refused, since a sync must never publish it without.
 */
async function wholeLocal(ids: Iterable<string>) {
  const whole = new Map<string, Conversation>();
  const read = new Map<string, Conversation>();
  const partial = new Map<string, string[]>();
  for (const id of ids) {
    const copy = runtime!.chat(id);
    if (!copy) continue;
    read.set(id, copy);
    // Told now, with the copy: the window can read the conversation whole meanwhile.
    const kept = keptIn(copy);
    if (kept.length) partial.set(id, kept);
    else whole.set(id, copy);
  }
  const saved = new Map<string, Conversation>();
  // What a sync brought and no save wrote yet holds every message's work, before the file does.
  for (const [id, kept] of partial) {
    const came = arrived.get(id);
    const held = came && messagesById([came]);
    if (came && kept.every((message) => held!.has(message))) saved.set(id, came);
  }
  await readStored(
    'read_saved_chats',
    [...partial.keys()].filter((id) => !saved.has(id)),
    (c) => saved.set(c.id, c),
  );
  for (const [id, kept] of partial) {
    const found = saved.get(id);
    const held = found ? messagesById([found]) : undefined;
    if (kept.some((message) => !held?.has(message))) throw new Error(savedWorkGone);
    whole.set(id, withSavedWork(read.get(id)!, kept, found));
  }
  return { whole, read };
}
/**
 * The baseline's copies of these conversations, whole, of those it holds. A baseline the
 * checkpoint's files no longer complete is given up: merged without it, a conversation both
 * sides hold would pass for one each of them added.
 */
async function wholeBase(ids: Iterable<string>): Promise<Map<string, Conversation>> {
  const held = new Set(baseline.conversations.map((c) => c.id));
  const found = new Map<string, Conversation>();
  const wanted: string[] = [];
  for (const id of ids) {
    if (!held.has(id)) continue;
    const pending = checkpointWholes.get(id);
    if (pending) found.set(id, pending);
    else wanted.push(id);
  }
  const generation = relayGeneration;
  await readStored('read_checkpoint_chats', wanted, (c) => found.set(c.id, c));
  if (generation === relayGeneration && wanted.some((id) => !found.has(id))) throw loseCheckpoint();
  return found;
}
/**
 * The checkpoint's files no longer complete what this window holds of the baseline, so the next
 * sync starts from none: it reads every conversation from the relay and compares them all.
 */
function loseCheckpoint(): Error {
  resetBaseline(emptyShared());
  runtime?.restoreUnsynced({ chats: undefined, meta: true });
  return new Error(checkpointLost);
}
/** A baseline as a window that holds its conversations light keeps it. */
const lightBaseline = (conversations: Conversation[]) =>
  conversations.map((conversation) => lightChat(conversation));
const checkpointRevisionsSchema = z.object({
  revision: z.number().int().nonnegative(),
  chats: z.record(z.string(), z.number().int().nonnegative()),
  metaRevision: z.number().int().nonnegative(),
});
export type CheckpointRevisions = z.infer<typeof checkpointRevisionsSchema>;
/** A checkpoint written before these revisions existed resumes with a whole sync instead. */
const checkpointRevisions = (value: unknown): CheckpointRevisions | undefined =>
  checkpointRevisionsSchema.safeParse(value).data;
// The relay revision the saved checkpoint holds, so an unchanged poll skips rewriting it without
// serializing it to compare, and when it was written. Writing it serializes the whole baseline,
// and only the next start of the app reads it, so while anything changes, on this device or on
// another one it follows, it is rewritten at most once per interval; an older checkpoint merges
// conservatively. The baseline is always the relay's own state at that revision.
let checkpointRevision: number | undefined;
let checkpointSavedAt = 0;
const CHECKPOINT_INTERVAL = 60_000;
// How long after a start the Viewer writes back a checkpoint it read lighter than it is saved.
const LIGHTEN_CHECKPOINT_AFTER = 15_000;
// The conversations of the baseline that changed since the checkpoint was last written. A write
// sends those, with the order of them all, and this computer's app keeps the others as they are
// saved (src-tauri/core/src/sync_state.rs): the checkpoint holds every conversation, and sending all
// 86 MB of it blocked the page for half a second or more once a minute while a reply ran
// (docs/standards/performance.md). `undefined` when the others are not known to be saved, so the
// next write sends everything.
let checkpointStale: Set<string> | undefined;
const needsWholeCheckpoint = 'The whole sync checkpoint is needed to save this change.';
// Relays before v1/state/revision answer it with 404; they get the full state each poll.
let revisionEndpoint = true;
// How much one upload carries before the rest goes in the next, in bytes of JSON; a
// conversation larger than that goes in one of its own. Relays before 2026-10-10 refuse uploads
// over 64 MB, with 413.
const uploadBudget = 48_000_000;
// A conversation goes to the relay whole, and a long one takes seconds to upload and for the
// relay to store. Published again with every poll while its reply ran, a 9.8 MB chat kept the
// link and the relay busy with it alone, 118 MB in half a minute (docs/standards/performance.md).
// So each conversation waits its turn, by this page's clock: its uploads take at most a third of
// the time (the next comes `publishShare` times as long after one as that one took) and average at
// most `publishRate` bytes a second, and a poll within `turnSlack` of a turn takes it. A chat
// under a megabyte or so still goes out with every poll, and a change the reader waits for (a
// reply's end, a question) goes out at once (`urgent`). Nothing is left out: what waits is
// published with the conversation's next turn.
const publishTurns = new Map<string, number>();
const publishedAt = new Map<string, number>();
const publishShare = 2;
const publishRate = 512_000;
const turnSlack = 1_000;
// How often a conversation is published when only a running call's elapsed time moved on.
const quietInterval = 15_000;
const tooLarge = 'This workspace change is too large to sync.';
// A problem the last sync met that did not stop it, such as images the relay does not have yet.
let syncNotice = '';
/** What the last sync could not do while still syncing everything else, or an empty string. */
export const relaySyncNotice = () => syncNotice;
const relayReplaced =
  'Relay data was replaced. Restore the original relay data, or use a separate installation for a new private workspace.';
let relayBusy = false;
let relayConnected = false;
let relayGeneration = 0;
let browserSessionCheckedAt = 0;
let browserWorkspaceId = '';
let browserScope: BrowserWorkspaceScope | undefined;
let browserSessionBlocked = false;
const relayConnectionListeners = new Set<(ready: boolean) => void>();
const remoteRuns = new Map<string, boolean>();
const workerRuns = new Map<string, RelayJob>();
// The runs this computer's CLIs are answering for this window, those of replies a queued message
// took over included, until each ends.
const ownRuns = new Set<string>();
// The replies this window follows through the app's channels, each followed again from the newest
// event it holds when the reply is ahead and nothing arrives (src/lib/reply-feed.ts).
const replyFeeds = createReplyFeeds({
  channel: (): FeedChannel => new Channel<Delivery>(),
  release: (channel) =>
    (
      globalThis as { __TAURI_INTERNALS__?: { unregisterCallback?: (id: number) => void } }
    ).__TAURI_INTERNALS__?.unregisterCallback?.(channel.id),
  follow: (runId, after, channel) => invoke('follow_run', { runId, after, onEvent: channel }),
  heads: async () => new Map((await liveRuns()).map((run) => [run.runId, run.seq ?? 0])),
  report: (trouble) => void invoke('record_reply_feed', { trouble }).catch(() => {}),
});
// Replies another device asked for that ran on while this window reloaded, until the relay answers
// and their requests go on publishing them (`resumeJob`).
const jobsToResume = new Set<string>();
// Whether this computer's app tells the other devices that it is online and does what they ask of
// it itself, as it says by answering `app_answers_devices` (src-tauri/core/src/devices.rs,
// docs/decisions/one-core.md): the window then sends no heartbeat and takes no work, and hears from
// the app how the relay knows the devices and what is under way here for them. It does so where it
// syncs the chats too; an app that does not know the question, as the browser tests' mocks, and one
// whose relay the window syncs with leave both to the window.
let appAnswers = false;
/** Whether this computer's app answers the other devices, rather than this window. */
export const appAnswersDevices = () => appAnswers;
/** Asks this computer's app whether it answers the other devices. */
export async function askAnswersDevices(): Promise<boolean> {
  appAnswers = false;
  if (!desktop()) return false;
  appAnswers = await invoke<unknown>('app_answers_devices').then(
    (answer) => answer === true,
    () => false,
  );
  return appAnswers;
}
const deviceWorkSchema = z.object({
  id: z.string(),
  method: z.string(),
  // The chat whose reply it runs.
  conversationId: z.string().optional(),
  // Whether it keeps this computer from leaving the relay.
  holds: z.boolean(),
});
// What the app had under way for other devices as it was last heard.
let appWork: z.infer<typeof deviceWorkSchema>[] = [];
/** Whether this computer is running work another device asked of it. */
export const workingForOthers = () => workerRuns.size > 0 || appWork.length > 0;
/** The chats whose replies this computer runs for other devices, until each is published. */
export const chatsRunningForOthers = (): string[] => [
  ...[...workerRuns.values()].flatMap((job) => {
    const id = job.method === 'run' ? (job.args.request as RunRequest)?.conversationId : undefined;
    return typeof id === 'string' ? [id] : [];
  }),
  ...appWork.flatMap((work) => work.conversationId ?? []),
];
// Optional reads never keep this device from disconnecting; late results are discarded.
function workspaceNoticeRead(method: RelayJob['method'], args: Record<string, unknown>) {
  return (
    method === 'liveOutput' ||
    method === 'toolOutput' ||
    method === 'toolOutputImage' ||
    method === 'toolOutputModel' ||
    method === 'toolOutputModelViews' ||
    method === 'toolOutputTable' ||
    method === 'toolOutputDocument' ||
    method === 'toolOutputFile' ||
    // A screen's request ends with its page; a disconnect drops its answer.
    method === 'screens' ||
    (method === 'repository' && (args.request as RepositoryRequest)?.op === 'branches') ||
    // A sign-in waits on its computer until it ends there, however this device leaves it.
    method === 'signIn' ||
    method === 'signInCode' ||
    (method === 'account' && (args.input as AccountAction)?.action === 'workspaceMessages')
  );
}
async function hasBlockingRemoteWork() {
  if (
    [...remoteRuns.values()].some(Boolean) ||
    [...workerRuns.values()].some((job) => !workspaceNoticeRead(job.method, job.args))
  )
    return true;
  if (!appAnswers) return false;
  appWork = z.array(deviceWorkSchema).parse(await invoke<unknown>('work_for_devices'));
  return appWork.some((work) => work.holds);
}
export function configureRuntime(context: RuntimeContext) {
  runtime = context;
  void startAccountUpdates();
}
/**
 * A new or restored relay connection starts from its checkpoint. With the revisions that
 * checkpoint was written at, the polls read what moved since; without them, as when a computer
 * syncs for the first time, they read every conversation once.
 */
function resetBaseline(
  next: SharedWorkspace,
  revisions?: CheckpointRevisions,
  // Whether `next` is what this computer's checkpoint file holds.
  saved = false,
) {
  baseline = next;
  noteBaseline();
  baselineSaved = saved;
  checkpointWholes.clear();
  baselineRevision = revisions?.revision;
  settledRevision = undefined;
  checkpointRevision = revisions?.revision;
  checkpointSavedAt = 0;
  checkpointStale = saved ? new Set() : undefined;
  publishTurns.clear();
  publishedAt.clear();
  leaveForNextPoll(0);
  heldChats.clear();
  sentUploads = [];
  firstLook = !revisions && desktop();
  revisionEndpoint = true;
  baselineChats = revisions?.chats ?? Object.fromEntries(next.conversations.map((c) => [c.id, -1]));
  baselineMetaRevision = revisions?.metaRevision ?? 0;
  // Revisions that do not name exactly the baseline's conversations came from a checkpoint
  // written without the relay's own; the first poll then asks for the manifest.
  const named = Object.keys(baselineChats);
  syncNotice = '';
  baselineManifest =
    !!revisions &&
    named.length === next.conversations.length &&
    next.conversations.every((c) => c.id in baselineChats);
  manifestEndpoint = true;
}
const accountUpdateGate = new AccountUpdateGate();
const localAccountUpdates = new Map<string, AccountUpdate>();
const accountUpdateListeners = new Set<(update: AccountUpdate, accountChanged: boolean) => void>();
const usageRefreshListeners = new Set<(connectionId: string) => void>();
const resetAttempts = new Map<string, string>();
export const watchUsageRefresh = (listener: (connectionId: string) => void) => {
  usageRefreshListeners.add(listener);
  return () => {
    usageRefreshListeners.delete(listener);
  };
};
export const requestUsageRefresh = (connectionId: string) => {
  for (const listener of usageRefreshListeners) listener(connectionId);
};
const resetScope = (connectionId: string) => `${workspaceStorageScope()}:${connectionId}`;
export const hasPendingReset = (connectionId: string) =>
  resetAttempts.has(resetScope(connectionId));
export async function redeemResetCredit(connectionId: string) {
  const scope = resetScope(connectionId);
  const key = resetAttempts.get(scope) ?? crypto.randomUUID();
  resetAttempts.set(scope, key);
  const result = (await manageAccount(connectionId, {
    action: 'consumeResetCredit',
    idempotencyKey: key,
    confirmed: true,
  })) as { outcome?: string };
  if (!['reset', 'alreadyRedeemed', 'nothingToReset', 'noCredit'].includes(result?.outcome ?? ''))
    throw new Error('Reset outcome is unconfirmed. Retry this same attempt.');
  resetAttempts.delete(scope);
  requestUsageRefresh(connectionId);
  return result.outcome!;
}
// Background work this computer's chat processes keep running, including after their
// replies ended. Viewers have no host process of their own and see saved outcomes only.
export function watchBackgroundWork(listener: (event: BackgroundWorkEvent) => void) {
  if (!desktop()) return () => {};
  let stopped = false;
  let unlisten = () => {};
  const receive = (value: unknown) => {
    const parsed = backgroundWorkEventSchema.safeParse(value);
    if (parsed.success && !stopped) listener(parsed.data);
  };
  void (async () => {
    try {
      const stop = await listen<unknown>('studio-background-work', ({ payload }) =>
        receive(payload),
      );
      if (stopped) stop();
      else unlisten = stop;
      for (const snapshot of await invoke<unknown[]>('background_work'))
        receive({ ...(snapshot as object), kind: 'snapshot' });
    } catch {
      /* Older hosts report background work only while its reply runs. */
    }
  })();
  return () => {
    stopped = true;
    unlisten();
  };
}
// Replies this computer's chat processes begin by themselves for messages other chats sent them
// after their replies ended (src-tauri/core/src/peer_replies.rs), which the window adds to their chats
// and follows. Viewers have no host process of their own and see them as the chats sync.
export function watchPeerReplies(listener: (reply: PeerReply) => void) {
  if (!desktop()) return () => {};
  let stopped = false;
  let unlisten = () => {};
  void (async () => {
    try {
      const stop = await listen<unknown>('studio-peer-reply', ({ payload }) => {
        const parsed = peerReplySchema.safeParse(payload);
        if (parsed.success && !stopped) listener(parsed.data);
      });
      if (stopped) stop();
      else unlisten = stop;
    } catch {
      /* Without the event, a reload of the window takes up such replies (`liveRuns`). */
    }
  })();
  return () => {
    stopped = true;
    unlisten();
  };
}
// Reservations of this computer for performance measurements (src-tauri/core/src/reservations.rs).
// Viewers have no host of their own.
export function watchPcReservations(listener: (snapshot: PcSnapshot) => void) {
  if (!desktop()) return () => {};
  let stopped = false;
  let unlisten = () => {};
  let newest = 0;
  const receive = (value: unknown) => {
    const parsed = pcSnapshotSchema.safeParse(value);
    // The state a starting page reads can arrive after a newer one it was told meanwhile.
    if (!parsed.success || stopped || parsed.data.revision < newest) return;
    newest = parsed.data.revision;
    listener(parsed.data);
  };
  void (async () => {
    try {
      const stop = await listen<unknown>('studio-pc', ({ payload }) => receive(payload));
      if (stopped) stop();
      else unlisten = stop;
      receive(await invoke<unknown>('pc_state'));
    } catch {
      /* A host older than reservations has none. */
    }
  })();
  return () => {
    stopped = true;
    unlisten();
  };
}

/** This computer's past reservations and turns, newest first; the desktop app keeps them. */
export async function readPcHistory(): Promise<{
  reservations: PcRecord[];
  turns: PcTurnRecord[];
}> {
  if (!desktop()) return { reservations: [], turns: [] };
  const history = await invoke<unknown>('pc_history');
  return { reservations: pcRecords(history), turns: pcTurnRecords(history) };
}

/**
 * This computer's CPU, memory and GPU now and how much of each is Agent Studio's
 * (src-tauri/core/src/resources.rs), with the totals of the last minutes and who uses what when asked;
 * desktop only, and nothing where the app cannot read its computer.
 */
export async function readResourceUsage(
  history: boolean,
  details: boolean,
): Promise<ResourceUsage | undefined> {
  if (!desktop()) return undefined;
  return resourceUsage(await invoke<unknown>('resource_usage', { history, details }));
}

/** This computer's settings of reservations (Settings → Reservations), desktop only. */
/** `heavy` and `freeGb` are 2.0's window's to change: kept as they came. */
export type PcSettings = { lullMinutes: number; heavy?: number | null; freeGb?: number | null };
const pcSettingsSchema = z.object({
  lullMinutes: z.number().nonnegative(),
  heavy: z.number().nullish(),
  freeGb: z.number().nullish(),
});
export async function readPcSettings(): Promise<PcSettings> {
  return pcSettingsSchema.parse(await invoke<unknown>('pc_settings'));
}
export async function savePcSettings(settings: PcSettings): Promise<PcSettings> {
  return pcSettingsSchema.parse(await invoke<unknown>('set_pc_settings', { settings }));
}

/**
 * Where this computer keeps new worktrees of comparisons and chats (Settings → Worktrees), desktop
 * only: in the folder the user chose (`chosen`), or in app data.
 */
export type WorktreeFolder = { chosen?: string; path: string };
const worktreeFolderSchema = z.object({ chosen: z.string().optional(), path: z.string() });
export async function readWorktreeFolder(): Promise<WorktreeFolder> {
  return worktreeFolderSchema.parse(await invoke<unknown>('worktree_folder'));
}
export async function saveWorktreeFolder(folder: string | undefined): Promise<WorktreeFolder> {
  return worktreeFolderSchema.parse(
    await invoke<unknown>('set_worktree_folder', { folder: folder ?? null }),
  );
}
let accountUpdatesStarted = false;
export const accountUsageRevision = (connection?: string) =>
  connection ? accountUpdateGate.get(connection) : undefined;
export function watchAccountUpdates(
  listener: (update: AccountUpdate, accountChanged: boolean) => void,
) {
  accountUpdateListeners.add(listener);
  return () => {
    accountUpdateListeners.delete(listener);
  };
}
function receiveAccountUpdate(value: unknown, host: string, local = false) {
  const parsed = accountUpdateSchema.safeParse(value);
  if (!parsed.success || !runtime) return;
  const update = parsed.data;
  const fleet = runtime.fleet();
  const connection = fleet.connections.find((c) => c.id === update.connectionId);
  const account = fleet.accounts.find((a) => a.id === connection?.accountId);
  if (
    !connection ||
    account?.provider !== update.snapshot.provider ||
    executionHost(fleet, connection.environmentId) !== host
  )
    return;
  if (
    Date.now() - update.snapshot.checkedAt * 1000 > 180_000 ||
    update.snapshot.checkedAt * 1000 > Date.now() + 60_000
  )
    return;
  const previous = accountUpdateGate.get(update.connectionId);
  if (!accountUpdateGate.accept(update)) return;
  if (local) localAccountUpdates.set(update.connectionId, update);
  const changed =
    update.accountChanged > 0 &&
    (previous?.epoch !== update.epoch || previous?.accountChanged !== update.accountChanged);
  for (const listener of accountUpdateListeners) listener(update, changed);
}
async function startAccountUpdates() {
  if (!desktop() || accountUpdatesStarted || !runtime) return;
  accountUpdatesStarted = true;
  try {
    await listen<unknown>('studio-account-update', ({ payload }) => {
      if (runtime) receiveAccountUpdate(payload, runtime.installation.id, true);
    });
    for (const update of await invoke<unknown[]>('live_account_updates')) {
      if (runtime) receiveAccountUpdate(update, runtime.installation.id, true);
    }
  } catch {
    /* Older hosts keep the read-only polling fallback. */
  }
}
function accountHeartbeat() {
  if (!desktop() || !runtime) return [];
  const updates: AccountUpdate[] = [];
  const fleet = runtime.fleet();
  for (const update of [...localAccountUpdates.values()].sort(
    (a, b) => b.snapshot.checkedAt - a.snapshot.checkedAt,
  )) {
    const connection = fleet.connections.find((c) => c.id === update.connectionId);
    if (
      !connection ||
      executionHost(fleet, connection.environmentId) !== runtime.installation.id ||
      Date.now() - update.snapshot.checkedAt * 1000 > 180_000
    )
      continue;
    updates.push(update);
  }
  return updates;
}
export const workspaceStorageScope = () =>
  desktop() ? 'desktop' : browserScope ? browserScopeKey(browserScope) : null;
let browserStorageAdopted: Promise<void> | undefined;
// Earlier releases saved the Viewer's cache in localStorage; move it once per page.
async function workspaceStore() {
  browserStorageAdopted ??= adoptBrowserStorage(browserWorkspaceStore, localStorage).catch(
    (error) => {
      browserStorageAdopted = undefined;
      throw error;
    },
  );
  await browserStorageAdopted;
  return browserWorkspaceStore;
}
export const relayConnectionGeneration = () => (relayConnected ? relayGeneration : null);
export function watchRelayConnection(listener: (ready: boolean) => void): () => void {
  relayConnectionListeners.add(listener);
  return () => {
    relayConnectionListeners.delete(listener);
  };
}
function notifyRelayConnection(ready: boolean) {
  if (!ready) appWork = [];
  if (!ready) accountUpdateGate.clear();
  if (!ready) noteWorkflows(undefined);
  // The revision answer named the workflow store before the connection counted as made, so the
  // page chose this computer's own store then: it chooses again now.
  else announceWorkflows();
  // Drafts written meanwhile go out once the connection is made again.
  if (!ready) noteDrafts(undefined);
  else announceDrafts();
  for (const listener of relayConnectionListeners) listener(ready);
}

function announceBrowserSession(workspaceId: string) {
  localStorage.setItem(
    browserSessionSignal,
    JSON.stringify({ workspaceId, nonce: crypto.randomUUID() }),
  );
}
async function endBrowserSession(reason: string) {
  ++relayGeneration;
  relayConnected = false;
  browserSessionBlocked = true;
  browserWorkspaceId = '';
  const previousScope = browserScope;
  browserScope = undefined;
  keptDraftImages.clear();
  notifyRelayConnection(false);
  lightSession = false;
  lightPages = false;
  shownPieces = { held: new Map() };
  brokenChat = undefined;
  resetBaseline(emptyShared());
  contextCache = makeContextCache();
  updatePendingBadge(0);
  await runtime?.replaceBrowserWorkspace?.(initialWorkspace(), reason);
  if (previousScope)
    await clearBrowserWorkspace(await workspaceStore(), localStorage, previousScope);
}
export function watchBrowserSession(): () => void {
  if (desktop()) return () => {};
  const changed = (event: StorageEvent) => {
    if (event.key !== browserSessionSignal) return;
    let workspaceId: unknown;
    try {
      workspaceId = JSON.parse(event.newValue ?? 'null')?.workspaceId;
    } catch {
      /* clear safely */
    }
    if (workspaceId === browserWorkspaceId) return;
    // The other tab's sign-in discards this workspace's cache if clearing it fails here.
    void endBrowserSession(
      'This browser’s workspace changed in another tab. Reload or pair again to continue.',
    ).catch(() => {});
  };
  window.addEventListener('storage', changed);
  return () => window.removeEventListener('storage', changed);
}
export async function getInstallation(): Promise<Installation> {
  if (desktop()) return invoke('get_installation');
  const stored = localStorage.getItem('agent-studio.installation');
  if (stored) return JSON.parse(stored);
  const installation: Installation = {
    id: crypto.randomUUID(),
    computerId: crypto.randomUUID(),
    name: 'This browser',
    platform: 'preview',
  };
  localStorage.setItem('agent-studio.installation', JSON.stringify(installation));
  return installation;
}
export async function detectConnection(
  provider: ProviderId,
  connectionId: string,
): Promise<ProviderStatus> {
  return invoke('detect_connection', { provider, connectionId });
}
// Read-only login check for an environment's existing CLI login before any connection is saved.
export async function detectEnvironmentLogin(
  environmentId: string,
  provider: ProviderId,
): Promise<ProviderStatus> {
  if (!desktop())
    return {
      id: provider,
      installed: false,
      version: null,
      auth: 'unknown',
      detail: 'Open the desktop app to use installed CLIs.',
    };
  return invoke('detect_environment_login', { provider, environmentId });
}
export async function discoverWsl(): Promise<WslDiscovery> {
  return desktop() ? invoke('discover_wsl') : { distributions: [], warning: null };
}
export async function inspectEnvironmentClis(environmentId: string): Promise<CliInstallation[]> {
  return invoke('inspect_environment_clis', { environmentId });
}
function remoteTarget(connectionId?: string, environmentId?: string) {
  if (environmentId) {
    const fleet = runtime?.fleet();
    if (!fleet?.environments.some((e) => e.id === environmentId))
      throw new Error('This environment no longer exists.');
    const host = executionHost(fleet, environmentId);
    return host === runtime?.installation.id ? undefined : host;
  }
  if (!connectionId) return undefined;
  const fleet = runtime?.fleet();
  const connection = fleet?.connections.find((c) => c.id === connectionId);
  if (!fleet || !connection)
    throw new Error('This connection no longer exists. Choose an account in Connections.');
  const host = executionHost(fleet, connection.environmentId);
  return host === runtime?.installation.id ? undefined : host;
}
// Only the execution host can declare a run dead. After it restarts, an unfinished reply it
// owns can never finish; a viewer or another computer must keep following the live host.
/** Whether the computer `host` runs this reply, through its account's environment or the chat's. */
export function runsOn(fleet: Fleet, conversation: Conversation, message: Message, host: string) {
  const connection = fleet.connections.find((c) => c.id === message.settings?.connectionId);
  const environmentId =
    connection?.environmentId ??
    conversation.location?.executionEnvironmentId ??
    conversation.location?.environmentId;
  if (!environmentId || !fleet.environments.some((e) => e.id === environmentId)) return false;
  return executionHost(fleet, environmentId) === host;
}
function deadRunHere(fleet: Fleet, conversation: Conversation, message: Message): boolean {
  if (!runtime || !message.runId) return false;
  if (!runsOn(fleet, conversation, message, runtime.installation.id)) return false;
  return (
    !runtime.localRuns().includes(message.runId) &&
    !workerRuns.has(message.runId) &&
    !ownRuns.has(message.runId) &&
    !jobsToResume.has(message.runId)
  );
}
// Replies this computer runs without holding a run for them, by run, from when a check first found
// them so (`abandonedReplies`).
const unownedRuns = new Map<string, number>();
// How long a reply stays so before it counts as abandoned. Another device publishes its chat before
// it sends this computer the request for it, which then waits on the relay for a poll to take it.
const abandonGrace = 20_000;
/**
 * Replies saved as running that this computer runs but holds no run for, which nothing would ever
 * end: a conflict copy's from a release that left it running (its run went on in the original), or
 * one whose end never reached this window. A reply counts once two checks at least `abandonGrace`
 * apart, or one check when `now` names its conversation, found it so, each with the relay holding
 * no request for it that a computer still has to take or finish.
 */
export async function abandonedReplies(
  conversations: Conversation[],
  now?: string,
): Promise<{ conversationId: string; messageId: string }[]> {
  if (!desktop() || !runtime || !relayConnected) return [];
  const generation = relayGeneration;
  let fleet: Fleet | undefined;
  const found: { conversation: Conversation; message: Message }[] = [];
  for (const conversation of conversations)
    // Running replies end a conversation: messages queued for them come after.
    for (let index = conversation.messages.length - 1; index >= 0; index--) {
      const message = conversation.messages[index];
      if (message.role !== 'assistant') continue;
      if (message.status !== 'running') break;
      if (deadRunHere((fleet ??= runtime.fleet()), conversation, message))
        found.push({ conversation, message });
    }
  // One this computer's app began by itself runs here before this window follows it.
  const runs =
    appSends && found.length
      ? new Set((await liveRuns()).filter((run) => !run.ended).map((run) => run.runId))
      : undefined;
  const checked = new Set<string>();
  const abandoned: { conversationId: string; messageId: string }[] = [];
  for (const { conversation, message } of found) {
    const runId = message.runId!;
    if (runs?.has(runId)) continue;
    checked.add(runId);
    const job = await relayRaw('GET', `v1/jobs/${runId}`);
    if (generation !== relayGeneration) return [];
    if (
      job.status === 200
        ? !['complete', 'cancelled', 'error'].includes(job.body?.status)
        : job.status !== 404
    ) {
      unownedRuns.delete(runId);
      continue;
    }
    const since = unownedRuns.get(runId) ?? Date.now();
    unownedRuns.set(runId, since);
    if (conversation.id !== now && Date.now() - since < abandonGrace) continue;
    // A run may have started here while the relay answered.
    if (!deadRunHere(runtime.fleet(), conversation, message)) continue;
    abandoned.push({ conversationId: conversation.id, messageId: message.id });
  }
  for (const runId of unownedRuns.keys()) if (!checked.has(runId)) unownedRuns.delete(runId);
  return abandoned;
}
async function relayRaw(
  method: string,
  path: string,
  body?: unknown,
): Promise<{ status: number; body: any }> {
  if (desktop()) return invoke('relay_request', { method, path, body: body ?? null });
  if (!runtime) throw new Error('This device is still loading.');
  const generation = relayGeneration;
  const sessionRequest = path === 'v1/browser-session';
  if (!sessionRequest && !browserWorkspaceId)
    throw new Error('Pair this device with your private workspace first.');
  const text = body === undefined ? undefined : JSON.stringify(body);
  // A request takes as long as it needs to send and for the relay to answer; once the answer
  // comes, it may not stall for 30 seconds, and the clock restarts with each part that arrives.
  const controller = new AbortController();
  let stalled: ReturnType<typeof setTimeout> | undefined;
  const allow = (ms: number) => {
    clearTimeout(stalled);
    stalled = setTimeout(
      () => controller.abort(new DOMException('The relay stopped answering.', 'TimeoutError')),
      ms,
    );
  };
  let result: { status: number; body: any };
  try {
    const response = await fetch(`/${path}`, {
      method,
      credentials: 'same-origin',
      headers: {
        'Content-Type': 'application/json',
        'X-Environment-Id': runtime.installation.id,
        // This app keeps chat images as references to the relay's image store.
        'X-Studio-Images': '1',
        ...(browserWorkspaceId && !(sessionRequest && method === 'POST')
          ? { 'X-Workspace-Id': browserWorkspaceId }
          : {}),
      },
      body: text,
      cache: 'no-store',
      keepalive:
        path === 'v1/notification-view' ||
        // A draft goes out as its page is left. A browser sends 64 KB of such requests at most.
        (path === 'v1/drafts/write' && text!.length < 16_000),
      redirect: 'error',
      signal: controller.signal,
    });
    allow(30_000);
    result = {
      status: response.status,
      body: response.headers.get('content-type')?.includes('application/json')
        ? await answer(response, () => allow(30_000))
        : {
            // While the relay starts again what stands before it answers, without a word of its own.
            error:
              response.status >= 500
                ? 'The server does not answer.'
                : 'Open the PWA on your Agent Studio server.',
          },
    };
  } finally {
    clearTimeout(stalled);
  }
  if (generation !== relayGeneration)
    throw new Error('The private workspace connection changed. Try again after pairing.');
  if (
    (result.status === 401 && !(sessionRequest && method === 'POST')) ||
    result.body?.code === 'workspace_changed'
  ) {
    const reason =
      result.body?.code === 'workspace_changed'
        ? 'This browser is paired with a different private workspace. Reload or pair again to continue.'
        : sessionRequest && method === 'GET' && !browserWorkspaceId
          ? ''
          : 'Your workspace session ended. Sign in again to continue.';
    await endBrowserSession(reason);
  }
  return result;
}
/** A JSON answer read part by part, telling `moving` of each part that arrives. */
async function answer(response: Response, moving: () => void): Promise<unknown> {
  if (!response.body) return response.json();
  const reader = response.body.getReader();
  const parts: Uint8Array[] = [];
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    parts.push(value);
    moving();
  }
  return JSON.parse(await new Blob(parts as BlobPart[]).text());
}
export class OfflineHostError extends Error {}
/** A relay answer other than success, with its status. */
class RelayResponseError extends Error {
  constructor(
    message: string,
    readonly status: number,
  ) {
    super(message);
  }
}
/**
 * Whether nobody answered a request, or the relay can do nothing now, rather than refuse it: the network
 * is gone, or what stands before the relay answered in its place. Whether the relay got it is not known.
 */
const relayIsAway = (error: unknown) =>
  error instanceof RelayResponseError
    ? error.status >= 500
    : error instanceof TypeError ||
      error instanceof SyntaxError ||
      error instanceof DOMException ||
      (typeof error === 'string' && /^(the )?relay /i.test(error));
export type PushStatus = {
  publicKey: string;
  enabled: boolean;
  unavailable: boolean;
  deliveryFailed: boolean;
  lastSent?: number;
  /** One of the user's computers holds every device's alerts back (Settings, Alerts). */
  muted?: boolean;
};
export async function pushSettings(): Promise<PushStatus> {
  return relayApi('GET', 'v1/push');
}
export async function savePushSubscription(subscription: PushSubscription): Promise<PushStatus> {
  return relayApi('PUT', 'v1/push', subscription.toJSON());
}
export async function disablePushNotifications(): Promise<void> {
  await relayApi('DELETE', 'v1/push');
}
export async function testPushNotification(): Promise<void> {
  await relayApi('POST', 'v1/push/test');
}

export type WorkspaceRole = 'admin' | 'member';
export type ManagedWorkspace = {
  id: string;
  name: string;
  role: WorkspaceRole;
  enabled: boolean;
  createdAt: number | null;
};
export type WorkspaceAdministration = {
  workspaceId: string;
  role: WorkspaceRole;
  workspaces?: ManagedWorkspace[];
};
export class WorkspaceAdministrationError extends Error {
  constructor(
    message: string,
    public status: number,
    public code?: string,
  ) {
    super(message);
    this.name = 'WorkspaceAdministrationError';
  }
}
async function workspaceAdministrationRequest<T>(
  method: string,
  path: string,
  body?: unknown,
): Promise<T | null> {
  const generation = relayGeneration;
  if (!relayConnected)
    throw new WorkspaceAdministrationError('Connect to your workspace first.', 401);
  const response = await relayRaw(method, path, body);
  // Native requests also need a generation check: an old response must never
  // reveal an issued key after the renderer has changed relay connections.
  if (generation !== relayGeneration || !relayConnected)
    throw new WorkspaceAdministrationError('The private workspace connection changed.', 401);
  if (method === 'GET' && response.status === 404) return null;
  if (response.status >= 300)
    throw new WorkspaceAdministrationError(
      response.body?.error ?? 'Workspace administration failed.',
      response.status,
      response.body?.code,
    );
  return response.body as T;
}
export const readWorkspaceAdministration = () =>
  workspaceAdministrationRequest<WorkspaceAdministration>('GET', 'v1/workspace-admin');
export const createManagedWorkspace = (name: string, role: WorkspaceRole) =>
  workspaceAdministrationRequest<{ workspace: ManagedWorkspace; token: string }>(
    'POST',
    'v1/workspace-admin/workspaces',
    { name, role },
  );
export const updateManagedWorkspace = (id: string, name: string, role: WorkspaceRole) =>
  workspaceAdministrationRequest<{ workspace: ManagedWorkspace }>(
    'PUT',
    `v1/workspace-admin/workspaces/${encodeURIComponent(id)}`,
    { name, role },
  );
export const rotateManagedWorkspaceKey = (id: string) =>
  workspaceAdministrationRequest<{ workspace: ManagedWorkspace; token: string }>(
    'POST',
    `v1/workspace-admin/workspaces/${encodeURIComponent(id)}/rotate`,
  );
export const disableManagedWorkspace = (id: string) =>
  workspaceAdministrationRequest<{ workspace: ManagedWorkspace }>(
    'POST',
    `v1/workspace-admin/workspaces/${encodeURIComponent(id)}/disable`,
  );

type StatePatch = {
  revision: number;
  /** What the relay calls it by in later answers, where this one's is lost (`Sent`). */
  upload?: string;
  meta?: SharedMeta;
  upsert?: Conversation[];
  remove?: string[];
};
/**
 * Sends the relay conversations and settings that changed here. The desktop app takes the
 * request as bytes, in which the parts of each conversation that did not change since the last
 * upload are copied rather than written again (src/lib/chat-bytes.ts).
 */
function relayPatch(patch: StatePatch): Promise<{ status: number; body: any }> {
  const { upsert, ...rest } = patch;
  if (!desktop() || !upsert?.length || callsUsePostMessage())
    return relayRaw('POST', 'v1/state/patch', patch);
  const body = jsonWith(rest, [['upsert', chatList(upsert)]]);
  return invoke(
    'relay_request',
    joinBytes(jsonWith({ method: 'POST', path: 'v1/state/patch' }, [['body', body]])),
  );
}
async function relayApi<T = any>(method: string, path: string, body?: unknown): Promise<T> {
  const response = await relayRaw(method, path, body);
  if (response.body?.code === 'host_offline') throw new OfflineHostError(response.body.error);
  if (response.status >= 300)
    throw new RelayResponseError(
      response.body?.error ?? `Relay request failed (${response.status}).`,
      response.status,
    );
  return response.body;
}
export async function connectRelay(url: string, token: string) {
  if (!runtime) throw new Error('This device is still loading.');
  if (await hasBlockingRemoteWork())
    throw new Error('Wait for remote requests to finish before changing relays.');
  let generation = ++relayGeneration;
  notifyRelayConnection(false);
  if (desktop()) await invoke('relay_connect', { url, token });
  else {
    if (url !== window.location.origin)
      throw new Error('Open the PWA on your relay server to pair this device.');
    await endBrowserSession('');
    generation = relayGeneration;
    const session = await relayApi<{ workspaceId: string }>('POST', 'v1/browser-session', {
      token,
      environmentId: runtime.installation.id,
    });
    if (!session.workspaceId) throw new Error('Update the relay to support private workspaces.');
    browserSessionBlocked = false;
    browserWorkspaceId = session.workspaceId;
    browserSessionCheckedAt = Date.now();
    announceBrowserSession(session.workspaceId);
  }
  if (!(await acceptRelay(url, generation)))
    throw new Error('The private workspace connection changed. Pair this device again.');
}
type WholeState = {
  instanceId: string;
  workspaceId?: string;
  revision?: number;
  workspace: SharedWorkspace;
  chatRevisions?: unknown;
  metaRevision?: unknown;
};
/**
 * The relay data this connection reaches, from its small revision answer. A relay without that
 * route sends its whole state instead, which the caller may reuse; a device that already holds
 * the workspace never needs it to connect.
 */
/**
 * Whether the relay keeps images in its image store, as its revision answer says. One that
 * predates the store cannot take conversations that name images by reference: they stay on
 * this device until the relay is updated.
 */
let relayStoresImages = false;
/** Whether it keeps when a conversation's settings were chosen (src/lib/queue.ts). */
let relayKeepsChoices = false;
const oldRelayImages = 'Update the relay to sync conversations with images.';
function noteImageStore(probe: { status: number; body: any }) {
  if (probe.status !== 200) return;
  noteWorkflows(probe.body?.workflows);
  noteDrafts(probe.body?.drafts, probe.body?.draftImages === 1);
  relayStoresImages = probe.body?.images === 1;
  relayKeepsChoices = probe.body?.choices === 1;
  relayLight = probe.body?.light === 1;
  relayPages = relayLight && probe.body?.pages === 1;
  relayPieces = probe.body?.pieces === 1;
  // Uploads leave out what the relay keeps, so a relay that no longer keeps it stops the syncing.
  if ((lightSession && !relayLight) || (lightPages && !relayPages)) throw new Error(lightRelayGone);
}
async function relayIdentity(): Promise<{ instanceId: string; state?: WholeState }> {
  const probe = await relayRaw('GET', 'v1/state/revision');
  noteImageStore(probe);
  if (probe.status === 200 && typeof probe.body?.instanceId === 'string') {
    if (
      !desktop() &&
      typeof probe.body.workspaceId === 'string' &&
      probe.body.workspaceId !== browserWorkspaceId
    )
      throw new Error('The relay returned a different private workspace.');
    return { instanceId: probe.body.instanceId };
  }
  if (probe.status !== 200 && probe.status !== 404)
    throw new Error(probe.body?.error ?? `Relay request failed (${probe.status}).`);
  // A relay without that route, or without an identity in it, is asked for everything. One this
  // window was paired with before may have known more.
  relayKeepsChoices = false;
  const state = await relayApi<WholeState>('GET', 'v1/state');
  return { instanceId: state.instanceId, state };
}
async function acceptRelay(url: string, generation: number, restoring = false) {
  const identity = await relayIdentity();
  const instanceId = identity.instanceId;
  if (!instanceId) throw new Error('Relay protocol version is not supported.');
  if (!desktop()) {
    if (generation !== relayGeneration) return false;
    if (identity.state && identity.state.workspaceId !== browserWorkspaceId)
      throw new Error('The relay returned a different private workspace.');
    const preserveInitialNotification = restoring && !browserScope;
    const scope = { url, workspaceId: browserWorkspaceId, instanceId };
    const current = () => generation === relayGeneration;
    // Decided once per connection: the chats this device holds stay light or whole until the next.
    const light = relayLight;
    const pages = light && relayPages;
    const store = await workspaceStore();
    if (!current()) return false;
    // A copy saved while chats kept the source of their pages holds each page whole, and reading
    // it, then writing it back light, took a phone 1.5 GB as it started over the copy 1.5.3 saved
    // (2026-12-09). Such a copy holding nothing this device has not published is let go once: the
    // start reads the relay's light chats as signing in does, keeping this device's own settings.
    let own: Workspace | undefined;
    if (pages) {
      const index = await readBrowserIndex(store, scope).catch(() => undefined);
      if (index && !index.pages && index.unpublished && !index.unpublished.meta)
        if (!index.unpublished.chats.length) own = index.workspace;
    }
    const saved = own ? undefined : await readBrowserWorkspace(store, scope, light, pages);
    if (!current()) return false;
    await discardOtherBrowserWorkspaces(store, localStorage, scope);
    // A copy saved before the image store holds its images inline. Once the relay holds their
    // bytes they become the references the relay keeps, in this copy and in the checkpoint it
    // merges against, so neither is sent or kept inline again. A checkpoint an earlier release
    // saved whole, or with the source of its pages, goes back light with a poll soon after the
    // start (below), so no later start reads it whole again; the conversations follow with the
    // first save.
    let lighten = !!saved?.lightened;
    if (saved && relayStoresImages) {
      try {
        const images = await referenceLegacyImages([saved.base, saved.workspace], current);
        if (images) {
          lighten = false;
          await store.put(
            [
              [
                `${browserScopeKey(scope)}:sync`,
                JSON.stringify({
                  url,
                  instanceId,
                  base: saved.base,
                  ...(saved.revisions !== undefined ? { revisions: saved.revisions } : {}),
                }),
              ],
            ],
            current,
          );
        }
      } catch {
        // They stay inline, which the relay still accepts.
      }
      if (!current()) return false;
    }
    let remote: SharedWorkspace | undefined;
    let revisions: CheckpointRevisions | undefined;
    if (!saved) {
      // A browser without a copy of this workspace downloads it once, with the revisions it
      // came with, so the first poll is already incremental instead of downloading it again.
      const state =
        identity.state ??
        (await relayApi<WholeState>(
          'GET',
          pages ? 'v1/state?light=1&pages=1' : light ? 'v1/state?light=1' : 'v1/state',
        ));
      if (!current()) return false;
      if (state.instanceId !== instanceId) throw new Error(relayReplaced);
      if (state.workspaceId !== browserWorkspaceId)
        throw new Error('The relay returned a different private workspace.');
      remote = sharedSchema.parse(state.workspace);
      revisions = checkpointRevisions({
        revision: state.revision,
        chats: state.chatRevisions,
        metaRevision: state.metaRevision,
      });
      // Write the authenticated baseline first. If the page closes before its first
      // poll, a saved snapshot can still be merged against a verified checkpoint.
      await store.put(
        [
          [
            `${browserScopeKey(scope)}:sync`,
            JSON.stringify({ url, instanceId, base: remote, ...(revisions ? { revisions } : {}) }),
          ],
          [sentKey(scope), '[]'],
        ],
        current,
      );
    }
    if (!current()) return false;
    browserScope = scope;
    lightSession = light;
    lightPages = pages;
    if (saved) resetBaseline(saved.base, checkpointRevisions(saved.revisions));
    else resetBaseline(remote!, revisions);
    sentUploads = sentUploadsSchema.safeParse(saved?.sent).data ?? [];
    // The checkpoint read lighter than it is saved goes back as it is now, with a poll once the
    // start let go of what it read: written as the start went on, the text of the whole baseline
    // came on top of that, 230 MB more on a phone over the copy 1.5.3 saved (2026-12-09).
    if (lighten) {
      checkpointRevision = undefined;
      checkpointSavedAt = Date.now() - CHECKPOINT_INTERVAL + LIGHTEN_CHECKPOINT_AFTER;
    }
    relayInstance = instanceId;
    relayUrl = url;
    relayConnected = true;
    const restored = saved?.workspace ?? browserWorkspaceFromServer(remote!, own);
    // A copy downloaded now holds nothing of this device's own; a saved one names its changes,
    // and what the read changed from what it saved.
    await runtime?.replaceBrowserWorkspace?.(
      restored,
      undefined,
      preserveInitialNotification,
      saved ? saved.unpublished : { chats: [], meta: false },
      saved?.changed,
    );
    if (generation === relayGeneration) notifyRelayConnection(true);
    return generation === relayGeneration;
  }
  const current = () => generation === relayGeneration;
  // The app syncs the chats itself where it says so, and its first poll then says whether the relay
  // has per-conversation revisions: the window then holds no baseline, and takes in what the sync
  // saves. An app that does not know the question, as the browser tests' mocks, answers otherwise.
  appSyncs = false;
  const syncs = await invoke<unknown>('app_syncs_chats').then(
    (answer) => answer === true,
    () => false,
  );
  const outcome = syncs ? await appPoll(false) : undefined;
  if (!current()) return false;
  if (outcome) {
    appSyncs = true;
    relayInstance = instanceId;
    relayUrl = url;
    relayConnected = true;
    notifyRelayConnection(true);
    await runtime?.adoptSynced?.(outcome.changed, outcome.removed, outcome.meta);
    return true;
  }
  // The checkpoint holds every conversation, so the app hands it over opened: everything else
  // first, then the conversations a few megabytes at a time (src/lib/saved-parts.ts). A file it
  // cannot take apart, of an earlier version, comes whole; none at all is no checkpoint.
  const opened = await invoke<Opened | null>('open_sync_state');
  const parts = opened && 'parts' in opened ? opened.parts : undefined;
  const whole = opened && 'whole' in opened ? opened.whole : null;
  const checkpoint = (parts ? parts.rest : whole) as {
    url: string;
    instanceId: string;
    base: unknown;
    revisions?: unknown;
  } | null;
  let nextBaseline = emptyShared();
  let resumed = false;
  try {
    if (!current()) return false;
    if (restoring && checkpoint?.url === url && checkpoint.instanceId !== instanceId)
      throw new Error(relayReplaced);
    resumed = checkpoint?.url === url && checkpoint.instanceId === instanceId;
    // The checkpoint's copy of each conversation this computer still holds as it was then gives
    // way to the copy it syncs and saves, so the page keeps one of each.
    const share = (conversations: Conversation[]) =>
      shareBaseline(conversations, (id) => runtime?.chat(id), current);
    if (resumed && parts) {
      const conversations: Conversation[] = [];
      // Read light where this window holds its conversations light: the file keeps each whole.
      const light = storeLight && !!parts.light;
      const read = await readChats(
        parts.chats,
        (ids) =>
          invoke(
            'read_sync_state_chats',
            light ? { read: parts.read, ids, light: true } : { read: parts.read, ids },
          ),
        async (list) => {
          // Each list is checked and shared as it arrives, so the page never holds a second
          // copy of every conversation, as it did while it read the checkpoint whole.
          const some = z.array(sharedChatSchema).parse(list);
          if (!(await share(some))) return false;
          for (const conversation of some) conversations.push(conversation);
        },
      );
      if (!read) return false;
      nextBaseline = sharedOf(sharedMetaSchema.parse(checkpoint!.base), conversations);
    } else if (resumed) {
      nextBaseline = sharedSchema.parse(checkpoint!.base);
      if (storeLight) nextBaseline.conversations = lightBaseline(nextBaseline.conversations);
      if (!current() || !(await share(nextBaseline.conversations))) return false;
    }
  } catch (error) {
    // A newer connection opened the checkpoint meanwhile, which ended this one's reading.
    if (!current() && String(error).includes(fileMoved)) return false;
    throw error;
  } finally {
    if (parts) void invoke('close_sync_state', { read: parts.read }).catch(() => {});
  }
  if (!current()) return false;
  resetBaseline(
    nextBaseline,
    resumed ? checkpointRevisions(checkpoint!.revisions) : undefined,
    resumed,
  );
  relayInstance = instanceId;
  relayUrl = url;
  relayConnected = true;
  notifyRelayConnection(true);
  return true;
}
export async function resumeRelay(): Promise<boolean> {
  if (!desktop()) return resumeBrowserRelay();
  if (!runtime) return false;
  const generation = relayGeneration;
  // Native returns only the origin. Saved pairing keys never enter the renderer.
  const url = await invoke<string | null>('relay_resume');
  if (!url || generation !== relayGeneration) return false;
  return relayConnected || acceptRelay(url.replace(/\/$/, ''), generation, true);
}
export async function resumeBrowserRelay(): Promise<boolean> {
  if (desktop() || !runtime || browserSessionBlocked) return false;
  const generation = relayGeneration;
  const response = await relayRaw('GET', 'v1/browser-session');
  if (response.status === 401 || response.status === 404) return false;
  if (response.status !== 200) throw new Error('Server unavailable. Reconnecting automatically…');
  if (response.body.environmentId !== runtime.installation.id)
    throw new Error('Pair this device again to restore its server connection.');
  if (generation !== relayGeneration) return false;
  if (!response.body.workspaceId)
    throw new Error('Update the relay to support private workspaces.');
  if (browserWorkspaceId && browserWorkspaceId !== response.body.workspaceId) {
    await endBrowserSession(
      'This browser is paired with a different private workspace. Reload or pair again to continue.',
    );
    return false;
  }
  browserWorkspaceId = response.body.workspaceId;
  browserSessionCheckedAt = Date.now();
  return relayConnected || acceptRelay(window.location.origin, generation, true);
}
export async function disconnectRelay() {
  if (await hasBlockingRemoteWork())
    throw new Error('Stop remote responses and wait for requests to finish before disconnecting.');
  ++relayGeneration;
  notifyRelayConnection(false);
  while (relayBusy) await new Promise((resolve) => setTimeout(resolve, 100));
  appSyncs = false;
  if (desktop()) await invoke('relay_disconnect');
  else {
    await relayApi('DELETE', 'v1/browser-session');
    announceBrowserSession('');
    await endBrowserSession('Disconnected from your private workspace.');
  }
  relayConnected = false;
}
/**
 * Conversations as the relay answered them, with the pieces they name, of which it is asked for those that
 * this page does not hold. `lost` names those of which the relay lost a piece, which have all else.
 */
async function withPieces(
  chats: readonly NamingChat[],
): Promise<{ chats: Conversation[]; lost: Set<string> }> {
  const places = new Map<string, keyof typeof contents>();
  for (const chat of chats)
    for (const message of messagesOf(chat))
      for (const [{ piece }, place] of placesIn(message)) places.set(piece, place);
  const held = new Map([...shownPieces.held].filter(([hash]) => places.has(hash)));
  let wanted = [...places.keys()].filter((hash) => !held.has(hash));
  while (wanted.length) {
    const answer = piecesAnswerSchema.parse(
      await relayApi<unknown>('POST', 'v1/pieces', { hashes: wanted }),
    );
    for (const [hash, piece] of Object.entries(answer.pieces))
      held.set(hash, contents[places.get(hash)!].parse(piece));
    if (answer.rest.length >= wanted.length)
      throw new Error('The relay sent none of the parts of a chat it was asked for.');
    wanted = answer.rest;
  }
  const shown = lightSession ? runtime?.openChat?.() : undefined;
  const lost = new Set<string>();
  const found = chats.map((chat) => {
    const names = [...new Set([...namesOf(chat)].map(({ piece }) => piece))];
    const here = names.filter((hash) => held.has(hash));
    if (chat.id === shown && here.length)
      shownPieces = { chat: shown, held: new Map(here.map((hash) => [hash, held.get(hash)])) };
    if (brokenChat?.id === chat.id) brokenChat = undefined;
    if (here.length < names.length) {
      lost.add(chat.id);
      const lacks = names.filter((hash) => !held.has(hash));
      brokenChat = { id: chat.id, title: chat.title, lacks };
    }
    return eachMessage(chat, (m) => wholeMessage(m, (hash) => held.get(hash))) as Conversation;
  });
  return { chats: found, lost };
}
/**
 * These conversations in parts, each of which names some 32 MB, as an answer of the relay holds of them whole,
 * or is one conversation: a phone does not hold more at once.
 */
function* inParts(chats: readonly NamingChat[]): Generator<NamingChat[]> {
  let part: NamingChat[] = [];
  let size = 0;
  for (const chat of chats) {
    let bytes = 0;
    for (const name of namesOf(chat)) bytes += name.bytes;
    if (part.length && size + bytes > 32_000_000) {
      yield part;
      part = [];
      size = 0;
    }
    part.push(chat);
    size += bytes;
  }
  if (part.length) yield part;
}
/**
 * How many conversations a poll asks the relay for. It answers with 32 MB of them or so and names
 * the rest.
 */
const askedAtOnce = () => (lightSession ? 1000 : 100);
/**
 * How many conversations the relay did not move a poll looks at, where this window holds them
 * light and reads each whole from its file to compare it.
 */
const wholeAtOnce = 64;
/**
 * How often a poll sends again what the relay refused since another device wrote first, unless the
 * upload took longer than `resendWithin`, in milliseconds, and would likely be refused again. What is
 * refused still goes with the next poll.
 */
const resends = 2;
const resendWithin = 3000;
/** What this device changed, but for replies that merely moved on, which a merge reconciles by itself. */
type Own = { meta?: SharedMeta; chats: Conversation[]; removed: string[] };
/**
 * The uploads that the saved checkpoint does not hold, in the order they went, each from before it goes. Its
 * answer may be lost, or the page be closed, and what it carried would pass for changed on both sides from
 * then on: a message that was sent or taken back came back, and a conversation was doubled. The Viewer
 * keeps them beside its checkpoint.
 *
 * `taken` is whether the relay took it, once that is known, and `held` whether the baseline in memory holds
 * it: a page started from the checkpoint needs it until that does too. `own` is what it carried as this
 * device has it: its own copies, and those they were merged with once they are here. Taken for what both
 * sides had before that, the merge would let an older copy here pass for the newer one, and undo what came
 * from elsewhere.
 */
type Sent = { name: string; taken?: boolean; held?: boolean; own: Own };
let sentUploads: Sent[] = [];
const sentUploadsSchema: z.ZodType<Sent[]> = z.array(
  z.object({
    name: z.string(),
    // One that the relay refused may have gone again since.
    taken: z.literal(true).optional().catch(undefined),
    own: z.object({
      meta: sharedMetaSchema.optional(),
      chats: z.array(sharedChatSchema),
      removed: z.array(z.string()),
    }),
  }),
);
const sentKey = (scope: BrowserWorkspaceScope) => `${browserScopeKey(scope)}:sent`;
/** Whether `later` carries the same, however far the replies in it went on since. */
const alike = (own: Own, later: Own) =>
  sameData([own.meta, own.removed], [later.meta, later.removed]) &&
  own.chats.length === later.chats.length &&
  own.chats.every((c, n) => c.id === later.chats[n].id && onlyRepliesMoved(c, later.chats[n]));
/**
 * Notes an upload before it goes, if it carries a change of this device's. One that the relay did not take
 * and that goes again is written down already.
 */
async function sends(own: Own, generation: number): Promise<Sent | undefined> {
  if (!own.meta && !own.chats.length && !own.removed.length) return undefined;
  sentUploads = sentUploads.filter((sent) => sent.taken || alike(sent.own, own));
  const again = sentUploads.find((sent) => !sent.taken);
  if (again) {
    again.taken = undefined;
    return again;
  }
  const sent: Sent = { name: crypto.randomUUID(), own };
  sentUploads.push(sent);
  if (desktop() || !browserScope) return sent;
  // This device's own copy is saved first: the next start would take one that lacks what the relay took
  // for the newer.
  try {
    await runtime?.flush?.();
    const store = await workspaceStore();
    const written: [string, string] = [sentKey(browserScope), JSON.stringify(sentUploads)];
    await store.put([written], () => generation === relayGeneration);
  } catch {
    // One that this browser cannot keep goes all the same: a full phone would send no message at all.
  }
  return sent;
}
/** Whether nobody knows yet if the relay took an upload, which `manifest` doesn't say either. */
const wonders = ({ took }: Manifest) =>
  sentUploads.some(({ name, taken }) => taken === undefined && !took?.includes(name));
/**
 * Takes into the baseline what the relay took and no poll could record, before one merges against it. At
 * which revision the relay has it is not known, so the poll reads it anew.
 */
function hears(manifest: Manifest) {
  for (const sent of sentUploads) {
    sent.taken ??= !!manifest.took?.includes(sent.name);
    if (!sent.taken || sent.held) continue;
    sent.held = true;
    const { meta, chats, removed } = sent.own;
    const touched = [...chats.map((c) => c.id), ...removed];
    // As a poll that recorded it would have it (`syncIncremental`).
    const light = (conversation: Conversation) =>
      storeLight
        ? lightChat(conversation)
        : lightSession
          ? lightChat(conversation, undefined, lightPages)
          : conversation;
    const kept = new Map(chats.map((conversation) => [conversation.id, light(conversation)]));
    baseline = {
      ...(meta ?? metaOf(baseline)),
      conversations: nextBaselineChats(baseline.conversations, touched, kept),
    };
    noteBaseline();
    baselineChats = Object.fromEntries(
      Object.entries(baselineChats).filter(([id]) => !touched.includes(id)),
    );
    if (meta) baselineMetaRevision = -1;
    for (const id of touched) checkpointStale?.add(id);
    if (storeLight) for (const chat of chats) checkpointWholes.set(chat.id, chat);
    // The checkpoint holds none of it yet, and what this device holds of it is looked at again.
    checkpointRevision = undefined;
    checkpointSavedAt = 0;
    runtime?.restoreUnsynced({ chats: new Set(touched), meta: !!meta });
  }
}
/** Lets go of what the relay refused, unless it `went` with this poll: the next may send it as it is. */
function forgets(went?: Sent) {
  const kept = sentUploads.filter((sent) => sent.taken !== false || sent === went);
  if (kept.length === sentUploads.length) return;
  sentUploads = kept;
  // The checkpoint names it still.
  checkpointRevision = undefined;
}
/**
 * Uploads a patch: the relay's revisions once it took it, or those that made it refuse, if it named
 * them.
 */
async function uploaded(patch: StatePatch): Promise<[taken?: Manifest, refused?: Manifest]> {
  const response = await relayPatch(patch);
  const told = manifestSchema.safeParse(response.body);
  if (told.success && told.data.instanceId !== relayInstance) throw new Error(relayReplaced);
  if (response.status === 409) return [undefined, told.data];
  if (response.status !== 200) {
    const failed = response.body?.error ?? 'Workspace sync failed.';
    throw new RelayResponseError(response.status === 413 ? tooLarge : failed, response.status);
  }
  return [manifestSchema.parse(response.body)];
}
/**
 * Publishes and takes in only the conversations that moved. Returns `false` when this relay has
 * no incremental routes, so the whole-state path below runs instead; `null` when the connection
 * changed while it worked.
 *
 * A poll reads one answer of the relay's, and sends about what one upload carries. The polls after
 * it look at what that leaves (`relaySyncLeft`). When a computer syncs for the first time every
 * conversation has moved, hundreds of megabytes: a part at a time, the page holds, merges and saves
 * what it can, the first conversations show within seconds, and a sync that is cut short goes on
 * from there. Such a computer used to ask for the whole workspace in one answer, which failed above
 * 512 MB (2026-12-07).
 *
 * The relay refuses what a poll sends once any device wrote since the poll began, which reading a
 * part leaves time for: a computer that synced for the first time kept what changed on it until it
 * held every conversation (2026-12-28). What did not move there meanwhile is sent again at once.
 */
async function syncIncremental(
  generation: number,
  options: MergeOptions | undefined,
  urgent = false,
): Promise<boolean | null> {
  if (!runtime || !manifestEndpoint) return false;
  // A page lets go of a chat it shows no more, and of what it held for the next step of it.
  if (shownPieces.chat && shownPieces.chat !== runtime.openChat?.())
    shownPieces = { held: new Map() };
  // The baseline's whole copies kept for chats the window held whole go once it lets those go.
  if (storeLight && checkpointStale)
    for (const id of [...checkpointWholes.keys()])
      if (!checkpointStale.has(id) && !runtime.wholeHere?.(id)) checkpointWholes.delete(id);
  // Most polls find the relay still where this device's baseline came from. Its small revision
  // says so, and the manifest would only repeat the revisions this device already holds.
  let manifest: Manifest | undefined;
  if (baselineManifest && revisionEndpoint) {
    const probe = await relayRaw('GET', 'v1/state/revision');
    noteImageStore(probe);
    if (probe.status !== 200 && probe.status !== 404)
      throw new Error(probe.body?.error ?? `Relay request failed (${probe.status}).`);
    if (
      probe.status === 200 &&
      typeof probe.body?.instanceId === 'string' &&
      typeof probe.body.revision === 'number'
    ) {
      if (probe.body.instanceId !== relayInstance) throw new Error(relayReplaced);
      if (probe.body.revision === baselineRevision)
        manifest = {
          instanceId: relayInstance,
          revision: probe.body.revision,
          metaRevision: baselineMetaRevision,
          chats: baselineChats,
        };
    } else revisionEndpoint = false;
  }
  if (!manifest) {
    const probe = await relayRaw('GET', 'v1/state/manifest');
    if (probe.status === 404) {
      manifestEndpoint = false;
      return false;
    }
    if (probe.status !== 200)
      throw new Error(probe.body?.error ?? `Relay request failed (${probe.status}).`);
    const read = manifestSchema.safeParse(probe.body);
    if (!read.success) {
      manifestEndpoint = false;
      return false;
    }
    manifest = read.data;
  }
  if (manifest.instanceId !== relayInstance) throw new Error(relayReplaced);
  if (wonders(manifest)) {
    // It may come as long as the relay stands at the revision it names, whatever its user did since. One
    // that carries nothing moves the relay past that, and its answer says whether the other came.
    const [moved, found] = await uploaded({ revision: manifest.revision });
    if (generation !== relayGeneration) return null;
    manifest = manifestSchema.parse(moved ?? found);
  }
  hears(manifest);
  const relayed = manifest;
  // What this poll publishes of what changed here. A conversation uploaded a moment ago waits
  // its turn, and one in which only a call's elapsed time moved on goes out now and then; a
  // conversation the relay changed too is merged at once. What waits goes straight back.
  const taken: ChangeSet = runtime.takeUnsynced();
  // The first look of a connection that has no baseline compares everything it holds.
  const first = firstLook;
  if (firstLook) taken.chats = undefined;
  firstLook = false;
  // Where nothing says which conversations changed here, as after a start of the app, a sync
  // compares every one of them. A window that holds them light asks this computer's files
  // instead, which hold each as it is saved and as the relay last had it: what was changed here
  // before now is saved first, and what changes from now on is marked as it happens.
  if (storeLight && !first && taken.chats === undefined && baselineSaved)
    try {
      await runtime.flush?.();
      const changed = await invoke<string[] | null>('unsynced_chats');
      // With those whose baseline the checkpoint's file does not hold yet.
      if (changed)
        taken.chats = new Set([...changed, ...(checkpointStale ?? checkpointWholes.keys())]);
    } catch {
      // Every conversation is compared, as before.
    }
  // Handed back when this poll publishes nothing.
  const unpublished: ChangeSet = { chats: taken.chats, meta: taken.meta, quiet: new Set() };
  const changes: ChangeSet = { chats: taken.chats, meta: taken.meta };
  if (taken.chats) {
    const now = performance.now();
    const moved = (id: string) => relayed.chats[id] !== baselineChats[id];
    const waits = (id: string) => !urgent && !moved(id) && now < (publishTurns.get(id) ?? 0);
    const chats = new Set<string>();
    const later: ChangeSet = { chats: new Set(), meta: false, quiet: new Set() };
    for (const id of taken.chats) (waits(id) ? later.chats! : chats).add(id);
    unpublished.chats = new Set(chats);
    for (const id of taken.quiet ?? []) {
      const recent = now - (publishedAt.get(id) ?? -quietInterval) < quietInterval;
      if (!moved(id) && (recent || waits(id))) later.quiet!.add(id);
      else {
        unpublished.quiet!.add(id);
        chats.add(id);
      }
    }
    changes.chats = chats;
    if (later.chats!.size || later.quiet!.size) runtime.restoreUnsynced(later);
  }
  // Whatever this poll does not get onto the relay waits for the next one.
  let published = false;
  try {
    const localIds = runtime.chatIds();
    const baselineIds = baseline.conversations.map((c) => c.id);
    const { involved, fetch, metaMoved } = involvedChats({
      manifest: relayed,
      baselineChats,
      baselineMetaRevision,
      baselineIds,
      localIds,
      changedHere: changes.chats,
    });
    // A conversation the Viewer holds that neither the relay nor its baseline has, and that it did
    // not make (`received` below), was deleted elsewhere after a baseline the Viewer never saved,
    // and follows the relay out instead of lingering here.
    if (!desktop() && runtime.pendingChanges?.().chats) {
      const listed = new Set([...involved, ...baselineIds]);
      for (const id of localIds) if (!listed.has(id) && !(id in relayed.chats)) involved.push(id);
    }
    // Verify what the relay holds before publishing the viewed chat, as the whole path does.
    await publishNotificationView();
    if (generation !== relayGeneration) return null;
    // The settings travel apart from the conversations, so they need a look only when they
    // moved on either side, or when a change here named nothing.
    const settings = metaMoved || changes.meta || changes.chats === undefined;
    if (!involved.length && !settings) {
      forgets();
      // A checkpoint skipped while things were moving catches up once they stop.
      const behind = checkpointRevision !== baselineRevision;
      baselineRevision = relayed.revision;
      baselineManifest = true;
      leaveForNextPoll(0);
      published = true;
      if (behind)
        await saveCheckpoint(
          generation,
          baseline,
          relayed.revision,
          { chats: baselineChats, metaRevision: baselineMetaRevision },
          false,
          [],
        );
      return true;
    }
    const baselineMeta = metaOf(baseline);
    let remoteMeta = baselineMeta;
    if (metaMoved) {
      const answer = metaAnswerSchema.parse(await relayApi<unknown>('GET', 'v1/state/meta'));
      if (answer.instanceId !== relayInstance) throw new Error(relayReplaced);
      remoteMeta = answer.meta;
    }
    // Each conversation here is read once per poll: validating it detaches it at a cost that
    // grows with its size, and the merge and the plan compare the same copy. A light connection
    // reads it as it syncs it, without the work the relay holds.
    const read = new Map<string, Conversation | undefined>();
    // Where this window holds its conversations light: those this poll looks at, whole, with the
    // work this computer's files keep, and the baseline's copies of them, read below.
    let localWhole: Map<string, Conversation> | undefined;
    const localChat = (id: string) => {
      if (localWhole) return localWhole.get(id);
      if (!read.has(id)) {
        const conversation = runtime!.chat(id);
        read.set(id, conversation && syncedChat(conversation));
      }
      return read.get(id);
    };
    // A light connection reads light chats, but whole the open one, to show, and any holding work
    // only this device recorded, whose copies on the relay then merge whole with it.
    const open = lightSession ? runtime.openChat?.() : undefined;
    const whole = new Set(
      lightSession
        ? fetch.filter((id) => {
            const own = localChat(id);
            return id === open || (!!own && holdsWork(own, lightPages));
          })
        : [],
    );
    const wholes = new Map<string, Conversation>();
    const fetched = new Map<string, Conversation>();
    // What was changed here comes first, then the newest. What moved again since these polls read
    // it comes last, so busy conversations hold up no other. Where there is more than one answer
    // carries, the settings come before all of them: they name the computers and accounts the
    // conversations run on, and this computer to the other devices.
    const turn = (id: string) => (changes.chats?.has(id) ? 0 : caughtUp.has(id) ? 2 : 1);
    fetch.sort((a, b) => turn(a) - turn(b) || relayed.chats[b] - relayed.chats[a]);
    const settingsFirst = metaMoved && !syncLeft && fetch.length > askedAtOnce();
    const ids = settingsFirst ? [] : fetch.slice(0, askedAtOnce());
    const left = new Set(fetch.slice(ids.length));
    if (ids.length) {
      const answer = chatsAnswerSchema.parse(
        await relayApi<unknown>(
          'POST',
          'v1/state/chats',
          lightSession
            ? {
                ids,
                light: true,
                ...(lightPages ? { pages: true } : {}),
                full: ids.filter((id) => whole.has(id)),
                ...(relayPieces ? { pieces: true } : {}),
              }
            : { ids },
        ),
      );
      if (answer.instanceId !== relayInstance) throw new Error(relayReplaced);
      const { chats: came, lost } = await withPieces(answer.chats);
      if (generation !== relayGeneration) return null;
      for (const sent of came) {
        // One of which the relay lost a piece shows what was said in it.
        const conversation = lost.has(sent.id) ? lightChat(sent, undefined, true) : sent;
        if (lost.has(sent.id)) whole.delete(sent.id);
        if (!lightSession) {
          fetched.set(conversation.id, conversation);
          continue;
        }
        if (whole.has(conversation.id)) wholes.set(conversation.id, conversation);
        // The merge reads the relay's copy light, but whole where this device recorded work.
        const own = localChat(conversation.id);
        const recorded = own ? workIds(own, lightPages) : new Set<string>();
        fetched.set(
          conversation.id,
          lightChat(conversation, (m) => recorded.has(m.id), lightPages),
        );
      }
      const asked = new Set(ids);
      const rest = (answer.rest ?? []).filter((id) => asked.has(id) && !fetched.has(id));
      if (rest.length && !answer.chats.length)
        throw new Error('The relay sent none of the conversations it was asked for.');
      for (const id of rest) left.add(id);
    }
    if (generation !== relayGeneration) return null;
    let baseChats = new Map(baseline.conversations.map((c) => [c.id, c]));
    // A conversation the relay still holds at the baseline revision is the baseline's own copy.
    const remoteChat = (id: string) =>
      fetched.get(id) ?? (id in relayed.chats ? baseChats.get(id) : undefined);
    // The conversations this poll looks at.
    const movedThere = new Set(fetch);
    const part: string[] = [];
    let sending = 0;
    // A window that holds its conversations light reads each one it looks at whole from its
    // file, so it looks at so many a poll, whatever they hold here.
    let reading = 0;
    for (const id of involved) {
      if (left.has(id)) continue;
      if (movedThere.has(id)) {
        // One the relay names and did not send has nothing to be merged with. Taken for one this
        // device deleted, it would go everywhere, and merged with the baseline's copy it would go over what
        // others wrote in it since. It was deleted meanwhile, as the next poll finds.
        if (!fetched.has(id)) {
          if (baseChats.has(id)) left.add(id);
          continue;
        }
      } else if (sending > uploadBudget || reading >= wholeAtOnce) {
        left.add(id);
        continue;
      } else if (storeLight) reading++;
      else {
        const own = localChat(id);
        if (own && !heldChats.has(id) && !sameData(own, remoteChat(id))) sending += chatSize(own);
      }
      part.push(id);
    }
    if (storeLight) {
      const local = await wholeLocal(part);
      for (const [id, copy] of local.read) read.set(id, copy);
      baseChats = await wholeBase(part);
      localWhole = local.whole;
      if (generation !== relayGeneration) return null;
    }
    // Each conversation as this poll merged it: whole, where `read` has it as the window holds it.
    const merging = (id: string) => (localWhole ? localWhole.get(id) : read.get(id));
    const localMeta = runtime.meta();
    // The Viewer marks each change of its own as it makes it and saves those it has not published
    // with its copy, so the rest of its copy, and its settings when it changed none, hold only what
    // it received: they follow the relay whatever its baseline holds, and never become a conflict
    // copy. A phone closed between saving what a sync took in and saving the baseline that came
    // with it took such chats for its own edits (2026-10-15). Read now, after the requests above,
    // so a change made meanwhile counts as its own.
    const pending = desktop() ? undefined : runtime.pendingChanges?.();
    const own = pending?.chats;
    const merged = mergeInvolved({
      involved: part,
      baseline: baseChats,
      baselineMeta,
      localChat,
      localMeta: own && !pending!.meta ? baselineMeta : localMeta,
      remoteChat,
      remoteMeta,
      options: {
        ...options,
        ...(own ? { received: (id: string) => !own.has(id) } : {}),
        holds: (id, message) => {
          const conversation = runtime!.chat(id);
          return !!conversation && holdsMessage(conversation, message);
        },
      },
    });
    const plan = syncPlan({
      involved: part,
      merged,
      manifest: relayed,
      localChat,
      localMeta,
      remoteChat,
      remoteMeta,
      keepsChoices: relayKeepsChoices,
    });
    // The relay's revisions of what this poll read, with those of what the relay took from it since.
    // Once it refused any of that, its newest too, which name what other devices wrote meanwhile.
    let seen = relayed;
    let newest: Manifest | undefined;
    // Uploads go out in turns of about the upload budget, a conversation larger than that in one
    // of its own, and removals a thousand at a time.
    const { send, held } = await publishable(plan.send);
    heldChats = new Set(held.map((c) => c.id));
    const batches = uploadBatches(send, plan.sizes, uploadBudget);
    const removals: string[][] = [];
    for (let at = 0; at < plan.remove.length; at += 1000)
      removals.push(plan.remove.slice(at, at + 1000));
    const rounds = Math.max(batches.length, removals.length, plan.sendMeta ? 1 : 0);
    const accepted = new Set<string>();
    let metaSent = false;
    let refusals = 0;
    let waits = false;
    // Why an upload failed, and what it carried. What came from the relay is taken in and recorded all
    // the same, as is what it took before: the next poll would take that for changed here since, queue
    // again a message that was sent meanwhile, and take the choice they made for another device's.
    let failed: { error: unknown; sent?: Sent; merged: Own } | undefined;
    let went: Sent | undefined;
    // Whether a conversation changed here otherwise than by its replies.
    const changedHere = (id: string) => {
      const own = merging(id);
      return !!own && !onlyRepliesMoved(baseChats.get(id), own);
    };
    for (let round = 0; round < rounds && !waits; round++) {
      const meta = round === 0 ? plan.sendMeta : undefined;
      let upsert = batches[round] ?? [];
      let remove = removals[round] ?? [];
      let started = performance.now();
      let answer: Manifest | undefined;
      while (!answer) {
        // What moved there since this poll read it waits for the next one, in every upload.
        const { chats: there } = newest ?? seen;
        const stays = (id: string) => there[id] === seen.chats[id];
        upsert = upsert.filter((c) => stays(c.id));
        remove = remove.filter(stays);
        if (!meta && !upsert.length && !remove.length) break;
        const { revision } = newest ?? seen;
        const own = {
          ...(meta ? { meta: localMeta } : {}),
          chats: upsert.filter((c) => changedHere(c.id)).map((c) => merging(c.id)!),
          removed: remove,
        };
        const sent = await sends(own, generation);
        if (generation !== relayGeneration) return null;
        went = sent ?? went;
        started = performance.now();
        let told: Manifest | undefined;
        try {
          [answer, told] = await uploaded({
            revision,
            ...(sent ? { upload: sent.name } : {}),
            ...(meta ? { meta } : {}),
            ...(upsert.length ? { upsert } : {}),
            ...(remove.length ? { remove } : {}),
          });
        } catch (error) {
          const replaced = error instanceof Error && error.message === relayReplaced;
          if (replaced || generation !== relayGeneration) throw error;
          // The relay may have taken it, unless it said otherwise itself: what stands before it answers in
          // its place where that takes long.
          const refused = error instanceof RelayResponseError && error.status < 500;
          if (refused && sent) sent.taken = false;
          // With the copies that this merge made, which this device has yet to take in.
          const merged = {
            ...(meta ? { meta } : {}),
            chats: upsert.filter((c) => changedHere(c.id) || !merging(c.id)),
            removed: remove,
          };
          failed = { error, sent: refused ? undefined : sent, merged };
          waits = true;
          break;
        }
        if (sent) sent.taken = !!answer;
        if (!answer) {
          // Another device wrote first. What this poll read stands, and what it sends goes again. With
          // settings it all waits for the next poll: they belong with the conversations that changed
          // with them, as a message queued as its chat's next model changed does, of which more may
          // have moved or changed since.
          const slow = performance.now() - started >= resendWithin;
          waits = !told || !!meta || slow || ++refusals > resends;
          if (waits) break;
          newest = told;
        }
      }
      if (!answer) continue;
      if (meta) metaSent = true;
      if (newest) {
        const chats = { ...seen.chats };
        for (const { id } of upsert) chats[id] = answer.chats[id];
        for (const id of remove) delete chats[id];
        seen = { ...seen, chats };
        newest = answer;
      } else seen = answer;
      // When each conversation's next turn comes. Its share of this upload's time is by size.
      const ended = performance.now();
      const sent = upsert.reduce((sum, c) => sum + (plan.sizes.get(c.id) ?? 0), 0);
      for (const { id } of upsert) {
        const size = plan.sizes.get(id) ?? 0;
        const share = ((ended - started) * size) / (sent || 1);
        publishedAt.set(id, ended);
        publishTurns.set(
          id,
          Math.max(ended + publishShare * share, started + (size / publishRate) * 1000) - turnSlack,
        );
      }
      for (const id of remove) {
        publishedAt.delete(id);
        publishTurns.delete(id);
      }
      for (const id of [...upsert.map((c) => c.id), ...remove]) accepted.add(id);
    }
    published = true;
    syncNotice = heldNotice(held);
    // What other devices wrote meanwhile is yet to be read, and the baseline does not name it.
    const last = newest ?? seen;
    const written = newest ? Object.keys(newest.chats) : [];
    const behind =
      !!newest &&
      (seen.metaRevision !== newest.metaRevision ||
        written.length !== Object.keys(seen.chats).length ||
        written.some((id) => last.chats[id] !== seen.chats[id]));
    // What the relay did not take is tried again on the next poll: conversations whose images may
    // reach it later, and what is refused still.
    const unsent = [...held, ...send.filter((c) => !accepted.has(c.id))];
    const unremoved = plan.remove.filter((id) => !accepted.has(id));
    const metaUnsent = !!plan.sendMeta && !metaSent;
    // What this poll did not look at still counts as changed here, where it did.
    const here = new Set(localIds);
    const waiting = [...left].filter((id) => (changes.chats ?? here).has(id));
    if (unsent.length || waiting.length || metaUnsent)
      runtime.restoreUnsynced({
        chats: new Set([...unsent.map((c) => c.id), ...waiting]),
        meta: metaUnsent,
      });
    if (generation !== relayGeneration) return null;
    // The relay now holds every message of what it took, so saves from here on, such as the one
    // applying this sync, leave that work out.
    if (lightSession) {
      const kept = new Set(unsent.map((c) => c.id));
      for (const [id, conversation] of plan.result)
        if (!kept.has(id)) for (const message of messageIds([conversation])) relayHeld.add(message);
    }
    // The merge read this device before the patch went out. A conversation edited here since,
    // such as a reply that finished meanwhile, merges again over that edit, with the copy the
    // merge read as its base, instead of being replaced by the older merge; the result goes out
    // with the next poll.
    const since = new Set<string>();
    // Read whole again first, where this window holds its conversations light.
    const sinceWhole = new Map<string, Conversation>();
    if (storeLight) {
      const edited = [...plan.apply.map((c) => c.id), ...plan.forget].filter((id) => {
        const live = runtime!.chat(id);
        return !!live && !sameData(read.get(id), live);
      });
      if (edited.length) {
        // One the window only read whole, or let go light, since then holds what it held.
        for (const [id, now] of (await wholeLocal(edited)).whole)
          if (!sameData(localWhole?.get(id), now)) sinceWhole.set(id, now);
        if (generation !== relayGeneration) return null;
      }
    }
    const changedSince = (id: string) => {
      if (storeLight) return sinceWhole.get(id);
      const live = runtime!.chat(id);
      const now = live && syncedChat(live);
      return now && !sameData(read.get(id), now) ? now : undefined;
    };
    const again = (id: string, now: Conversation, remote: Conversation | undefined) => {
      const before = merging(id);
      return mergeInvolved({
        involved: [id],
        baseline: new Map(before ? [[id, before]] : []),
        baselineMeta: localMeta,
        localChat: () => now,
        localMeta,
        remoteChat: () => remote,
        remoteMeta: localMeta,
        options: { ...options, newerHere: true },
      }).conversations;
    };
    const apply: Conversation[] = [];
    for (const conversation of plan.apply) {
      const now = changedSince(conversation.id);
      if (!now) {
        apply.push(conversation);
        continue;
      }
      for (const result of again(conversation.id, now, conversation)) {
        apply.push(result);
        since.add(result.id);
      }
    }
    // A conversation deleted elsewhere yields to that deletion, unless it was edited here
    // meanwhile: then, as in any merge, the edit survives as a copy.
    for (const id of plan.forget) {
      const now = changedSince(id);
      if (now)
        for (const result of again(id, now, undefined)) {
          apply.push(result);
          since.add(result.id);
        }
    }
    // So do the settings: a message queued here since would be gone.
    let { applyMeta } = plan;
    const metaNow = applyMeta && runtime.meta();
    if (applyMeta && metaNow && !sameMeta(metaNow, localMeta))
      applyMeta = mergeSince(localMeta, metaNow, applyMeta);
    if (apply.length || plan.forget.length || applyMeta || wholes.size) {
      if (storeLight) {
        for (const conversation of apply) arrived.set(conversation.id, conversation);
        for (const id of plan.forget) arrived.delete(id);
      }
      await runtime.applyChats(apply, plan.forget, applyMeta, wholes);
      if (generation !== relayGeneration) return null;
    }
    // A change other than replies moving on goes into the checkpoint now: after a reload, what
    // this device saved since its checkpoint looks edited here, and merging that with a rewind,
    // retry or archive made elsewhere left a conflict copy of the chat. A Viewer, which a phone
    // may close at any moment, does the same for such a change of its own.
    const structural =
      !!failed?.sent ||
      !!plan.applyMeta ||
      apply.some((c) => !onlyRepliesMoved(merging(c.id), c)) ||
      (!desktop() && (!!plan.sendMeta || send.some((c) => !onlyRepliesMoved(remoteChat(c.id), c))));
    if (since.size) runtime.restoreUnsynced({ chats: since, meta: false });
    // The relay still holds its own copy of what it did not take.
    const result = new Map(plan.result);
    for (const id of [...unsent.map((c) => c.id), ...unremoved]) {
      const remote = remoteChat(id);
      if (remote) result.set(id, remote);
      else result.delete(id);
    }
    // The relay now holds the work of every message here, so a light baseline leaves it out.
    if (lightSession)
      for (const [id, conversation] of result)
        result.set(id, lightChat(conversation, undefined, lightPages));
    // A window that holds its conversations light keeps its baseline so, and hands the whole
    // copies of what changed in it to the checkpoint.
    const lightResult = storeLight
      ? new Map([...result].map(([id, conversation]) => [id, lightChat(conversation)]))
      : result;
    const next: SharedWorkspace = {
      ...(metaUnsent ? remoteMeta : plan.mergedMeta),
      conversations: nextBaselineChats(baseline.conversations, part, lightResult),
    };
    // Of the conversations this poll looked at, those the baseline now holds otherwise. The
    // first poll after a start looks at every one, and the checkpoint is written for those.
    const moved = part.filter((id) => {
      const was = baseChats.get(id);
      const now = result.get(id);
      return !was || !now || (was !== now && !sameData(was, now));
    });
    // What is left is at the revision it was last read at, if it was.
    const chats = { ...seen.chats };
    for (const id of left)
      if (id in baselineChats) chats[id] = baselineChats[id];
      else delete chats[id];
    // This device holds what came with it.
    if (failed?.sent) {
      failed.sent.own = failed.merged;
      checkpointRevision = undefined;
    }
    forgets(went);
    await saveCheckpoint(
      generation,
      next,
      left.size || behind ? 0 : last.revision,
      { chats, metaRevision: seen.metaRevision },
      structural,
      moved,
      storeLight ? result : undefined,
    );
    if (generation !== relayGeneration) return null;
    baseline = next;
    for (const sent of sentUploads) sent.held ||= sent.taken;
    noteBaseline();
    baselineRevision = left.size || behind ? undefined : last.revision;
    baselineChats = chats;
    baselineMetaRevision = seen.metaRevision;
    baselineManifest = !left.size && !behind;
    settledRevision = undefined;
    for (const id of fetched.keys()) caughtUp.add(id);
    leaveForNextPoll(left.size);
    if (failed) throw failed.error;
    return true;
  } finally {
    if (!published) runtime.restoreUnsynced(unpublished);
    runtime.settleUnsynced?.();
  }
}
/** Every conversation this window holds, whole, for a sync that compares them all. */
async function wholeLocalShared(): Promise<SharedWorkspace> {
  const ids = runtime!.chatIds();
  const local = (await wholeLocal(ids)).whole;
  return sharedOf(
    runtime!.meta(),
    ids.flatMap((id) => local.get(id) ?? []),
  );
}
/** The baseline with every conversation whole, for a sync that compares them all. */
async function wholeBaselineShared(): Promise<SharedWorkspace> {
  const ids = baseline.conversations.map((c) => c.id);
  const base = await wholeBase(ids);
  if (base.size !== ids.length) throw new Error(checkpointLost);
  return sharedOf(
    metaOf(baseline),
    ids.flatMap((id) => base.get(id) ?? []),
  );
}
/**
 * Writes the workspace to a file in Downloads through this computer's app, with the bytes of its
 * images. A window that holds its conversations light saves what is unsaved first, and the app
 * writes each conversation as its file holds it.
 */
export async function exportSaved(
  workspace: Record<string, unknown>,
): Promise<{ path: string; missingImages: number }> {
  if (storeLight) await runtime?.flush?.();
  const exported = await invoke<{ path: string; missingImages: number } | string>(
    'export_workspace',
    storeLight ? { workspace, saved: true } : { workspace },
  );
  return exported && typeof exported === 'object'
    ? exported
    : { path: exported ?? '', missingImages: 0 };
}
/**
 * The relay's whole copies of these conversations, for a light connection to show, fork or export
 * one: all of them, or some at a time handed to `each`, so an export never holds every chat whole at
 * once. A conversation the relay lacks is left out. Of one that it lost a part of `each` has what is there
 * and is told so, and nobody else gets it.
 */
export async function readWholeChats(
  ids: string[],
  each?: (chats: Conversation[], lost: ReadonlySet<string>) => void | Promise<void>,
): Promise<Conversation[]> {
  // This computer's files keep them whole, as they were saved, but for what a sync just brought.
  if (storeLight) {
    const found = ids.flatMap((id) => arrived.get(id) ?? []);
    await readStored(
      'read_saved_chats',
      ids.filter((id) => !arrived.has(id)),
      (conversation) => found.push(conversation),
      false,
    );
    await each?.(found, new Set());
    return each ? [] : found;
  }
  if (!relayConnected) throw new Error('Connect to your workspace to read this chat.');
  const generation = relayGeneration;
  if (!each && brokenChat && ids.includes(brokenChat.id)) {
    const chat = brokenChat;
    const { missing } = await relayApi<{ missing: string[] }>('POST', 'v1/pieces/missing', {
      hashes: chat.lacks,
    });
    if (missing.length) throw new MissingPiece(chat);
  }
  const found: Conversation[] = [];
  const wanted = [...ids];
  while (wanted.length) {
    const batch = wanted.splice(0, 1000);
    const answer = chatsAnswerSchema.parse(
      await relayApi<unknown>('POST', 'v1/state/chats', {
        ids: batch,
        ...(relayPieces ? { pieces: true } : {}),
      }),
    );
    if (answer.instanceId !== relayInstance) throw new Error(relayReplaced);
    for (const part of inParts(answer.chats)) {
      const { chats, lost } = await withPieces(part);
      if (generation !== relayGeneration)
        throw new Error('The private workspace connection changed. Try again after pairing.');
      const broken = chats.find((chat) => lost.has(chat.id));
      if (each) await each(chats, lost);
      else if (broken) throw new MissingPiece(broken);
      else found.push(...chats);
    }
    const asked = new Set(batch);
    const sent = new Set(answer.chats.map((c) => c.id));
    const rest = (answer.rest ?? []).filter((id) => asked.has(id) && !sent.has(id));
    if (rest.length && !answer.chats.length)
      throw new Error('The relay sent none of the conversations it was asked for.');
    wanted.unshift(...rest);
  }
  return found;
}
/**
 * A browser's workspace export, as indented JSON with its images' bytes inline. A light connection
 * puts each conversation's work back from the relay's whole copy, some at a time; one the
 * relay lacks, such as a new one not synced yet, is exported as this device holds it. `missing` counts the
 * images that nobody has, and `lost` has the titles of the chats of which the relay lost a part.
 */
export async function browserExport(
  copy: Workspace,
): Promise<{ blob: Blob; missing: number; lost: string[] }> {
  const { conversations, ...rest } = copy;
  let missing = 0;
  const incomplete: string[] = [];
  const chunks: Blob[] = [];
  const done = new Set<string>();
  const write = async (list: Conversation[]) => {
    if (!list.length) return;
    missing += await portableWorkspace({ conversations: list });
    const parts: string[] = [];
    for (const conversation of list) {
      parts.push(
        `${done.size ? ',\n' : ''}    ${JSON.stringify(conversation, null, 2).replaceAll('\n', '\n    ')}`,
      );
      done.add(conversation.id);
    }
    chunks.push(new Blob(parts));
  };
  if (lightSession) {
    const local = new Map(conversations.map((c) => [c.id, c]));
    await readWholeChats([...local.keys()], async (wholes, lost) => {
      incomplete.push(...wholes.filter(({ id }) => lost.has(id)).map(({ title }) => title));
      const found = messagesById(wholes);
      await write(
        wholes.flatMap((whole) => {
          const own = local.get(whole.id);
          return own ? [restoreChat(own, (id) => found.get(id))] : [];
        }),
      );
    });
    await write(conversations.filter((c) => !done.has(c.id)));
  } else await write(conversations);
  const head = JSON.stringify({ ...rest, conversations: [] }, null, 2).replace(/\[\]\n}$/, '[\n');
  return {
    blob: new Blob([head, ...chunks, done.size ? '\n  ]\n}' : ']\n}'], {
      type: 'application/json',
    }),
    missing,
    lost: incomplete,
  };
}
/**
 * Writes the merge baseline and the revisions it came from for the next start of the app, at
 * most once per interval unless `now`, for a change other than replies moving on. Call before
 * advancing the baseline in memory, so a failed write leaves the next poll to try again.
 * `revision` is 0, older than the relay's, while there are conversations left to look at.
 * `manifest` is left out when the relay reported no per-conversation revisions, so the next start
 * asks for them instead of trusting an empty list. `changed` names the conversations `base` holds
 * otherwise than the baseline before it, or is left out when any may differ. `base` holds every upload
 * that the relay said it took.
 */
async function saveCheckpoint(
  generation: number,
  base: SharedWorkspace,
  revision: number,
  manifest?: { chats: Record<string, number>; metaRevision: number },
  now = false,
  changed?: Iterable<string>,
  // Where `base` is light: the conversations that changed, whole, for the write to send.
  wholes?: Map<string, Conversation>,
): Promise<void> {
  // Noted whether or not this call writes, so the write that comes carries them.
  if (changed === undefined) checkpointStale = undefined;
  else if (checkpointStale) for (const id of changed) checkpointStale.add(id);
  if (wholes && changed === undefined) {
    // Any may differ, so the write sends every one of them.
    checkpointWholes.clear();
    for (const [id, whole] of wholes) checkpointWholes.set(id, whole);
  } else if (wholes)
    for (const id of changed ?? []) {
      const whole = wholes.get(id);
      if (whole) checkpointWholes.set(id, whole);
      else checkpointWholes.delete(id);
    }
  if (!runtime || (revision && revision === checkpointRevision)) return;
  // Whole copies waiting for the write are in memory until it comes: a sync that reads hundreds
  // of conversations, a part with each poll, writes as it goes.
  if (wholes && (checkpointStale?.size ?? checkpointWholes.size) > wholeAtOnce) now = true;
  if (!now && checkpointSavedAt && Date.now() - checkpointSavedAt < CHECKPOINT_INTERVAL) return;
  // Everything the checkpoint holds must already be in the saved workspace: after a crash, an
  // older saved copy would otherwise win the next merge against the relay's newer one.
  await runtime.flush?.();
  if (generation !== relayGeneration) return;
  const checkpoint = {
    url: relayUrl,
    instanceId: relayInstance,
    base,
    ...(manifest ? { revisions: { revision, ...manifest } } : {}),
  };
  const lacking = (sent: Sent) => !sent.taken;
  // A window that holds its conversations light writes them from the whole copies kept for
  // that, whoever asks for the write: its baseline's own would take their work out of the file.
  if (desktop()) await writeCheckpoint(checkpoint, storeLight);
  else if (browserScope) {
    const key = `${browserScopeKey(browserScope)}:sync`;
    const store = await workspaceStore();
    const entries: [string, string][] = [
      [key, JSON.stringify(checkpoint)],
      [sentKey(browserScope), JSON.stringify(sentUploads.filter(lacking))],
    ];
    await store.put(entries, () => generation === relayGeneration);
  }
  if (generation !== relayGeneration) return;
  sentUploads = sentUploads.filter(lacking);
  checkpointRevision = revision;
  checkpointSavedAt = Date.now();
}
/** Writes the checkpoint through this computer's app: what changed, or everything. */
async function writeCheckpoint(
  checkpoint: {
    url: string;
    instanceId: string;
    base: SharedWorkspace;
    revisions?: CheckpointRevisions;
  },
  // Whether `base` holds its conversations light, with those to write in `checkpointWholes`.
  light = false,
): Promise<void> {
  const stale = checkpointStale;
  // Changes that arrive while this write runs belong to the next one.
  checkpointStale = new Set();
  try {
    const { conversations, ...meta } = checkpoint.base;
    const head = { value: { ...checkpoint, base: meta }, order: conversations.map((c) => c.id) };
    if (light) {
      // Every conversation of a baseline the file knows nothing of yet, or those that changed.
      const ids = stale ? conversations.filter((c) => stale.has(c.id)) : conversations;
      const chats = ids.map((c) => checkpointWholes.get(c.id));
      if (chats.some((chat) => !chat)) throw loseCheckpoint();
      try {
        await sendCheckpoint(head, chats as Conversation[], true);
      } catch (error) {
        throw String(error).includes(needsWholeCheckpoint) ? loseCheckpoint() : error;
      }
      // The file now holds them. Those of conversations the window holds whole stay, so that a
      // reply at work in a long chat does not have its baseline read from the file again with
      // each poll; they share what did not change with the copies the window syncs from.
      const waiting = checkpointStale;
      for (const id of [...checkpointWholes.keys()])
        if (!waiting?.has(id) && !runtime?.wholeHere?.(id)) checkpointWholes.delete(id);
      baselineSaved = true;
      return;
    }
    if (stale && !callsUsePostMessage()) {
      try {
        await sendCheckpoint(
          head,
          conversations.filter((c) => stale.has(c.id)),
          true,
        );
        return;
      } catch (error) {
        if (!String(error).includes(needsWholeCheckpoint)) throw error;
      }
    }
    // Everything. One call carries a small checkpoint as it always did.
    if (!(await sendCheckpoint(head, conversations, false)))
      await invoke('save_sync_state', { value: checkpoint });
  } catch (error) {
    if (light && String(error).includes(checkpointLost)) {
      // The baseline was given up, and the next sync starts from none.
    } else if (light && stale) {
      // The same conversations go with the next write: the file completes the rest either way.
      for (const id of checkpointStale ?? []) stale.add(id);
      checkpointStale = stale;
    } else checkpointStale = undefined; // Nothing is known about the file after a failed write.
    throw error;
  }
}
/**
 * Sends a checkpoint write: `head`, the checkpoint without its conversations with the order of
 * them all, and `chats`, those to write anew. More than one call can carry goes ahead a few
 * megabytes at a time, under a name the write then gives (src/lib/saved-parts.ts). `patch` says
 * the file completes the write, whose conversations are then written from the bytes their parts
 * keep; without it, returns `false` when one call carries everything, for the caller to send.
 */
async function sendCheckpoint(
  head: { value: Record<string, unknown>; order: string[] },
  chats: Conversation[],
  patch: boolean,
): Promise<boolean> {
  const save = crypto.randomUUID();
  const sent = await sendAhead(chatChunks(chats, { keep: patch }), (chunk) =>
    invoke('stage_sync_state_chats', aheadArguments(save, chunk, callsUsePostMessage())),
  );
  if (sent.ahead)
    await invoke(
      'save_sync_state',
      callsUsePostMessage()
        ? { ...head, upsert: [], staged: save }
        : joinBytes(jsonWith({ ...head, staged: save }, [['upsert', ['[]']]])),
    );
  else if (!patch) return false;
  else
    await invoke(
      'save_sync_state',
      joinBytes(jsonWith(head, [['upsert', sent.only?.list ?? ['[]']]])),
    );
  return true;
}
// Settles when the poll under way ends, so a change that must go out at once can follow it.
let pollDone: Promise<void> = Promise.resolve();
// Whether the app answers the other devices through the relay this window is connected to: one
// whose chats the app syncs.
const answersHere = () => appAnswers && appSyncs;
// The heartbeat sent beside the polls, one at a time, so a slow relay never piles them up: by a
// poll while an earlier one still syncs, and when what it says of Monitors changed.
let heartbeating: Promise<unknown> | undefined;
function beat() {
  heartbeating ??= relayTail(relayGeneration)
    .catch(() => null)
    .finally(() => (heartbeating = undefined));
}
/**
 * Polls once the poll under way, if any, has ended: that one may have read this device before
 * the change it is called for, such as the end of a reply.
 */
export async function pollRelayNow(): Promise<Presence[] | null> {
  if (relayBusy) await pollDone;
  return pollRelay(true);
}
/** `urgent` publishes what changed here without waiting for a conversation's turn. */
export async function pollRelay(urgent = false): Promise<Presence[] | null> {
  if (!relayConnected || !runtime) return null;
  // A sync longer than a poll still tells the relay this computer is here: the relay counts a
  // computer whose heartbeat is 15 seconds old as offline and refuses work for it, which made
  // the VPS host read as offline while it saved a large workspace (requested 2026-10-11). A
  // browser takes no work, so it waits for its sync as before. So does a window whose app answers
  // the other devices, which tells the relay by itself.
  if (relayBusy) {
    if (desktop() && !answersHere()) beat();
    return null;
  }
  const generation = relayGeneration;
  relayBusy = true;
  let done = () => {};
  pollDone = new Promise<void>((resolve) => (done = resolve));
  // Whether this poll got as far as its heartbeat, which a failed sync otherwise still sends.
  let tailed = false;
  const tail = () => {
    tailed = true;
    return relayTail(generation);
  };
  try {
    if (!desktop() && Date.now() - browserSessionCheckedAt >= 60_000) {
      if (!(await resumeBrowserRelay()))
        throw new Error('Pair this device again to restore its server connection.');
    }
    if (desktop() && appSyncs) {
      // What changed here reaches the app's files first, for its sync to send it at once.
      if (urgent) await runtime.flush?.();
      const outcome = await appPoll(urgent);
      if (generation !== relayGeneration) return null;
      if (!outcome) {
        // The relay no longer has per-conversation revisions: this window syncs from none.
        appSyncs = false;
        resetBaseline(emptyShared());
      } else {
        await runtime.adoptSynced?.(outcome.changed, outcome.removed, outcome.meta);
        return await tail();
      }
    }
    const options = desktop()
      ? { deadRun: (c: Conversation, m: Message) => deadRunHere(runtime!.fleet(), c, m) }
      : undefined;
    const incremental = await syncIncremental(generation, options, urgent);
    if (incremental === null) return null;
    if (incremental) return await tail();
    // The whole-state path compares whole chats, which a light connection does not hold.
    if (lightSession) throw new Error(lightRelayGone);
    // Syncing copies, compares and saves the whole workspace, which stalls the page, so once a
    // poll leaves both sides equal, later ones only ask whether the relay moved. A reply running
    // here counts each of its events as a change, so its progress still goes out every poll,
    // while a reply waiting on a long tool call stops costing anything. Asking for the revision
    // first also keeps a publishing poll from downloading the baseline it already holds.
    const revision = runtime.revision?.();
    const settled =
      revision !== undefined && revision === settledRevision && baselineRevision !== undefined;
    let unchanged = false;
    // Whether the relay still holds exactly `baseline`, so no download is needed to merge.
    let held = false;
    if (baselineRevision !== undefined && revisionEndpoint) {
      const probe = await relayRaw('GET', 'v1/state/revision');
      noteImageStore(probe);
      if (probe.status !== 200 && probe.status !== 404)
        throw new Error(probe.body?.error ?? `Relay request failed (${probe.status}).`);
      if (
        probe.status === 200 &&
        typeof probe.body?.instanceId === 'string' &&
        typeof probe.body.revision === 'number'
      ) {
        if (probe.body.instanceId !== relayInstance) throw new Error(relayReplaced);
        held = probe.body.revision === baselineRevision;
        unchanged = settled && held && runtime.revision?.() === revision;
      } else revisionEndpoint = false;
    }
    let fetched: RelayState | undefined;
    if (!unchanged && !held) {
      fetched = await relayApi<RelayState>('GET', 'v1/state');
      if (fetched.instanceId !== relayInstance) throw new Error(relayReplaced);
      // Relays without v1/state/revision send the revision with the whole state.
      unchanged =
        settled && fetched.revision === baselineRevision && runtime.revision?.() === revision;
    }
    // A window that holds its conversations light reads every one of them whole for this path,
    // and the baseline's copies with them, once a poll has something to compare: a relay without
    // a manifest compares everything.
    const light = storeLight && !unchanged;
    const wholeBaseline = light ? await wholeBaselineShared() : baseline;
    const shared = async () => (light ? wholeLocalShared() : runtime!.shared());
    // The revision probe proved the relay holds the baseline, so this poll merges against the
    // copy already in memory rather than downloading and validating the same data again.
    if (held && !unchanged && baselineRevision !== undefined)
      fetched = {
        instanceId: relayInstance,
        revision: baselineRevision,
        workspace: wholeBaseline,
      };
    // Verify the workspace first, then publish the viewed chat before a
    // completion checkpoint can enqueue push.
    await publishNotificationView();
    if (generation !== relayGeneration) return null;
    if (fetched && !unchanged) {
      let remote = fetched;
      // The relay's own copy of the baseline was validated when this device accepted it.
      let remoteShared: SharedWorkspace | undefined =
        remote.workspace === wholeBaseline ? wholeBaseline : undefined;
      // Read the revision and this device's data together, so a change that lands between them
      // cannot leave the poll reporting that both sides are equal without having sent it. The
      // same read covers every change marked so far: those marked while this sync runs are not
      // in it and wait for the next poll, and a sync that fails hands the covered ones back.
      const before = runtime.revision?.();
      const covered = runtime.takeUnsynced();
      let coveredPublished = false;
      try {
        // A conversation naming images the relay cannot take yet goes out as the relay last had
        // it and waits here, as on the incremental path, while everything else syncs.
        const { outgoing: start, held: waiting } = await holdImageChats(
          await shared(),
          wholeBaseline,
        );
        const kept = relayKeepsChoices ? (own: Conversation[]) => own : asHeld;
        let accepted: SharedWorkspace | undefined;
        let acceptedRevision: number | undefined;
        let acceptedManifest: Record<string, unknown> | undefined;
        for (let attempt = 0; attempt < 4; attempt++) {
          remoteShared ??= sharedSchema.parse(remote.workspace);
          const merged = mergeShared(wholeBaseline, start, remoteShared, options);
          // An older relay or app drops auto-compaction defaults, app sessions, folder icons,
          // account colors, snoozes, pins, the sidebar's order, comparisons and queued messages.
          // This device keeps its own and sends them with its next other change, instead of
          // writing them back after every write there. So it is with when a conversation's settings
          // were chosen.
          const unsent = {
            ...merged,
            conversations: kept(merged.conversations, remoteShared.conversations),
            ...(!remote.workspace.autoCompactDefaults && merged.autoCompactDefaults
              ? { autoCompactDefaults: undefined }
              : {}),
            ...(!remote.workspace.appSessions && merged.appSessions
              ? { appSessions: undefined }
              : {}),
            ...(!remote.workspace.folderIcons && merged.folderIcons
              ? { folderIcons: undefined }
              : {}),
            ...(!remote.workspace.accountColors && merged.accountColors
              ? { accountColors: undefined }
              : {}),
            ...(!remote.workspace.snoozes && merged.snoozes ? { snoozes: undefined } : {}),
            ...(!remote.workspace.pins && merged.pins ? { pins: undefined } : {}),
            ...(!remote.workspace.sidebarOrder && merged.sidebarOrder
              ? { sidebarOrder: undefined }
              : {}),
            ...(!remote.workspace.comparisons && merged.comparisons
              ? { comparisons: undefined }
              : {}),
            ...(!remote.workspace.queuedMessages && merged.queuedMessages
              ? { queuedMessages: undefined }
              : {}),
          };
          const mergedJson = JSON.stringify(unsent);
          if (mergedJson === JSON.stringify(remote.workspace)) {
            accepted = unsent;
            acceptedRevision = remote.revision;
            break;
          }
          const response = await relayRaw('PUT', 'v1/state', {
            revision: remote.revision,
            workspace: merged,
          });
          if (response.status === 409 && response.body?.code !== 'workspace_changed') {
            remote = response.body;
            remoteShared = undefined;
            continue;
          }
          if (response.status === 413) throw new Error(tooLarge);
          if (response.status !== 200)
            throw new Error(response.body?.error ?? 'Workspace sync failed.');
          // The relay stores what it accepted, so its answer is usually this poll's own data,
          // already validated. Validate it again only when an older relay left something out.
          const echoed = JSON.stringify(response.body.workspace) === mergedJson;
          accepted = echoed ? unsent : sharedSchema.parse(response.body.workspace);
          acceptedRevision = response.body.revision;
          acceptedManifest = response.body;
          break;
        }
        if (!accepted) throw new Error('Workspace is changing quickly. Sync will retry shortly.');
        accepted = {
          ...accepted,
          conversations: kept(accepted.conversations, start.conversations),
        };
        coveredPublished = true;
        // Their images may reach the relay later, so they are tried again on the next poll.
        syncNotice = heldNotice(waiting);
        if (waiting.length)
          runtime.restoreUnsynced({ chats: new Set(waiting.map((c) => c.id)), meta: false });
        if (generation !== relayGeneration) return null;
        // Nothing arrives when the relay holds exactly what this poll sent.
        const sent = sameShared(accepted, start);
        if (!sent) {
          const current = await shared();
          const merged = mergeShared(start, current, accepted, { ...options, newerHere: true });
          if (storeLight) {
            arrived.clear();
            for (const conversation of merged.conversations)
              arrived.set(conversation.id, conversation);
          }
          await runtime.apply(merged);
          if (generation !== relayGeneration) return null;
        }
        // As on the incremental path, a change that arrived other than replies moving on goes
        // into the checkpoint now.
        const sentChats = new Map(start.conversations.map((c) => [c.id, c]));
        const structural =
          !sent &&
          (!sameShared({ ...accepted, conversations: [] }, { ...start, conversations: [] }) ||
            accepted.conversations.some((c) => !onlyRepliesMoved(sentChats.get(c.id), c)));
        // A relay with per-conversation revisions reports them here too, so the next poll can
        // publish and take in only what moved. An older one reports none and keeps this path.
        const reported = z
          .object({
            metaRevision: z.number().int().nonnegative(),
            chatRevisions: z.record(z.string(), z.number().int().nonnegative()),
          })
          .safeParse(acceptedManifest ?? remote);
        // Local data is saved before the merge checkpoint advances, so failed writes remain
        // recoverable, and the checkpoint is rewritten at intervals rather than every poll.
        await saveCheckpoint(
          generation,
          accepted,
          acceptedRevision!,
          reported.success
            ? { chats: reported.data.chatRevisions, metaRevision: reported.data.metaRevision }
            : undefined,
          // A light baseline is completed from the file, which must hold all of this one.
          structural || storeLight,
          undefined,
          storeLight ? new Map(accepted.conversations.map((c) => [c.id, c])) : undefined,
        );
        if (generation !== relayGeneration) return null;
        baseline = storeLight
          ? { ...accepted, conversations: lightBaseline(accepted.conversations) }
          : accepted;
        if (storeLight) {
          checkpointWholes.clear();
          checkpointStale = new Set();
          baselineSaved = true;
        }
        noteBaseline();
        baselineRevision = acceptedRevision;
        if (reported.success) {
          baselineChats = reported.data.chatRevisions;
          baselineMetaRevision = reported.data.metaRevision;
        }
        baselineManifest = reported.success;
        // Both sides are equal when the relay holds what was sent and nothing changed since, and
        // nothing waits here for its images.
        settledRevision =
          sent && !waiting.length && runtime.revision?.() === before ? before : undefined;
      } finally {
        if (!coveredPublished) runtime.restoreUnsynced(covered);
        runtime.settleUnsynced?.();
      }
    }
    return await tail();
  } catch (error) {
    // A computer whose sync failed is still here and still takes its work, unless the relay it
    // paired with was replaced. A browser's failure can be its session ending, which a request
    // made now would only confuse.
    const replaced = error instanceof Error && error.message === relayReplaced;
    if (desktop() && !tailed && !replaced && !answersHere() && generation === relayGeneration)
      await tail().catch(() => null);
    throw error;
  } finally {
    relayBusy = false;
    done();
  }
}
// This start of the app, which its heartbeats name.
let appStart: Promise<string | undefined> | undefined;
const thisStart = () =>
  (appStart ??= appSession().then(
    (session) => session?.id,
    () => undefined,
  ));
const heardDevicesSchema = z.object({
  peers: z.array(z.custom<Presence>((peer) => typeof peer === 'object' && !!peer)),
  work: z.array(deviceWorkSchema),
});
/** How the relay knew the computers at the last heartbeat, and when that was. */
let peersHeard: { at: number; peers: Presence[] } = { at: 0, peers: [] };
/** The live account readings the other computers' heartbeats brought. */
function hearPeers(presence: Presence[]) {
  peersHeard = { at: Date.now(), peers: presence };
  for (const peer of presence) {
    if (!peer.online || peer.environmentId === runtime?.installation.id) continue;
    for (const update of peer.accountUpdates ?? [])
      receiveAccountUpdate(update, peer.environmentId);
  }
}
/** Presence, live account readings from other computers, and any work this host must claim. */
async function relayTail(generation: number): Promise<Presence[] | null> {
  if (!runtime) return null;
  // This computer's app tells the relay that it is here and does what the other devices ask. It is
  // asked after each sync, so that what another computer says of a chat comes after the chats.
  if (answersHere()) {
    const awaiting = monitoringHere();
    monitoringTold = awaiting.join();
    const { peers, work } = heardDevicesSchema.parse(
      await invoke<unknown>('relay_devices', { awaiting }),
    );
    if (generation !== relayGeneration) return null;
    appWork = work;
    hearPeers(peers);
    return peers;
  }
  {
    const connections = Object.entries(runtime.statuses()).map(([connectionId, s]) => ({
      connectionId,
      installed: s.installed,
      auth: s.auth,
      detail: s.detail,
      version: s.version,
    }));
    const start = await thisStart();
    const monitoring = monitoringHere();
    monitoringTold = monitoring.join();
    const presence = await relayApi<Presence[]>('POST', 'v1/heartbeat', {
      environmentId: runtime.installation.id,
      ...(desktop()
        ? {
            features: runtime.installation.server ? ['signIn', 'server'] : ['signIn'],
            // It sends the messages every device queues for the chats it runs.
            queues: true,
            // It answers about its folders' git repositories.
            repositories: true,
            // It takes what is written to a sub-agent of its chats.
            subAgents: true,
            ...(monitoring.length ? { monitoring } : {}),
            ...(start ? { start } : {}),
          }
        : {}),
      connections,
      running: desktop() ? [...runtime.localRuns(), ...workerRuns.keys(), ...jobsToResume] : [],
      accountUpdates: accountHeartbeat(),
    });
    if (generation !== relayGeneration) return null;
    hearPeers(presence);
    const jobs = desktop() ? await relayApi<RelayJob[]>('GET', 'v1/jobs') : [];
    for (const job of jobs)
      if (!workerRuns.has(job.id)) {
        workerRuns.set(job.id, job);
        void executeJob(job);
      }
    for (const runId of jobsToResume) void resumeJob(runId, generation);
    return presence;
  }
}
export async function resolveRelaySettings(): Promise<string> {
  if (!runtime || !relayConnected) throw new Error('Connect to the relay first.');
  const generation = relayGeneration;
  const currentSession = () => {
    if (generation !== relayGeneration || !relayConnected)
      throw new Error('The private workspace connection changed. Try again after pairing.');
  };
  while (relayBusy) await new Promise((resolve) => setTimeout(resolve, 100));
  currentSession();
  relayBusy = true;
  try {
    let backup: string;
    if (desktop()) backup = (await exportSaved(runtime.workspace())).path;
    else {
      if (!browserScope) throw new Error('Pair this device with your private workspace first.');
      const key = `${browserScopeKey(browserScope)}:backup`;
      const store = await workspaceStore();
      await store.put(
        [[key, JSON.stringify(runtime.workspace())]],
        () => generation === relayGeneration && relayConnected,
      );
      backup = 'this browser’s local backup';
    }
    currentSession();
    const answer = await relayRaw('GET', 'v1/state/meta');
    // A relay without that route sends everything.
    const { fleet } =
      answer.status === 404
        ? sharedMetaSchema.parse((await relayApi<WholeState>('GET', 'v1/state')).workspace)
        : metaAnswerSchema.parse(answer.body).meta;
    currentSession();
    await runtime.apply({ ...sharedWorkspace(runtime.workspace()), fleet });
    // The resolved workspace still has to reach the relay.
    settledRevision = undefined;
    return backup;
  } finally {
    relayBusy = false;
  }
}
async function localCall(
  method: RelayJob['method'],
  args: Record<string, unknown>,
  onEvent?: (event: RunEvent) => void,
  // Another device asked for this work through the relay, whose request this window publishes.
  job = false,
): Promise<any> {
  if (!desktop())
    throw new Error('Choose a connected computer to run its agents from this device.');
  if (method === 'run') {
    const { runId } = args.request as RunRequest;
    const channel = replyFeeds.open(runId, onEvent ?? (() => {}));
    ownRuns.add(runId);
    try {
      return await invoke('run_agent', { ...args, ...(job ? { job } : {}), onEvent: channel });
    } finally {
      replyFeeds.close(runId, channel);
      ownRuns.delete(runId);
    }
  }
  if (method === 'undoFiles') {
    const owner = runtime;
    const result = await invoke<UndoResult>('undo_files', args);
    // How the app marked each reply, or that everything of this one is undone, from one before it said.
    const marks = undoneMarks(result, args.runId as string);
    if (marks.length && owner && runtime === owner) {
      const shared = sharedWorkspace(owner.workspace());
      const conversation = shared.conversations.find((c) => c.id === args.conversationId);
      let marked = false;
      for (const mark of marks) {
        const message = conversation?.messages.find((m) => m.runId === mark.runId);
        if (message) marked = markUndone(message, mark) || marked;
      }
      if (conversation && marked) {
        conversation.historyRevision = (conversation.historyRevision ?? 0) + 1;
        conversation.updatedAt = new Date().toISOString();
        await owner.apply(shared);
      }
    }
    return result;
  }
  if (method === 'release')
    return invoke('release_conversation', {
      conversationId: args.conversationId,
      closed: args.closed === true,
    });
  if (method === 'signIn') return hostSignIn(args, onEvent);
  if (method === 'signInCode') {
    // Only a sign-in still waiting here, for the connection the code was sent for.
    const waiting = z.array(signInViewSchema).parse(await invoke('sign_ins'));
    if (!waiting.some((view) => view.id === args.id && view.connectionId === args.connectionId))
      throw new Error('This sign-in has ended. Open sign-in to start again.');
    return invoke('sign_in_code', { id: args.id, code: args.code });
  }
  if (method === 'toolOutputModelViews')
    return hostModelViews({
      runId: String(args.runId),
      toolId: String(args.toolId),
      index: Number(args.index),
    });
  const commands = {
    models: 'list_models',
    usage: 'read_usage',
    account: 'manage_account',
    title: 'generate_title',
    folderIcon: 'generate_folder_icon',
    folders: 'list_folders',
    context: 'read_context',
    mentions: 'search_mentions',
    mcp: 'manage_mcp',
    plugins: 'manage_plugins',
    nativeInstructions: 'read_native_instructions',
    liveOutput: 'read_live_output',
    toolOutput: 'read_tool_output',
    toolOutputImage: 'read_tool_output_image',
    toolOutputModel: 'read_tool_output_model',
    toolOutputTable: 'read_tool_output_table',
    toolOutputDocument: 'read_tool_output_document',
    toolOutputFile: 'read_tool_output_file',
    answer: 'answer_question',
    elicitation: 'manage_elicitation',
    steer: 'steer_run',
    screens: 'manage_screen',
    repository: 'manage_repository',
    pulls: 'manage_pulls',
    project: 'read_project',
    memories: 'manage_memories',
    contextFiles: 'manage_context_files',
    stopWork: 'stop_background_work',
    tellAgent: 'tell_sub_agent',
    untellAgent: 'take_back_told',
    goOn: 'go_on_after_stop',
  };
  return invoke(commands[method], args);
}
// How often a request is asked how it goes, and how often at least while the relay is away.
const lookEvery = 700;
const lookAtLeast = 5_000;
// How long the relay may stay away from a request it did not confirm: it may have come there all the same.
const unconfirmed = 5_000;
// How long the relay hears nothing of a computer before nobody waits for that one any more, as it counts
// itself (`expire` in relay/server.ts).
const silentFor = 45_000;
// How long a computer takes at most to tell a relay that started again what it was asked.
const toldAnew = 5_000;
const pause = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
/**
 * A request the relay does not know any more, and which its computer, which is there, does not run: it
 * ended meanwhile, or never came there. `taken`: that computer had it before.
 */
export class LostRequestError extends Error {
  constructor(readonly taken: boolean) {
    super(
      taken
        ? 'The relay started again meanwhile, and what became of this is not known. Look on the other computer before you try again.'
        : unreachedError,
    );
  }
}
// The requests of this device whose Stop the relay took, which it may forget before their computer hears.
const stoppedRuns = new Set<string>();
/** Whether a computer names this among what it runs, as the relay last heard. */
const runsElsewhere = (id: string) =>
  peersHeard.peers.some((peer) => peer.online && peer.running.includes(id));
/**
 * Asks the computer that has the account or the folder for something, and follows that until it ends.
 *
 * Only that computer says how it ended (src-tauri/core/src/devices/routed.rs, whose rules these are). The
 * relay keeps requests in memory alone, so one that starts again, as each of its updates has it do, knows
 * none of them, and a phone loses its network all the time. While nobody answers nothing is known of a
 * request, which is looked for until the relay is back. What that does not know then the other computer
 * says: it names all it runs in each heartbeat, and tells the relay anew what it was asked.
 */
async function routed<T>(
  method: RelayJob['method'],
  args: Record<string, unknown>,
  connectionId?: string,
  onEvent?: (event: RunEvent) => void,
  id: string = crypto.randomUUID(),
): Promise<T> {
  const target = remoteTarget(
    connectionId,
    method === 'folders' || method === 'screens' || method === 'repository'
      ? (args.environmentId as string)
      : undefined,
  );
  if (!target) return localCall(method, args, onEvent);
  if (!relayConnected || !runtime)
    throw new Error('Connect this environment to the relay to use a remote account.');
  const generation = relayGeneration;
  const currentSession = () => {
    if (generation !== relayGeneration || !relayConnected)
      throw new Error('The private workspace connection changed. This request was not replayed.');
  };
  // Optional notice reads must not prevent disconnecting. Session guards discard
  // their late results; credit redemption and other work still block a switch.
  remoteRuns.set(id, !workspaceNoticeRead(method, args));
  try {
    // Publish the conversation and its pinned connection before the target claims its work.
    if (
      method === 'run' ||
      method === 'folders' ||
      method === 'context' ||
      method === 'mentions' ||
      method === 'mcp' ||
      method === 'plugins' ||
      method === 'undoFiles' ||
      method === 'nativeInstructions' ||
      method === 'signIn' ||
      // A chat goes on with the account and the model chosen here.
      method === 'goOn'
    ) {
      while (relayBusy) await new Promise((resolve) => setTimeout(resolve, 100));
      await pollRelay(appSyncs);
    }
    currentSession();
    const began = Date.now();
    // Whether the relay said that it has the request, and that its computer took it.
    let confirmed = false;
    let taken = false;
    try {
      const source = runtime.installation.id;
      await relayApi('POST', 'v1/jobs', { id, source, target, method, args });
      confirmed = true;
    } catch (error) {
      // It may have come there all the same, which shows below.
      if (!relayIsAway(error)) throw error;
    }
    let previous: string[] = [];
    // Since when the relay answers without a break, and how long until it is asked again.
    let there = Date.now();
    let wait = lookEvery;
    // Since when it does not know the request, and the last heartbeat of its computer since that did not
    // name it, of how many.
    let unknown: { since: number; beat: number; without: number } | undefined;
    for (;;) {
      currentSession();
      let job: RelayJob | undefined;
      try {
        job = await relayApi<RelayJob>('GET', `v1/jobs/${id}`);
      } catch (error) {
        currentSession();
        if (relayIsAway(error)) {
          if (!confirmed && Date.now() - began >= unconfirmed) throw error;
          await pause(wait);
          wait = Math.min(wait * 2, lookAtLeast);
          there = Date.now();
          unknown = undefined;
          continue;
        }
        if (!(error instanceof RelayResponseError) || error.status !== 404) throw error;
        if (!confirmed) throw new LostRequestError(taken);
      }
      currentSession();
      confirmed = true;
      wait = lookEvery;
      // The relay does not know it, or gave it up for its computer, which it did not hear for a while: it
      // may itself have been what was away.
      if (!job || job.silent) {
        unknown ??= { since: Date.now(), beat: 0, without: 0 };
        const heard = peersHeard.at >= unknown.since;
        const peer = heard
          ? peersHeard.peers.find((p) => p.environmentId === target && p.online)
          : undefined;
        if (peer?.running.includes(id)) {
          taken = true;
          unknown.without = 0;
        } else {
          if (peer && peer.seenAt !== unknown.beat) {
            unknown.beat = peer.seenAt;
            // One heartbeat may have been written just before the request came there.
            if (++unknown.without > 1) throw new LostRequestError(taken);
          }
          // A relay that gave it up waited as long already, unless it was away from here too.
          const since = heard && !peer && job ? there : unknown.since;
          if (Date.now() - since >= silentFor)
            throw new Error(
              job?.error ??
                'The other computer has not been heard of since the relay started again.',
            );
        }
        beat();
        await pause(lookEvery);
        continue;
      }
      unknown = undefined;
      job.events.forEach((event, index) => {
        const json = JSON.stringify(event);
        if (previous[index] !== json) onEvent?.(event as RunEvent);
        previous[index] = json;
      });
      if (job.status === 'error') throw new Error(job.error ?? 'Remote request failed.');
      if (job.status === 'cancelled') return 'cancelled' as T;
      if (job.status === 'complete') return job.result as T;
      taken ||= job.status === 'running';
      if (stoppedRuns.has(id) && !job.cancel)
        await relayApi('POST', `v1/jobs/${id}/cancel`).catch(() => {});
      await pause(lookEvery);
    }
  } finally {
    remoteRuns.delete(id);
    stoppedRuns.delete(id);
  }
}
/** Events someone waits on, which a job sends at once rather than with the next batch. */
function awaitsAnswer(event: RunEvent) {
  return (
    event.kind === 'question' ||
    event.kind === 'elicitation' ||
    (event.kind === 'tool' && !!event.tool && !event.tool.parentId && asksTheUser(event.tool.name))
  );
}
/**
 * Does the work `job` asks of this computer and publishes its progress and end to the relay.
 * `resumed`: the reply runs already, and this window, reloaded since it began, follows it again.
 */
async function executeJob(job: RelayJob, resumed = false) {
  const generation = relayGeneration;
  let following = false;
  let timer: ReturnType<typeof setInterval> | undefined;
  let soon: ReturnType<typeof setTimeout> | undefined;
  let publishing = Promise.resolve();
  let waiting: Promise<void> | undefined;
  let status: RelayJob['status'] = 'running';
  let result: unknown, error: string | undefined;
  const events: RunEvent[] = [];
  const request = job.method === 'run' ? (job.args.request as RunRequest) : undefined;
  // The sign-in this job follows, which the device that opened it may cancel.
  let signInId: string | undefined;
  let checkpoint = Promise.resolve();
  const persistEvent = (event?: RunEvent, finalStatus?: 'complete' | 'cancelled' | 'error') => {
    if (event?.kind === 'skillschanged') {
      invalidateSources();
      return;
    }
    if (!request || !runtime) return;
    checkpoint = checkpoint
      .catch(() => {})
      .then(() => runtime!.checkpointRun(request, event, finalStatus, error));
  };
  // Sends the newest state after the update in flight. Calls made while one waits share it,
  // so a burst of events costs one request.
  const publish = () => {
    if (waiting) return waiting;
    waiting = publishing = publishing
      .catch(() => {})
      .then(async () => {
        waiting = undefined;
        if (generation !== relayGeneration || !relayConnected) return;
        const response = await relayApi<RelayJob>('PUT', `v1/jobs/${job.id}`, {
          status,
          events,
          result,
          error,
        });
        if (response.cancel && status === 'running') {
          if (job.method === 'run')
            await invoke('cancel_run', { runId: (job.args.request as RunRequest)?.runId });
          if (job.method === 'title')
            await invoke('cancel_title', { conversationId: job.args.conversationId });
          if (job.method === 'signIn' && signInId) await invoke('cancel_sign_in', { id: signInId });
        }
      });
    return publishing;
  };
  // Events go out shortly after they arrive, and those someone waits on at once. A hidden
  // window runs the repeating timer below about once a minute, which then only notices a
  // cancellation, while a timer an event starts keeps its time.
  const publishSoon = (now: boolean) => {
    if (now) {
      clearTimeout(soon);
      soon = undefined;
      void publish().catch(() => {});
    } else
      soon ??= setTimeout(() => {
        soon = undefined;
        void publish().catch(() => {});
      }, 700);
  };
  try {
    const connectionId = job.args.connectionId;
    const fleet = runtime?.fleet();
    const owned = (environmentId: string) =>
      !!fleet && executionHost(fleet, environmentId) === runtime?.installation.id;
    let connection = fleet?.connections.find(
      (c) => c.id === connectionId && owned(c.environmentId),
    );
    // Folders, screens and memories belong to an environment of this computer rather than an account.
    const byEnvironment = [
      'folders',
      'screens',
      'repository',
      'memories',
      'contextFiles',
    ].includes(job.method);
    // An account another device has just added here reaches this computer with a sync that may
    // come after the request.
    for (let wait = 0; !byEnvironment && !connection && typeof connectionId === 'string'; wait++) {
      if (wait === 20 || generation !== relayGeneration) break;
      await new Promise((resolve) => setTimeout(resolve, 500));
      const current = runtime?.fleet();
      connection = current?.connections.find(
        (c) =>
          c.id === connectionId &&
          executionHost(current, c.environmentId) === runtime?.installation.id,
      );
    }
    const ownedEnvironment =
      byEnvironment &&
      fleet?.environments.find((e) => e.id === job.args.environmentId && owned(e.id));
    if (byEnvironment ? !ownedEnvironment : !connection || typeof connectionId !== 'string')
      throw new Error('Remote requests must select a connection owned by this environment.');
    if (job.method === 'run' && (job.args.request as RunRequest)?.runId !== job.id)
      throw new Error('Remote run identity mismatch.');
    timer = setInterval(() => {
      void publish().catch(() => {});
    }, 700);
    const onEvent = (event: RunEvent) => {
      if (job.method === 'signIn') {
        // A sign-in's latest state is all its device needs, and it waits for each at once.
        const view = signInViewSchema.safeParse(event);
        if (!view.success) return;
        signInId ??= view.data.id;
        events.splice(0, events.length, event);
        publishSoon(true);
        return;
      }
      retainRunEvent(events, event);
      // The execution host retains results even if the initiating computer disconnects.
      persistEvent(event);
      publishSoon(awaitsAnswer(event));
    };
    if (resumed) following = true;
    result =
      resumed && job.method === 'run'
        ? await followRun(job.id, onEvent)
        : await localCall(job.method, job.args, onEvent, true);
    status = result === 'cancelled' ? 'cancelled' : 'complete';
  } catch (e) {
    status = 'error';
    error = String(e);
    // A reply that runs here ends here even when its request cannot be taken up again.
    if (resumed && !following) runtime?.followReply?.(job.id);
  } finally {
    clearInterval(timer);
    clearTimeout(soon);
    if (job.method === 'plugins') invalidatePluginMutation(job.args.action as PluginAction);
    persistEvent(
      undefined,
      status === 'cancelled' ? 'cancelled' : status === 'error' ? 'error' : 'complete',
    );
    await checkpoint.catch(() => {});
    await publish().catch(async (e) => {
      // The relay may refuse a finished request's result (relays before 2026-10-10 refuse one
      // larger than 24 MB). Say so, rather than leave the request to expire as though this
      // computer had gone. A reply ends with its saved conversation instead.
      if (job.method === 'run' || status === 'error') return;
      status = 'error';
      result = undefined;
      error =
        e instanceof RelayResponseError && e.status === 413
          ? 'The result is larger than the relay accepts.'
          : `The result could not be sent through the relay: ${String(e instanceof Error ? e.message : e)}`;
      await publish().catch(() => {});
    });
    workerRuns.delete(job.id);
  }
}
export async function readUsage(
  provider: ProviderId,
  model: string,
  force = false,
  connectionId?: string,
): Promise<UsageSnapshot> {
  return routed('usage', { provider, model, force, connectionId }, connectionId);
}

export function manageAccount(connectionId: string, input: AccountAction): Promise<unknown> {
  return routed('account', { connectionId, input: accountActionSchema.parse(input) }, connectionId);
}
export async function readContext(
  settings: Pick<ChatSettings, 'provider' | 'model' | 'connectionId'> & {
    conversationId?: string;
    forked?: boolean;
  },
  location?: ChatLocation,
): Promise<ContextSnapshot> {
  return routed(
    'context',
    {
      provider: settings.provider,
      model: settings.model,
      connectionId: settings.connectionId,
      location: location ?? null,
      conversationId: settings.conversationId ?? null,
      forked: settings.forked ?? false,
    },
    settings.connectionId,
  );
}
/**
 * The instruction files of a chat this computer runs, with their sizes, read without starting its
 * CLI (src/lib/instruction-size.ts); nothing where this window is not a desktop's.
 */
export async function readInstructionFiles(
  settings: Pick<ChatSettings, 'provider' | 'model' | 'connectionId'> & {
    conversationId?: string;
    forked?: boolean;
  },
  location?: ChatLocation,
): Promise<ContextSnapshot | undefined> {
  if (!desktop()) return undefined;
  return (
    (await invoke<ContextSnapshot | null | undefined>('read_instruction_files', {
      provider: settings.provider,
      model: settings.model,
      connectionId: settings.connectionId,
      location: location ?? null,
      conversationId: settings.conversationId ?? null,
      forked: settings.forked ?? false,
    })) ?? undefined
  );
}
function makeContextCache() {
  return createContextCache(readContext, () =>
    JSON.stringify(runtime?.fleet().connections.map((c) => [c.id, sharedContextChoice(c)]) ?? []),
  );
}
export let contextCache = makeContextCache();
export async function searchMentions(
  settings: Pick<ChatSettings, 'provider' | 'connectionId'> & { conversationId?: string },
  location: ChatLocation | undefined,
  kind: 'file' | 'app',
  query: string,
): Promise<MentionResult> {
  const args = mentionRequestSchema.parse({
    provider: settings.provider,
    connectionId: settings.connectionId,
    conversationId: settings.conversationId ?? null,
    location: location ?? null,
    kind,
    query,
  });
  return mentionResultSchema.parse(await routed('mentions', args, settings.connectionId));
}
function invalidateSources() {
  contextCache.clear();
  window.dispatchEvent(new Event('studio-skills-changed'));
}
function invalidatePluginMutation(action: PluginAction) {
  if (!['list', 'details', 'eval', 'cancel'].includes(action.kind)) invalidateSources();
}
export async function managePlugins(
  settings: Pick<ChatSettings, 'provider' | 'connectionId'>,
  conversationId: string | undefined,
  location: ChatLocation | undefined,
  action: PluginAction,
): Promise<PluginResult> {
  if (!settings.connectionId) throw new Error('Select an account connection first.');
  const parsed = pluginActionSchema.parse(action);
  try {
    return await routed(
      'plugins',
      {
        provider: settings.provider,
        connectionId: settings.connectionId,
        conversationId: conversationId ?? null,
        location: location ?? null,
        action: parsed,
      },
      settings.connectionId,
    );
  } finally {
    invalidatePluginMutation(parsed);
  }
}
export async function manageMcp(
  settings: Pick<ChatSettings, 'provider' | 'connectionId'>,
  conversationId: string | undefined,
  location: ChatLocation | undefined,
  action: McpAction,
): Promise<McpResult> {
  if (!settings.connectionId) throw new Error('Select an account connection first.');
  return routed(
    'mcp',
    {
      provider: settings.provider,
      connectionId: settings.connectionId,
      conversationId: conversationId ?? null,
      location: location ?? null,
      action: mcpActionSchema.parse(action),
    },
    settings.connectionId,
  );
}
export async function readNativeInstructions(
  conversationId: string,
  settings: Pick<ChatSettings, 'provider' | 'connectionId'>,
): Promise<NativeInstructions> {
  return routed(
    'nativeInstructions',
    {
      conversationId,
      provider: settings.provider,
      connectionId: settings.connectionId,
    },
    settings.connectionId,
  );
}
const importOnDesktop =
  'Import chats in the desktop app on the computer that has them. The Viewer reads no CLI sessions.';
/**
 * The CLI session stores of this computer and its WSL distributions: each separate account
 * profile and each environment's default CLI directory, which the terminal and the desktop apps
 * share. Only the desktop app reads them.
 */
export async function listImportSources(): Promise<ImportSource[]> {
  if (!desktop()) throw new Error(importOnDesktop);
  return z.array(importSourceSchema).parse(await invoke('list_import_sources'));
}
/** One store's chats, newest first, each with an opaque key to import it by. */
export async function listImportableChats(source: string): Promise<SourceChats> {
  if (!desktop()) throw new Error(importOnDesktop);
  return sourceChatsSchema.parse(await invoke('list_importable_chats', { source }));
}
/**
 * Reads one listed chat whole for a new conversation; its images and tool results stay on this
 * computer, and its first reply forks the chat's own session.
 */
export async function importChat(
  key: string,
  conversationId: string,
  connectionId?: string,
): Promise<ImportedChat> {
  if (!desktop()) throw new Error(importOnDesktop);
  return importedChatSchema.parse(
    await invoke('import_chat', { key, conversationId, connectionId: connectionId ?? null }),
  );
}
/**
 * Runs `task` when fewer than `size` others started here are still running, handing each
 * finished slot straight to the task that waited longest.
 */
function createLimiter(size: number) {
  let running = 0;
  const waiting: (() => void)[] = [];
  return async <T>(task: () => Promise<T>): Promise<T> => {
    if (running < size) running++;
    else await new Promise<void>((resolve) => waiting.push(resolve));
    try {
      return await task();
    } finally {
      const next = waiting.shift();
      if (next) next();
      else running--;
    }
  };
}
/**
 * Reads of a kept image, model or full output from another computer, which carry up to tens
 * of megabytes each through the relay's bounded request storage: a window asks for two at
 * a time.
 */
const largeReads = createLimiter(2);
function largeRead<T>(connectionId: string | undefined, read: () => Promise<T>): Promise<T> {
  return remoteTarget(connectionId) ? largeReads(read) : read();
}
/**
 * A finished tool call's result, read from the computer that ran it: through native
 * commands here, or the owning host through the relay. It is never synced or exported.
 * Each stream comes whole. Computers before 2026-10-10 sent the beginning and end of a long one,
 * up to 8 MB of it when `full` is set.
 */
export async function readToolOutput(
  runId: string,
  toolId: string,
  connectionId?: string,
  full = false,
): Promise<ToolOutput> {
  const read = () =>
    routed('toolOutput', { runId, toolId, connectionId, ...(full ? { full } : {}) }, connectionId);
  return toolOutputSchema.parse(await largeRead(connectionId, read));
}
/** How long it is before more of a command is asked for: here, and through the relay. */
const LIVE_RESTS = [80, 700] as const;
/**
 * Tells what the command of a call prints while it runs, from where `text` ends, until it is over or
 * what this returns is called (src/lib/live-output.ts). Its computer reads it only meanwhile.
 */
export function watchOutput(
  { runId, toolId, connectionId }: { runId: string; toolId: string; connectionId?: string },
  follows: { text?: LiveText; waits: boolean; tells: (text: LiveText) => void },
): () => void {
  const read = async (after?: LivePlace) =>
    livePartSchema.parse(
      await routed(
        'liveOutput',
        { runId, toolId, connectionId, ...(after ? { after } : {}) },
        connectionId,
      ),
    );
  return followOutput({ ...follows, read, rest: LIVE_RESTS[remoteTarget(connectionId) ? 1 : 0] });
}
/**
 * One 3D model of a finished tool call's result, whole: as raw bytes from this computer's own
 * store, or as base64 through the relay from the computer that ran it, whatever its size.
 * `format` is the one the reply recorded, which that computer recognized in the file.
 */
export async function readToolOutputModel(
  runId: string,
  toolId: string,
  index: number,
  format: ModelFormat,
  connectionId?: string,
): Promise<{ format: ModelFormat; bytes: ArrayBuffer }> {
  if (desktop() && !remoteTarget(connectionId)) {
    const bytes = await invoke<unknown>('read_tool_output_model_file', {
      runId,
      toolId,
      index,
    });
    return { format, bytes: answerBytes(bytes) };
  }
  const model = toolOutputModelSchema.parse(
    await largeRead(connectionId, () =>
      routed('toolOutputModel', { runId, toolId, index, connectionId }, connectionId),
    ),
  );
  return { format: model.format, bytes: await modelBytes(model) };
}
/**
 * Whether a model comes from another computer: read whole through the relay however large it
 * is, and shown through views that computer renders only when that read fails on the way.
 */
export function modelFromAnotherComputer(connectionId: string | undefined): boolean {
  try {
    return !desktop() || !!remoteTarget(connectionId);
  } catch {
    // A connection that no longer exists fails either read with its reason.
    return !desktop();
  }
}
/**
 * Views of a model, a turn apart, rendered by the window of the computer that keeps it,
 * which sends them instead of a model that could not come whole through the relay.
 */
export async function readToolOutputModelViews(
  runId: string,
  toolId: string,
  index: number,
  connectionId?: string,
): Promise<ModelViews> {
  return modelViewsSchema.parse(
    await largeRead(connectionId, () =>
      routed('toolOutputModelViews', { runId, toolId, index, connectionId }, connectionId),
    ),
  );
}
/** One model's views at a time: each rendering loads the whole model into this window. */
const viewRenders = createLimiter(1);
const viewsInProgress = new Map<string, Promise<ModelViews>>();
/**
 * Views of a model this computer keeps, for another device: those kept beside it, or drawn
 * here from the model, which never leaves this computer, and kept for the next request until
 * the call's result goes. Requests for the same model share one rendering.
 */
function hostModelViews(request: { runId: string; toolId: string; index: number }) {
  const key = `${request.runId}\n${request.toolId}\n${request.index}`;
  let views = viewsInProgress.get(key);
  if (!views) {
    views = keptOrRenderedViews(request).finally(() => viewsInProgress.delete(key));
    viewsInProgress.set(key, views);
  }
  return views;
}
const drawingSchema = z.object({
  id: z.string(),
  runId: z.string(),
  toolId: z.string(),
  index: z.number().int().nonnegative(),
});
/**
 * Does for this computer's app what only a window can for another device (`app_answers_devices`):
 * draws the views of a model this computer keeps, and shows the plugins, skills and MCP servers
 * that device changed as they are now.
 */
export function watchDeviceWork(): () => void {
  if (!desktop()) return () => {};
  let stopped = false;
  const stops: (() => void)[] = [];
  const hear = (event: string, receive: (payload: unknown) => void) =>
    void listen<unknown>(event, ({ payload }) => {
      if (!stopped) receive(payload);
    })
      .then((stop) => {
        if (stopped) stop();
        else stops.push(stop);
      })
      .catch(() => {});
  hear('studio-draw-model', (payload) => {
    const asked = drawingSchema.safeParse(payload);
    if (!asked.success) return;
    const { id, ...model } = asked.data;
    const answer = (answered: { views?: ModelViews; error?: string }) =>
      invoke('answer_drawing', { id, ...answered }).catch(() => {});
    // Said at once, since drawing takes as long as the model is large.
    void answer({});
    hostModelViews(model).then(
      (views) => answer({ views }),
      (error) => answer({ error: String(error).replace(/^Error: /, '') }),
    );
  });
  hear('studio-sources', () => invalidateSources());
  return () => {
    stopped = true;
    for (const stop of stops) stop();
  };
}
async function keptOrRenderedViews(request: {
  runId: string;
  toolId: string;
  index: number;
}): Promise<ModelViews> {
  const kept = keptModelViewsSchema.parse(await invoke('read_tool_output_model_views', request));
  if (kept.renderer === modelViewsRenderer && kept.views.length === modelViewCount)
    return { views: kept.views };
  return viewRenders(async () => {
    const bytes = answerBytes(await invoke<unknown>('read_tool_output_model_file', request));
    // Square, so a model fills the inline stage and keeps its height in the wider expanded
    // one, and sharp there on a high-density display at tens of kilobytes a view.
    const views = await renderModelViews(bytes, kept.format, {
      count: modelViewCount,
      width: 1600,
      height: 1600,
    });
    // Views that cannot be kept are still sent; the next request draws them again.
    await invoke('store_tool_output_model_views', {
      ...request,
      renderer: modelViewsRenderer,
      views: views.map((view) => view.data),
    }).catch(() => {});
    return { views };
  });
}
/**
 * Rows of a table a finished tool call kept, `count` of them from `start` in sheet `sheet`,
 * parsed by the computer that keeps it, which keeps it parsed for the next page.
 */
export async function readToolOutputTable(
  source: { runId: string; toolId: string; index: number; connectionId?: string },
  sheet: number,
  start: number,
  count: number,
): Promise<TablePage> {
  const { runId, toolId, index, connectionId } = source;
  return tablePageSchema.parse(
    await largeRead(connectionId, () =>
      routed(
        'toolOutputTable',
        { runId, toolId, index, sheet, start, count, connectionId },
        connectionId,
      ),
    ),
  );
}
/** A document a finished tool call kept: whole, or its first `head` bytes for a card. */
export async function readToolOutputDocument(
  source: { runId: string; toolId: string; index: number; connectionId?: string },
  head?: number,
): Promise<DocumentText> {
  const { runId, toolId, index, connectionId } = source;
  return documentTextSchema.parse(
    await largeRead(connectionId, () =>
      routed(
        'toolOutputDocument',
        { runId, toolId, index, ...(head ? { head } : {}), connectionId },
        connectionId,
      ),
    ),
  );
}
/**
 * Where a window plays a video or a sound a finished tool call kept: this computer's window streams
 * it from its own store as it plays, and another device reads it whole through the relay, whatever
 * its size, and plays it from memory until `release`.
 */
export async function toolOutputMedia(source: {
  runId: string;
  toolId: string;
  index: number;
  connectionId?: string;
}): Promise<{ url: string; release(): void }> {
  const { runId, toolId, index, connectionId } = source;
  if (desktop() && !remoteTarget(connectionId))
    return { url: convertFileSrc(`${runId}/${index}/${toolId}`, 'studio-file'), release() {} };
  const file = toolOutputFileSchema.parse(
    await largeRead(connectionId, () =>
      routed('toolOutputFile', { runId, toolId, index, connectionId }, connectionId),
    ),
  );
  // A QuickTime movie plays as the MP4 it is built like.
  const type = file.mediaType === 'video/quicktime' ? 'video/mp4' : file.mediaType;
  const url = URL.createObjectURL(new Blob([await base64Bytes(file.data)], { type }));
  return { url, release: () => URL.revokeObjectURL(url) };
}
/**
 * Where this computer's window loads an image a finished tool call kept here: from its own store,
 * by URL, as it plays a video, so the image's bytes never pass through the page's script. None for
 * an image another computer keeps, which a window reads through the relay (`readToolOutputImage`).
 */
export function keptImageFile(source: {
  runId: string;
  toolId: string;
  index: number;
  connectionId?: string;
}): string | undefined {
  const { runId, toolId, index, connectionId } = source;
  if (!desktop() || remoteTarget(connectionId)) return undefined;
  return convertFileSrc(`image/${runId}/${index}/${toolId}`, 'studio-file');
}
/** One image of a finished tool call's result, read like `readToolOutput`. */
export async function readToolOutputImage(
  runId: string,
  toolId: string,
  index: number,
  connectionId?: string,
): Promise<ToolOutputImage> {
  return toolOutputImageSchema.parse(
    await largeRead(connectionId, () =>
      routed('toolOutputImage', { runId, toolId, index, connectionId }, connectionId),
    ),
  );
}
/** Hashes the relay is known to hold, so each image is checked and uploaded once a session. */
let relayImages = { generation: -1, known: new Set<string>() };
function knownOnRelay() {
  if (relayImages.generation !== relayGeneration)
    relayImages = { generation: relayGeneration, known: new Set() };
  return relayImages.known;
}
/**
 * Makes sure the relay holds these images before a conversation or a reply names them: the
 * desktop uploads those it holds, and a browser uploads its own when it sends them. Returns
 * the hashes the relay still lacks.
 */
async function publishImages(hashes: string[]): Promise<Set<string>> {
  await sharedAlready(hashes);
  const known = knownOnRelay();
  const wanted = [...new Set(hashes)].filter((hash) => !known.has(hash));
  if (!wanted.length) return new Set();
  let lacking: string[] = [];
  if (desktop()) lacking = await invoke<string[]>('upload_chat_images', { hashes: wanted });
  else
    for (let at = 0; at < wanted.length; at += 1000)
      lacking.push(
        ...(
          await relayApi<{ missing: string[] }>('POST', 'v1/images/missing', {
            hashes: wanted.slice(at, at + 1000),
          })
        ).missing,
      );
  for (const hash of wanted) if (!lacking.includes(hash)) known.add(hash);
  return new Set(lacking);
}
/**
 * The conversations of `send` the relay can take now. One naming an image the relay lacks
 * and nobody here holds, or any image while the relay predates the image store, stays
 * unpublished, and the relay keeps its last copy.
 */
async function publishable(send: Conversation[]) {
  const named = send.map((conversation) => ({ conversation, hashes: imageHashes(conversation) }));
  if (!named.some(({ hashes }) => hashes.length)) return { send, held: [] as Conversation[] };
  const lacking = relayStoresImages
    ? await publishImages(named.flatMap(({ hashes }) => hashes))
    : undefined;
  const held = named.filter(
    ({ hashes }) => hashes.length && (!lacking || hashes.some((hash) => lacking.has(hash))),
  );
  return {
    send: named.filter((entry) => !held.includes(entry)).map(({ conversation }) => conversation),
    held: held.map(({ conversation }) => conversation),
  };
}
/**
 * For a whole-state sync: this device's workspace with each conversation the relay cannot take
 * yet as the baseline has it, or left out when the baseline lacks it. The sync then neither
 * sends the conversation nor reads the relay's older copy, or its absence, as a change to it.
 */
async function holdImageChats(start: SharedWorkspace, base: SharedWorkspace = baseline) {
  const { held } = await publishable(start.conversations);
  if (!held.length) return { outgoing: start, held };
  const ids = new Set(held.map((c) => c.id));
  const synced = new Map(base.conversations.map((c) => [c.id, c]));
  const conversations = start.conversations.flatMap((c) => {
    if (!ids.has(c.id)) return [c];
    const before = synced.get(c.id);
    return before ? [before] : [];
  });
  return { outgoing: { ...start, conversations }, held };
}
const chatNames = (list: Conversation[]) => list.map((c) => `“${c.title}”`).join(', ');
/** What the sync status says about conversations that wait for their images. */
function heldNotice(held: Conversation[]) {
  if (!held.length) return '';
  return relayStoresImages
    ? `${chatNames(held)} ${held.length === 1 ? 'names images' : 'name images'} the relay does not have yet. ${held.length === 1 ? 'It syncs' : 'They sync'} once the computer that attached them is connected.`
    : `${chatNames(held)} ${held.length === 1 ? 'stays' : 'stay'} on this device. ${oldRelayImages}`;
}
/** Keeps an attached image's bytes in this computer's image store. */
async function storeOnComputer(image: DraftImage) {
  const bytes = new Uint8Array(await (await attachedImage(image)).arrayBuffer());
  const kept = await invoke<{ hash: string }>('store_chat_image', bytes);
  if (kept.hash !== image.hash) throw new Error(`${image.name} changed while it was kept.`);
}
/**
 * Keeps the images of a message in the image store before it names them: this computer's store
 * on the desktop, the relay's in a browser, which keeps those attached here to drafts alone. The
 * message keeps only the references returned.
 */
export async function storeChatImages(images: DraftImage[]): Promise<StoredImage[]> {
  if (desktop()) {
    for (const image of images) await storeOnComputer(image);
    return images.map(storedImage);
  }
  if (!relayConnected) throw new Error('Connect to your workspace to send images.');
  const known = knownOnRelay();
  const lacking = await publishImages(images.map((image) => image.hash));
  for (const image of images) {
    const blob = await attachedImage(image);
    if (lacking.has(image.hash)) {
      const answer = await relayImage('PUT', image.hash, blob);
      if (answer.status >= 300)
        throw new Error(answer.error ?? `The relay did not keep ${image.name} (${answer.status}).`);
      lacking.delete(image.hash);
      known.add(image.hash);
    }
    // This window shows the image it just sent without reading it back.
    void chatImages.get(image.hash, async () => blob);
  }
  return images.map(storedImage);
}
/**
 * The bytes of an image in the composer: in memory since it was attached here, or, in a draft a
 * restart brought back, where this device keeps its drafts' images. One another device attached is
 * on the relay.
 */
export async function attachedImage(image: DraftImage): Promise<Blob> {
  if (image.blob) return image.blob;
  // One still on its way there, as when the Viewer connects again right after it was attached.
  await keptDraftImages.get(image.hash)?.catch(() => {});
  const scope = workspaceStorageScope();
  const kept =
    !desktop() && scope
      ? await readDraftImage(await workspaceStore(), scope, image.hash).catch(() => undefined)
      : undefined;
  const bytes = kept ?? (await readChatImage(image.hash).catch(() => undefined));
  if (!bytes) throw new Error(`${image.name} is not available on this device.`);
  return new Blob([bytes], { type: image.mediaType });
}
// The images this window kept for its drafts, or is keeping, by hash, while the saved drafts name
// them: each is stored once, not with every save of its draft.
const keptDraftImages = new Map<string, Promise<void>>();
/**
 * Keeps the images attached to drafts on this device, once the saved drafts name them
 * (`saveDrafts`): the desktop in its image store, which lets go of none those drafts name
 * (src-tauri/core/src/chat_images.rs), a browser beside its copy of the workspace. One a restart
 * brought back is kept already. Each is tried, and the first that fails is reported.
 */
export async function keepDraftImages(
  images: DraftImage[],
  scope = workspaceStorageScope(),
): Promise<void> {
  if (!scope) return;
  const current = () => scope === workspaceStorageScope();
  const keep = async (image: DraftImage) => {
    if (desktop()) return storeOnComputer(image);
    const store = await workspaceStore();
    const bytes = await (await attachedImage(image)).arrayBuffer();
    // The storage of a session that ended takes nothing more.
    if (!(await keepDraftImage(store, scope, image.hash, bytes, current)))
      keptDraftImages.delete(image.hash);
  };
  let failure: Error | undefined;
  for (const image of images) {
    if (!image.blob) continue;
    let keeping = keptDraftImages.get(image.hash);
    if (!keeping) keptDraftImages.set(image.hash, (keeping = keep(image)));
    try {
      await keeping;
    } catch (error) {
      if (keptDraftImages.get(image.hash) === keeping) keptDraftImages.delete(image.hash);
      failure ??= new Error(`${image.name}: ${String(error).replace(/^Error: /, '')}`);
    }
  }
  if (failure) throw failure;
}
/**
 * Which of these images, by hash, the relay lacks. It is asked each time: one it held may have gone
 * since, once nothing named it any more.
 */
export async function imagesLacking(hashes: string[]): Promise<string[]> {
  const { missing } = await relayApi<{ missing: string[] }>('POST', 'v1/images/missing', {
    hashes,
  });
  const known = knownOnRelay();
  for (const hash of hashes)
    if (missing.includes(hash)) known.delete(hash);
    else known.add(hash);
  return missing;
}
// The images of drafts on their way to the relay, by hash.
const sharing = new Map<string, Promise<void>>();
/**
 * Waits for those of these images that are on their way to the relay for their draft, so that each
 * goes once. One that takes long may never arrive, its connection gone, and then goes again.
 */
async function sharedAlready(hashes: string[]) {
  const going = hashes.flatMap((hash) => sharing.get(hash) ?? []);
  if (!going.length) return;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const long = new Promise((done) => (timer = setTimeout(done, 20_000)));
  await Promise.race([Promise.allSettled(going), long]);
  clearTimeout(timer);
}
/**
 * Puts an image of a draft on the relay, whose drafts then name it to the workspace's other devices
 * (src/lib/draft-exchange.ts). Throws `RefusedImage` where trying again changes nothing: this device
 * cannot read it, or the relay does not take it.
 */
export async function shareDraftImage(image: DraftImage): Promise<void> {
  const generation = relayGeneration;
  const share = async () => {
    if (desktop()) {
      // The app sends it from this computer's image store.
      await keepDraftImages([image]);
      const lacking = await invoke<string[]>('upload_chat_images', { hashes: [image.hash] });
      if (lacking.length) throw new RefusedImage(`${image.name} is not available on this device.`);
    } else {
      const blob = await attachedImage(image).catch((error) => {
        throw new RefusedImage((error as Error).message);
      });
      // Never to the workspace of another session.
      if (generation !== relayGeneration) throw new Error('The relay connection changed.');
      const { status, error } = await relayImage('PUT', image.hash, blob);
      const reason = error ?? `The relay did not keep ${image.name} (${status}).`;
      if (status >= 400 && status < 500) throw new RefusedImage(reason);
      if (status >= 300) throw new Error(reason);
    }
    if (generation === relayGeneration) knownOnRelay().add(image.hash);
  };
  const going = share();
  sharing.set(image.hash, going);
  try {
    await going;
  } finally {
    if (sharing.get(image.hash) === going) sharing.delete(image.hash);
  }
}
/**
 * Puts the images of a message queued on this desktop on the relay, for the computer that runs
 * its chat to send it with them (src/lib/queue.ts). A browser's are there once kept, and a relay
 * without an image store takes no queued messages either. Throws when the relay still lacks one.
 */
export async function publishQueuedImages(images: StoredImage[]): Promise<void> {
  if (!images.length || !desktop() || !relayConnected || !relayStoresImages) return;
  const lacking = await publishImages(images.map((image) => image.hash));
  if (lacking.size) throw new Error('The relay did not take the images.');
}
/** Where a window reads a stored image directly: the desktop's image protocol. */
export function chatImageUrl(hash: string): string | undefined {
  return desktop() ? convertFileSrc(hash, 'studio-image') : undefined;
}
// Images a browser read, newest last, bounded by count and bytes.
const chatImages = createFetchCache<Blob>((blob) => blob.size, {
  entries: 64,
  bytes: 160_000_000,
});
/**
 * A stored image's bytes: on the desktop from this computer's image store, or the relay when it
 * lacks them; in a browser from the relay's image store.
 */
export function readChatImage(hash: string): Promise<Blob> {
  if (desktop())
    return invoke<unknown>('read_chat_image', { hash }).then(
      (bytes) => new Blob([answerBytes(bytes)]),
    );
  return chatImages.get(hash, async () => {
    const answer = await relayImage('GET', hash);
    if (answer.status !== 200 || !answer.blob)
      throw new Error(answer.error ?? 'This image is not on the relay.');
    return answer.blob;
  });
}
/** One image through the relay's image store, as raw bytes rather than JSON. */
async function relayImage(
  method: 'GET' | 'PUT',
  hash: string,
  body?: Blob,
): Promise<{ status: number; blob?: Blob; error?: string }> {
  if (!runtime || !browserWorkspaceId)
    throw new Error('Pair this device with your private workspace first.');
  const generation = relayGeneration;
  const response = await fetch(`/v1/images/${hash}`, {
    method,
    credentials: 'same-origin',
    cache: 'no-store',
    redirect: 'error',
    headers: {
      'X-Environment-Id': runtime.installation.id,
      'X-Workspace-Id': browserWorkspaceId,
      'X-Studio-Images': '1',
      ...(body ? { 'Content-Type': 'application/octet-stream' } : {}),
    },
    body,
  });
  if (generation !== relayGeneration)
    throw new Error('The private workspace connection changed. Try again after pairing.');
  if (response.ok && method === 'GET')
    return { status: response.status, blob: await response.blob() };
  const answer = response.headers.get('content-type')?.includes('application/json')
    ? await response.json().catch(() => ({}))
    : {};
  return { status: response.status, error: answer.error };
}
/**
 * A workspace copy for an export from a browser, with its images' bytes inline so it stands
 * on its own. It changes the copy it is given; images the relay cannot provide keep their
 * references, and are counted.
 */
export async function portableWorkspace(workspace: { conversations: Conversation[] }) {
  let missing = 0;
  for (const conversation of workspace.conversations)
    for (const images of imageLists(conversation) as ChatImage[][])
      for (const [index, image] of images.entries()) {
        if (isInline(image)) continue;
        try {
          const data = await blobBase64(await readChatImage(image.hash));
          const { id, name, mediaType } = image;
          images[index] = { id, name, mediaType, data };
        } catch {
          missing++;
        }
      }
  return missing;
}
/**
 * Turns the images a Viewer copy saved before the image store holds inline into references once
 * the relay holds their bytes, uploading those it lacks from the copy. They are the references
 * the relay made of the same images, so the checkpoint still matches the relay's copy. Images
 * that could not be uploaded stay inline. Changes the copies given; true when any image did.
 */
async function referenceLegacyImages(
  copies: { conversations: Parameters<typeof imageLists>[0][] }[],
  current: () => boolean,
): Promise<boolean> {
  const places: { images: ChatImage[]; index: number; image: InlineImage }[] = [];
  for (const copy of copies)
    for (const conversation of copy.conversations)
      for (const images of imageLists(conversation) as ChatImage[][])
        images.forEach((image, index) => {
          if (isInline(image)) places.push({ images, index, image });
        });
  if (!places.length) return false;
  // Each image is hashed once, however many copies and messages hold it.
  const hashes = new Map<string, string>();
  const sources = new Map<string, InlineImage>();
  for (const { image } of places) {
    if (hashes.has(image.data)) continue;
    const hash = await imageHash(inlineBytes(image));
    hashes.set(image.data, hash);
    sources.set(hash, image);
    if (!current()) return false;
  }
  const held = new Set<string>();
  const all = [...sources.keys()];
  for (let at = 0; at < all.length; at += 1000) {
    const batch = all.slice(at, at + 1000);
    const answer = await relayApi<{ missing: string[] }>('POST', 'v1/images/missing', {
      hashes: batch,
    });
    const lacking = new Set(answer.missing);
    for (const hash of batch) {
      if (lacking.has(hash)) {
        const image = sources.get(hash)!;
        const bytes = new Blob([inlineBytes(image)], { type: image.mediaType });
        if ((await relayImage('PUT', hash, bytes)).status >= 300) continue;
      }
      held.add(hash);
    }
    if (!current()) return false;
  }
  const known = knownOnRelay();
  let changed = false;
  for (const { images, index, image } of places) {
    const hash = hashes.get(image.data)!;
    if (!held.has(hash)) continue;
    known.add(hash);
    images[index] = storedImage({ ...image, hash, bytes: imageByteLength(image) });
    changed = true;
  }
  return changed;
}
export type FolderListing = {
  path: string;
  parent: string | null;
  entries: FolderEntry[];
  truncated: boolean;
  // Older hosts omit quick-access places; the browser then offers only Home.
  places?: FolderPlace[];
};
export async function listFolders(environmentId: string, path = ''): Promise<FolderListing> {
  return routed('folders', { environmentId, path });
}
/**
 * A request about a folder's git repository, or about a chat's worktree,
 * answered by the computer that has it: this one directly, another through its relay job.
 */
async function repositoryRequest(
  environmentId: string,
  request: RepositoryRequest,
): Promise<unknown> {
  try {
    return await routed('repository', { environmentId, request });
  } catch (e) {
    if (e instanceof RelayResponseError && e.status === 400)
      throw new Error(
        'The relay does not route branches and worktrees yet. It does once it runs the Agent Studio release that brings them.',
      );
    throw e;
  }
}
/** The branches a new chat in a folder can start from. */
export const readRepository = async (location: ChatLocation): Promise<Repository> =>
  repositorySchema.parse(
    await repositoryRequest(location.environmentId, { op: 'branches', path: location.path }),
  );
/** Puts a folder on another branch, its uncommitted changes handled as `changes` says. */
export const switchBranch = async (
  location: ChatLocation,
  branch: string,
  changes?: ChangesHandling,
): Promise<Switched> =>
  switchedSchema.parse(
    await repositoryRequest(location.environmentId, {
      op: 'switch',
      path: location.path,
      branch,
      ...(changes ? { changes } : {}),
    }),
  );
/** Makes the worktree `id` of a folder from a branch or, without one, from the folder's commit. */
export const createWorktree = async (
  location: ChatLocation,
  id: string,
  name: string,
  branch?: string,
): Promise<MadeWorktree> =>
  madeWorktreeSchema.parse(
    await repositoryRequest(location.environmentId, {
      op: 'create',
      id,
      path: location.path,
      name,
      ...(branch ? { branch } : {}),
    }),
  );
/** What removing a chat's worktree would lose. */
export const inspectWorktree = async (environmentId: string, id: string): Promise<HeldWork> =>
  heldSchema.parse(await repositoryRequest(environmentId, { op: 'inspect', id }));
/**
 * Removes a chat's worktree: one with work that is not committed only with `lost`, what its user
 * was told of and agreed to lose, and for good with `forget`. Otherwise the chat's next reply makes
 * it again.
 */
export async function removeWorktree(
  environmentId: string,
  id: string,
  { lost, forget }: { lost?: Pick<HeldWork, 'mark'>; forget: boolean },
): Promise<void> {
  await repositoryRequest(environmentId, {
    op: 'remove',
    id,
    discard: !!lost,
    forget,
    ...(lost?.mark ? { told: lost.mark } : {}),
  });
}
export async function generateTitle(
  conversationId: string,
  provider: ProviderId,
  firstMessage: string,
  connectionId?: string,
): Promise<{ title: string; provider: ProviderId; model: string }> {
  return routed(
    'title',
    {
      conversationId,
      provider,
      firstMessage: Array.from(firstMessage).slice(0, 2000).join(''),
      connectionId,
    },
    connectionId,
  );
}
export async function cancelTitle(conversationId: string) {
  if (desktop()) await invoke('cancel_title', { conversationId });
}
/** Has a small model choose the icon of the folder a new conversation started in. */
export async function generateFolderIcon(
  conversationId: string,
  provider: ProviderId,
  path: string,
  firstMessage: string,
  connectionId?: string,
): Promise<{ icon: string; provider: ProviderId; model: string }> {
  return routed(
    'folderIcon',
    {
      conversationId,
      provider,
      folder: folderIconContext(path),
      firstMessage: Array.from(firstMessage).slice(0, 1000).join(''),
      connectionId,
    },
    connectionId,
  );
}
export async function loadModels(
  settings?: Pick<ChatSettings, 'provider' | 'connectionId'>,
): Promise<ModelCatalog> {
  return desktop() || (relayConnected && settings?.connectionId)
    ? routed(
        'models',
        { provider: settings?.provider, connectionId: settings?.connectionId },
        settings?.connectionId,
      )
    : structuredClone(fallbackModels);
}
export async function loadWorkspace(
  installation?: Installation,
  // Replies this computer still runs, which a reloaded window follows again.
  live: LiveRun[] = [],
  // Receives `unsaved`, the conversations restoring changed over what is saved, when this
  // computer's app completes the first save from that. The save then sends those, with whatever
  // else the start changes, instead of every conversation. `lost` counts the conversations that
  // could not be read from the disk, and `kept` holds the messages whose recorded work this
  // computer's files keep, where the conversations were read light (`storeKeepsWork`).
  loaded?: { unsaved?: Set<string>; lost?: number; kept?: Set<string> },
): Promise<Workspace> {
  const saved = desktop() ? await readSavedWorkspace() : undefined;
  if (!saved?.value) return initialWorkspace();
  // A reply the app began by itself while the chats were read runs on as well.
  if (appSends)
    for (const run of await liveRuns().catch((): LiveRun[] => []))
      if (!live.some((known) => known.runId === run.runId)) live.push(run);
  const following = new Set(live.map((run) => run.runId));
  const changed = new Set<string>();
  // A restarted server interrupts only the replies it ran; other computers' replies run on. A
  // reply that runs on here through a reload of the window is no interrupted one either.
  const workspace = restoreWorkspace(saved.value, {
    changed,
    ...(installation?.server || following.size
      ? {
          runsHere: (c, m, fleet) =>
            !(m.runId && following.has(m.runId)) &&
            (!installation?.server || runsOn(fleet, c, m, installation.id)),
        }
      : {}),
  });
  if (loaded && saved.held) loaded.unsaved = changed;
  if (loaded) loaded.lost = saved.lost;
  if (loaded) loaded.kept = saved.kept;
  return workspace;
}
/**
 * The workspace file as this computer's app holds it. The app hands it over opened: everything
 * but its conversations, which are then read a few megabytes at a time
 * (src/lib/saved-parts.ts), and never the whole workspace (src-tauri/core/src/api.rs), but for a
 * file of an earlier version it cannot take apart, which comes whole, once. `held` says the app
 * has the conversations it handed over, each by its id, for the saves that follow to complete
 * from, and `lost` how many it could not read.
 */
async function readSavedWorkspace(): Promise<{
  value: unknown;
  held: boolean;
  lost?: number;
  kept?: Set<string>;
}> {
  storeLight = false;
  for (let attempt = 0; ; attempt++) {
    const opened = await invoke<Opened | null>('open_workspace');
    // Taken for nothing saved, the order of the first change would remove every chat.
    if (!opened) throw new Error('The app answered without the saved workspace.');
    if ('whole' in opened) return { value: opened.whole, held: false };
    // A computer that starts the app for the first time holds light what it then takes in.
    if ('fresh' in opened) {
      storeLight = !!opened.fresh.light;
      return { value: null, held: false };
    }
    const { rest, chats, read, lost, light } = opened.parts;
    const conversations: unknown[] = [];
    // The messages whose recorded work the app left out of what it read, which its files keep.
    const kept = new Set<string>();
    try {
      await readChats(
        chats,
        (ids) => invoke('read_workspace_chats', light ? { read, ids, light: true } : { read, ids }),
        (list) => {
          for (const item of list) {
            if (!light) {
              conversations.push(item);
              continue;
            }
            const { chat, kept: ids } = item as { chat: unknown; kept: string[] };
            conversations.push(chat);
            for (const id of ids) kept.add(id);
          }
        },
      );
      storeLight = !!light;
      return { value: { ...rest, conversations }, held: true, lost, ...(light ? { kept } : {}) };
    } catch (error) {
      // A save an earlier page left under way changed what is saved between two reads.
      if (attempt >= 4 || !String(error).includes(fileMoved)) throw error;
    }
  }
}
/**
 * The app session this desktop process opened when it started; page reloads keep it, and a page
 * after the first one of the process hears that it `reloaded`.
 */
export async function appSession(): Promise<
  { id: string; startedAt: string; reloaded: boolean; chat?: string } | undefined
> {
  if (!desktop()) return undefined;
  const value = await invoke<{
    id?: unknown;
    startedAt?: unknown;
    reloaded?: unknown;
    chat?: unknown;
  } | null>('app_session');
  const startedAt = new Date(typeof value?.startedAt === 'number' ? value.startedAt : NaN);
  if (typeof value?.id !== 'string' || Number.isNaN(startedAt.getTime())) return undefined;
  const reloaded = value.reloaded === true;
  // The chat the window showed before it reloaded, which it opens again.
  const chat = reloaded && typeof value.chat === 'string' ? value.chat : undefined;
  return { id: value.id, startedAt: startedAt.toISOString(), reloaded, ...(chat && { chat }) };
}
/**
 * This computer's app asks for every conversation when changes sent ahead were lost, or the order
 * names one it neither got nor saved (src-tauri/core/src/workspace_file.rs).
 */
const needsWholeWorkspace = 'The whole workspace is needed to save this change.';
/**
 * The app's answer to a change that names work its files do not hold as the change expects
 * (src-tauri/core/src/light.rs), followed by the ids of those conversations.
 */
const needsSavedWork = 'These chats must be saved whole:';
/**
 * The app's answer to a change that builds on what it does not hold of a conversation
 * (src-tauri/core/src/chats.rs), followed by the ids of those conversations.
 */
const mustSendWhole = 'These chats must be sent whole:';
/** The ids an answer of the app names after `marker`. */
const namedAfter = (answer: string, marker: string) =>
  answer.split(marker)[1]?.trim().split(' ').filter(Boolean) ?? [];
// The copy of each conversation this computer's app last took a change of from this window, which
// the next change of it is told against (src/lib/chat-changes.ts). One goes once the window lets
// go of its copies (`forgetChatCopies`), and that conversation's next change carries it whole.
const sentChats = new Map<string, Conversation>();
/** The window let go of its copies of these conversations, or of all of them. */
export function forgetChatCopies(ids?: Iterable<string>) {
  if (!ids) {
    sentChats.clear();
    recording.clear();
  } else for (const id of ids) sentChats.delete(id);
}
// Whether this computer's app records the replies it runs in their chats itself, as it says by
// answering `app_records_replies` (src-tauri/core/src/reply_record.rs, docs/decisions/one-core.md):
// the window then shows what each reports and saves none of it, and its changes leave each reply
// out while it runs (`recordingReply`). An app that does not know the question, as the browser
// tests' mocks, leaves recording to the window.
let appRecords = false;
/** Whether this computer's app records the replies it runs, rather than this window. */
export const appRecordsReplies = () => appRecords;
/** Asks this computer's app whether it records the replies it runs. */
export async function askRecordsReplies(): Promise<boolean> {
  appRecords = false;
  if (!desktop()) return false;
  appRecords = await invoke<unknown>('app_records_replies').then(
    (answer) => answer === true,
    () => false,
  );
  return appRecords;
}
// Whether this computer's app starts the replies of its chats itself, as it says by answering
// `app_sends_messages` (src-tauri/core/src/sends.rs, docs/decisions/one-core.md): the window then
// asks it to send (`sendMessage`), and leaves it what its chats wait to send. An app that does not
// know the question, as the browser tests' mocks, leaves sending to the window.
let appSends = false;
/** Whether this computer's app starts the replies of its chats, rather than this window. */
export const appSendsMessages = () => appSends;
/** Asks this computer's app whether it starts the replies of its chats. */
export async function askSendsMessages(): Promise<boolean> {
  appSends = false;
  if (!desktop()) return false;
  appSends = await invoke<unknown>('app_sends_messages').then(
    (answer) => answer === true,
    () => false,
  );
  return appSends;
}
const withheld = createWithheld();
/**
 * Leaves these messages of a chat, which the app is asked to add, out of this window's changes of
 * it, or with none named no longer does (src/lib/app-sends.ts).
 */
export function withholdMessages(chatId: string, messageIds?: Iterable<string>) {
  if (messageIds) withheld.hold(chatId, messageIds);
  else withheld.release(chatId);
}
/**
 * Asks this computer's app to add a message and the reply that answers it to a chat as it is saved,
 * and to start the reply, which the window then follows by its run (`followRun`).
 */
export async function sendMessage(ask: SendAsk): Promise<SendAnswer> {
  return sendAnswerSchema.parse(await invoke<unknown>('send_message', { ask }));
}
/**
 * Holds queued messages for this window to take back, and returns those it held: one the app sent
 * meanwhile is in its chat.
 */
export async function holdQueuedHere(ids: string[]): Promise<string[]> {
  return z.array(z.string()).parse(await invoke<unknown>('hold_queued', { ids }));
}
/** Tells this computer's app which chats this window's workflows work in. */
export async function tellWorkflowChats(chats: WorkflowChats): Promise<void> {
  if (appSends) await invoke('workflow_chats', { chats });
}
/**
 * Hears the replies this computer's app begins by itself, whose chats it saved already, and why a
 * queued message waits for a reply that only waits for background work.
 */
export function watchBegunReplies(
  began: (reply: BegunReply) => void,
  waits: (conversationId: string, reason: string) => void,
): () => void {
  if (!desktop()) return () => {};
  let stopped = false;
  const stops: (() => void)[] = [];
  const hear = (event: string, receive: (payload: unknown) => void) =>
    void listen<unknown>(event, ({ payload }) => {
      if (!stopped) receive(payload);
    })
      .then((stop) => {
        if (stopped) stop();
        else stops.push(stop);
      })
      .catch(() => {});
  hear('studio-reply', (payload) => {
    const read = begunReplySchema.safeParse(payload);
    if (read.success) began(read.data);
  });
  hear('studio-queued-waits', (payload) => {
    const read = queuedWaitsSchema.safeParse(payload);
    if (read.success) waits(read.data.conversationId, read.data.reason);
  });
  return () => {
    stopped = true;
    for (const stop of stops) stop();
  };
}
// The replies of each chat that the app records as they run: a change of the chat leaves each out
// once the app holds it, since the app holds it as it records it.
const recording = new Map<string, Set<string>>();
/** The replies of a chat the app records as they run. */
export const recordingIn = (chatId: string): ReadonlySet<string> | undefined =>
  recording.get(chatId);
/** The app records the reply `messageId` of a chat as it runs, or no longer does. */
export function recordingReply(chatId: string, messageId: string, running: boolean) {
  const replies = recording.get(chatId) ?? new Set<string>();
  if (running) replies.add(messageId);
  else replies.delete(messageId);
  if (replies.size) recording.set(chatId, replies);
  else recording.delete(chatId);
}
/** The window holds only these conversations now. */
export function keepChatCopies(ids: Iterable<string>) {
  if (!sentChats.size) return;
  const held = new Set(ids);
  for (const id of sentChats.keys()) if (!held.has(id)) sentChats.delete(id);
}
/**
 * Asks this computer's app for changes of its chats: the workspace without its conversations, the
 * order of them all, and `changes`. More than one call can carry goes ahead a few megabytes at a
 * time, under a name the last call then gives (src/lib/chat-changes.ts). `keep` writes messages
 * from the bytes their parts keep. Returns how many bytes of conversations the app wrote, as it
 * tells, or else how many went.
 */
async function askChanges(
  index: Record<string, unknown>,
  order: string[],
  changes: Iterable<ChatChange>,
  { keep = false }: { keep?: boolean },
): Promise<number> {
  const save = crypto.randomUUID();
  let bytes = 0;
  const chunks = (function* () {
    for (const chunk of changeChunks(changes, { keep })) {
      bytes += chunk.bytes;
      yield chunk;
    }
  })();
  const sent = await sendAhead(chunks, (chunk) =>
    invoke('stage_workspace_changes', aheadChanges(save, chunk, callsUsePostMessage())),
  );
  const plain = callsUsePostMessage();
  // What this window took from the app's sync since its last change, which this one builds on.
  const taken = takeAdopted();
  try {
    const wrote = await invoke(
      'change_workspace',
      sent.ahead
        ? askArguments(index, order, undefined, { staged: save, plain, ...taken })
        : askArguments(index, order, sent.only, { plain, ...taken }),
    );
    return typeof wrote === 'number' ? wrote : bytes;
  } catch (error) {
    restoreAdopted(taken);
    throw error;
  }
}
/**
 * Saves the workspace on this device, and returns how many bytes of conversations that wrote. On
 * the desktop the app keeps the chats and saves them (src-tauri/core/src/chats.rs): the window asks
 * it for the changes, and never writes a chat itself.
 */
export async function saveWorkspace(
  workspace: Workspace,
  scope = workspaceStorageScope(),
  // The conversations that changed. Given them, the desktop app keeps the rest as they are saved,
  // so one streamed reply does not serialize every conversation. Omit them to send all.
  changed?: Conversation[],
  // Detached copies of `changed` that share what did not change with the copies before them
  // (src/lib/chat-snapshots.ts). The desktop app then takes the change as bytes, in which only
  // what changed is written anew: a streamed reply changes its conversation every few seconds,
  // and writing a 9.8 MB one as text each time held the page for 70 ms or more.
  copies?: Conversation[],
  // A detached copy of a live conversation, for the ones a save sends without `copies`: every
  // conversation, when none is named or the app asks for them all. Writing live conversations
  // as text made each of them reactive (src/lib/detached.ts).
  copy: (conversation: Conversation) => Conversation = detached,
): Promise<number> {
  let bytes = 0;
  if (desktop()) {
    const { conversations, ...index } = workspace;
    const order = conversations.map((c) => c.id);
    // Where this window holds its conversations light, each copy names the messages whose work
    // the app's files keep, told once, as the copy is made: the window can read the conversation
    // whole a moment later, and a copy sent again names what it named.
    const keptOf = new Map<Conversation, string[]>();
    const keptBy = (made: Conversation) => {
      let kept = keptOf.get(made);
      if (!kept) keptOf.set(made, (kept = keptIn(made)));
      return kept;
    };
    if (storeLight) for (const made of copies ?? []) keptBy(made);
    // Each conversation asked for: the copy the app then holds a change of, and the whole copy
    // sent with the messages it names light, for a whole one the app refuses.
    const asked = new Map<string, Conversation>();
    const sentWhole = new Map<string, { copy: Conversation; kept: string[] }>();
    // The conversations sent with the work a sync brought, which the files then hold.
    const took = new Map<string, Conversation>();
    // Those the app asked for whole, and those it asked for with the work its files hold.
    const resend = new Set<string>();
    const merged = new Map<string, Conversation>();
    // What changed in a conversation since the copy the app last took of it, or all of it.
    const changeOf = (made: Conversation, whole: boolean): ChatChange | undefined => {
      asked.set(made.id, made);
      const withWork = merged.get(made.id);
      if (withWork) return { id: made.id, whole: withWork };
      let kept = keptBy(made);
      const came = storeLight ? arrived.get(made.id) : undefined;
      const base = whole || came || resend.has(made.id) ? undefined : sentChats.get(made.id);
      if (base) return changeSince(made, base, kept, recording.get(made.id));
      let sent = made;
      if (came) {
        took.set(made.id, came);
        // A message the sync's copy lacks keeps what its file has of it.
        const held = messagesById([came]);
        sent = withSavedWork(made, kept, came);
        kept = kept.filter((message) => !held.has(message));
      }
      sentWhole.set(made.id, { copy: sent, kept });
      return { id: made.id, whole: sent, ...(kept.length ? { kept } : {}) };
    };
    // Named conversations, every conversation against what the app took of it, or, once the app
    // asked for everything, every conversation whole.
    let reach: 'named' | 'all' | 'whole' = changed ? 'named' : 'all';
    const send = async () => {
      asked.clear();
      sentWhole.clear();
      took.clear();
      const made: Iterable<Conversation> =
        reach === 'named'
          ? (copies ?? changed!.map(copy))
          : // Each copy is made as its turn to be sent comes.
            (function* () {
              for (const conversation of conversations) yield copy(conversation);
            })();
      const changes = (function* () {
        for (const each of made) {
          // Without the messages the app was asked to add, which its answer brings.
          const change = changeOf(withheld.without(each), reach === 'whole');
          if (change) yield change;
        }
      })();
      bytes = await askChanges(index, order, changes, { keep: reach === 'named' && !!copies });
    };
    for (let round = 0; ; round++) {
      try {
        await send();
        break;
      } catch (e) {
        const answer = String(e);
        // Whether the app took this change or not is unknown, so the next change of these
        // conversations carries each whole, as the window holds it.
        const giveUp = () => {
          for (const id of asked.keys()) sentChats.delete(id);
          return e;
        };
        if (round >= 4) throw giveUp();
        if (answer.includes(needsWholeWorkspace) && reach !== 'whole') {
          reach = 'whole';
          continue;
        }
        const whole = namedAfter(answer, mustSendWhole);
        if (whole.length) {
          for (const id of whole) resend.add(id);
          continue;
        }
        // The files do not hold the work of some conversations as this change expects: their
        // text moved on, or their work is gone. Those go whole, with what the files have of them.
        const refused = namedAfter(answer, needsSavedWork);
        if (!storeLight || !refused.length) throw giveUp();
        const saved = new Map<string, Conversation>();
        await readStored('read_saved_chats', refused, (c) => saved.set(c.id, c), false);
        for (const id of refused) {
          const sent = sentWhole.get(id);
          const made = asked.get(id);
          if (sent) merged.set(id, withSavedWork(sent.copy, sent.kept, saved.get(id)));
          else if (made) merged.set(id, withSavedWork(made, keptBy(made), saved.get(id)));
        }
      }
    }
    // The app holds each now as this window does, and the next change of it is told against it.
    for (const [id, made] of asked) sentChats.set(id, made);
    for (const [id, came] of took) if (arrived.get(id) === came) arrived.delete(id);
    notifyDesktop(workspace);
  } else {
    // A queued save from a former session must never be written to the new user's cache.
    if (!scope || scope !== workspaceStorageScope()) return 0;
    const store = await workspaceStore();
    // Written from plain copies, each conversation's made as its turn comes and let go once it
    // is text: writing the live state as text made every conversation of it reactive, and the
    // save each start makes of every one kept twice the workspace in Svelte's proxies, which with
    // the rest made iOS close the Viewer as it started (2026-12-09, src/lib/detached.ts).
    const index: Record<string, unknown> = {};
    for (const key of Object.keys(workspace))
      if (key !== 'conversations') index[key] = detached(liveField(workspace, key));
    const live = liveField(workspace, 'conversations') as Conversation[];
    const conversations: Conversation[] = [];
    for (let at = 0; at < (liveField(live, 'length') as number); at++)
      conversations.push(liveField(live, at) as Conversation);
    await saveBrowserWorkspace(
      store,
      scope,
      { ...(index as Omit<Workspace, 'conversations'>), conversations },
      changed,
      () => scope === workspaceStorageScope(),
      (conversation) => syncedChat(detached(conversation)),
      unpublishedHere(),
      lightPages,
    );
  }
  updatePendingBadge(iconCount(workspace));
  return bytes;
}
// Unsent drafts are saved on this device, and go to the relay's drafts store (relay/drafts.ts)
// rather than the workspace, its exports or its sync. Their images are kept beside them
// (`keepDraftImages`), and go to the relay's image store (`shareDraftImage`).
export async function loadDrafts(scope = workspaceStorageScope()): Promise<unknown> {
  if (desktop()) return invoke('load_drafts');
  if (!scope) return null;
  const saved = localStorage.getItem(`${scope}:drafts`);
  return saved === null ? null : JSON.parse(saved);
}
export async function saveDrafts(
  drafts: SavedDrafts,
  scope = workspaceStorageScope(),
): Promise<void> {
  // A save queued by a former session must never reach another workspace's storage.
  if (!scope || scope !== workspaceStorageScope()) return;
  if (desktop()) await invoke('save_drafts', { drafts });
  else if (drafts.drafts.length) localStorage.setItem(`${scope}:drafts`, JSON.stringify(drafts));
  else localStorage.removeItem(`${scope}:drafts`);
  // An image no draft names any more goes, the desktop's with its image store's next sweep, and is
  // kept again if it is attached again.
  const named = draftImageHashes(drafts.drafts);
  const left = [...keptDraftImages.keys()].filter((hash) => !named.has(hash));
  for (const hash of left) keptDraftImages.delete(hash);
  if (left.length && !desktop())
    void workspaceStore()
      .then((store) => pruneDraftImages(store, localStorage, scope))
      .catch(() => {});
}
export async function detectProviders(): Promise<ProviderStatus[]> {
  if (desktop()) return invoke('detect_providers');
  return providerIds.map((id) => ({
    id,
    installed: false,
    version: null,
    auth: 'unknown',
    detail: 'Open the desktop app to use installed CLIs.',
  }));
}
export async function runAgent(
  request: RunRequest,
  onEvent: (event: RunEvent) => void,
): Promise<'complete' | 'cancelled'> {
  // Another computer reads the reply's images from the relay, which must hold them first.
  if (remoteTarget(request.agent.connectionId)) {
    const hashes = request.messages.flatMap((message) => imageHashes({ messages: [message] }));
    if (hashes.length) {
      if (!relayStoresImages) throw new Error(oldRelayImages);
      if ((await publishImages(hashes)).size)
        throw new Error(
          'An image in this chat is not on the relay yet. Open the chat on the computer that attached it while it is connected, then send again.',
        );
    }
  }
  return routed(
    'run',
    { request, connectionId: request.agent.connectionId },
    request.agent.connectionId,
    (event) => {
      if (event.kind === 'skillschanged') {
        invalidateSources();
      } else onEvent(event);
    },
    request.runId,
  );
}
/**
 * A reply this computer runs that this window may follow (src-tauri/core/src/reply_feed.rs): a window
 * that reloads takes up again each reply its document saved as running.
 */
export type LiveRun = {
  runId: string;
  conversationId?: string;
  job: boolean;
  ended: boolean;
  // The message another chat sent, whose turn of the chat's parked CLI the reply took over.
  peer?: PeerTurn;
  // Or what reported of the chat's background work, which began such a turn.
  report?: ReportTurn;
  // The number of its newest event, which a window holding less while nothing arrives follows it
  // again from (src/lib/reply-feed.ts).
  seq?: number;
};
const liveRunSchema = z.object({
  runId: z.string().min(1),
  conversationId: z.string().optional(),
  job: z.boolean(),
  ended: z.boolean(),
  peer: peerTurnSchema.optional().catch(undefined),
  report: reportTurnSchema.optional().catch(undefined),
  seq: z.number().int().nonnegative().optional().catch(undefined),
});
/** The replies this computer runs, and those that ended while no window followed them. */
export async function liveRuns(): Promise<LiveRun[]> {
  if (!desktop()) return [];
  const live = await invoke<unknown>('live_runs');
  return Array.isArray(live) ? z.array(liveRunSchema).parse(live) : [];
}
/**
 * Follows a reply this computer runs from this window, which reloaded since the reply began: its
 * events so far come again, then the rest as they come, and the answer is its end.
 */
export async function followRun(
  runId: string,
  onEvent: (event: RunEvent) => void,
): Promise<'complete' | 'cancelled'> {
  if (!desktop()) throw new Error('Only the computer running a reply follows it this way.');
  const channel = replyFeeds.open(runId, (event) => {
    if (event.kind === 'skillschanged') invalidateSources();
    else onEvent(event);
  });
  ownRuns.add(runId);
  try {
    return await invoke('follow_run', { runId, onEvent: channel });
  } finally {
    replyFeeds.close(runId, channel);
    ownRuns.delete(runId);
  }
}
/**
 * Replies other devices asked for that ran on while this window reloaded. Their requests go on
 * publishing them once the relay answers (`resumeJob`); `unresumedJobs` hands back those it never
 * took, which the window then follows on its own.
 */
export function resumeJobs(runIds: string[]) {
  for (const runId of runIds) jobsToResume.add(runId);
}
export function unresumedJobs(): string[] {
  const left = [...jobsToResume].filter((runId) => !resumingJobs.has(runId));
  for (const runId of left) jobsToResume.delete(runId);
  return left;
}
const resumingJobs = new Set<string>();
async function resumeJob(runId: string, generation: number) {
  if (!runtime || resumingJobs.has(runId)) return;
  resumingJobs.add(runId);
  try {
    const response = await relayRaw('GET', `v1/jobs/${runId}`);
    if (generation !== relayGeneration || !jobsToResume.has(runId)) return;
    jobsToResume.delete(runId);
    const job = response.status === 200 ? (response.body as RelayJob) : undefined;
    if (
      job?.method === 'run' &&
      job.id === runId &&
      job.target === runtime.installation.id &&
      (job.status === 'running' || job.status === 'queued') &&
      !workerRuns.has(runId)
    ) {
      workerRuns.set(runId, job);
      void executeJob(job, true);
    }
    // The device that asked no longer follows its request: the reply still ends here, in the chat
    // this computer publishes.
    else runtime.followReply?.(runId);
  } catch {
    // The relay did not answer: the next poll asks again.
  } finally {
    resumingJobs.delete(runId);
  }
}
export async function cancelRun(runId: string, connectionId?: string, waitForCompletion = false) {
  if (remoteRuns.has(runId) || remoteTarget(connectionId)) {
    const generation = relayGeneration;
    const currentSession = () => {
      if (generation !== relayGeneration || !relayConnected)
        throw new Error('The private workspace connection changed. Cancellation was not replayed.');
    };
    currentSession();
    for (const began = Date.now(); ; await pause(lookEvery)) {
      currentSession();
      try {
        await relayApi('POST', `v1/jobs/${runId}/cancel`);
        break;
      } catch (error) {
        // A relay that started again hears of it from its computer within a moment, unless an earlier
        // release runs there or nobody asked that one for it.
        const unknown = error instanceof RelayResponseError && error.status === 404;
        if (!unknown || !runsElsewhere(runId) || Date.now() - began >= toldAnew) throw error;
      }
    }
    if (remoteRuns.has(runId)) stoppedRuns.add(runId);
    currentSession();
    if (waitForCompletion) {
      const deadline = Date.now() + 20_000;
      while (true) {
        currentSession();
        const job = await relayApi<RelayJob>('GET', `v1/jobs/${runId}`);
        currentSession();
        if (['complete', 'cancelled', 'error'].includes(job.status)) break;
        if (Date.now() >= deadline)
          throw new Error(
            'The computer has not confirmed stopping the response. Try again when it is connected.',
          );
        await new Promise((resolve) => setTimeout(resolve, 250));
      }
      // Merge the host's final checkpoint before publishing the deletion.
      while (relayBusy) {
        currentSession();
        if (Date.now() >= deadline) throw new Error('Sync is still busy. Try deleting again.');
        await new Promise((resolve) => setTimeout(resolve, 100));
      }
      currentSession();
      await pollRelay();
      currentSession();
    }
    return;
  }
  await invoke('cancel_run', { runId, waitForCompletion });
}
/**
 * Release the CLI process this computer keeps parked for a conversation deleted or rewound
 * here, or deleted on another device and removed here by sync. Nothing else ends one: a
 * parked process stays until the user closes its chat.
 */
export async function releaseConversation(
  conversationId: string,
  connectionId?: string,
  /** The chat is closed (moved to History or deleted): what its work held goes too. */
  closed = false,
) {
  if (!desktop() || remoteTarget(connectionId)) return;
  await invoke('release_conversation', { conversationId, closed });
}
/**
 * The user moved a chat to History, which closes it: the computer that runs it releases its
 * parked CLI process and lets go of what the chat's work held (its lease folder,
 * src-tauri/core/src/leases.rs), asked through a relay job from another device. History moves
 * arriving by sync close nothing, since another desktop's startup sends them too.
 */
export async function closeConversation(conversationId: string, connectionId?: string) {
  if (!connectionId || !remoteTarget(connectionId))
    return releaseConversation(conversationId, undefined, true);
  await routed('release', { conversationId, connectionId, closed: true }, connectionId);
}
/**
 * Ends a chat's parked CLI process on the computer that runs it, asked through a relay job from
 * another device, while what its work holds stays (its lease folder, its turns): a workflow's chat
 * between its replies (docs/promises/reservations.md).
 */
export async function releaseChatProcess(conversationId: string, connectionId?: string) {
  if (!connectionId || !remoteTarget(connectionId)) return releaseConversation(conversationId);
  await routed('release', { conversationId, connectionId }, connectionId);
}
/**
 * Lets go of what chats no longer open held on this computer (src-tauri/core/src/leases.rs): every
 * lease folder but those of `open`, the chats still open, as it starts.
 */
export async function pruneLeases(open: string[]): Promise<number> {
  if (!desktop()) return 0;
  return z.number().parse(await invoke('prune_leases', { open }));
}
/**
 * Removes the worktrees on this computer that no chat works in any more, as it starts: `open`
 * holds the folders of the chats there are. One that holds work stays.
 */
export async function pruneWorktrees(open: ChatLocation[]): Promise<void> {
  if (desktop()) await invoke('prune_worktrees', { open });
}
type UndoResult = { files: string[]; undone: boolean; marks?: UndoneMark[] };
/** How the replies an Undo was about are marked now. An earlier release says only that every edit is undone. */
const undoneMarks = (result: UndoResult, runId: string): UndoneMark[] =>
  result.marks?.length ? result.marks : result.undone ? [{ runId, filesUndone: true }] : [];
export async function undoFiles(
  conversationId: string,
  runId: string,
  connectionId: string | undefined,
  commit = false,
): Promise<{ files: string[]; undone: boolean; marks: UndoneMark[] }> {
  const result = await routed<UndoResult>(
    'undoFiles',
    { conversationId, runId, connectionId, commit },
    connectionId,
  );
  if (
    !result ||
    !Array.isArray(result.files) ||
    !result.files.every((p) => typeof p === 'string') ||
    typeof result.undone !== 'boolean' ||
    !undoneMarksSchema.optional().safeParse(result.marks).success
  )
    throw new Error('The execution computer returned an invalid Undo result.');
  return { ...result, marks: undoneMarks(result, runId) };
}
export async function answerQuestion(runId: string, answer: QuestionAnswer, connectionId?: string) {
  return routed<void>(
    'answer',
    { runId, answer: answerSchema.parse(answer), connectionId },
    connectionId,
  );
}
const stayedSchema = z.array(z.object({ chat: z.string(), error: z.string() }));
/** A chat that did not go on after a stop, and why. */
export type Stayed = z.infer<typeof stayedSchema>[number];
/**
 * Has chats a stop cut off go on from there (src/lib/cut-off.ts), each through the app of the computer
 * that runs it (src-tauri/core/src/sends/after_stop.rs), from the reply it ended in as its user saw it,
 * with the settings they chose for it last, which that computer may have yet to hear of, and what they
 * answer to what that reply had asked. Says which could not.
 */
export async function goOnAfterStop(
  chats: readonly {
    chat: string;
    reply: string;
    settings: ChatSettings;
    answer?: QuestionAnswer;
  }[],
): Promise<Stayed[]> {
  const hosts = new Map<string | undefined, (typeof chats)[number][]>();
  for (const chat of chats) {
    const host = remoteTarget(chat.settings.connectionId);
    hosts.set(host, [...(hosts.get(host) ?? []), chat]);
  }
  const each = [...hosts.values()].map(async (own) => {
    const connectionId = own[0].settings.connectionId;
    const asked = own.map(({ chat, reply, settings, answer }) => ({
      chat,
      reply,
      settings: chatSettingsSchema.parse(settings),
      ...(answer ? { answer: answerSchema.parse(answer) } : {}),
    }));
    try {
      const args = { connectionId, chats: asked };
      return stayedSchema.parse(await routed('goOn', args, connectionId));
    } catch (error) {
      const why = String(error).replace(/^Error: /, '');
      return asked.map(({ chat }) => ({ chat, error: why }));
    }
  });
  return (await Promise.all(each)).flat();
}
export async function manageElicitation(
  runId: string,
  input: ElicitationInput,
  connectionId?: string,
): Promise<unknown> {
  return routed(
    'elicitation',
    { runId, input: elicitationInputSchema.parse(input), connectionId },
    connectionId,
  );
}
export async function steerRun(runId: string, input: SteeringMessage, connectionId?: string) {
  return routed<void>(
    'steer',
    { runId, input: steeringMessageSchema.parse(input), connectionId },
    connectionId,
  );
}
/**
 * Signs in to a connection's CLI on this computer. Claude Code and Codex sign in without a
 * terminal: their page opens in the browser, and the returned sign-in is followed through
 * `watchSignIns`. Antigravity opens its own terminal and returns null.
 */
export async function signIn(
  provider: string,
  connectionId?: string,
  onView?: (view: SignInView) => void,
): Promise<SignInView | null> {
  if (connectionId && remoteTarget(connectionId))
    return remoteSignIn(provider, connectionId, onView);
  const view = await invoke<unknown>('sign_in', { provider, connectionId });
  return view == null ? null : signInViewSchema.parse(view);
}
// Sign-ins this window opened on other computers, by the id their computer gave them: the relay
// job that follows each, and the connection it signs in.
const remoteSignIns = new Map<string, { job: string; connectionId: string }>();
/**
 * Opens a sign-in on the computer that runs this connection, through the relay: its CLI waits
 * there, opening nothing, while this window shows the page and the code (Codex's device code, or
 * the one Claude's page shows, pasted back here). Resolves once the page is known; later changes,
 * up to the end, go to `onView`.
 */
function remoteSignIn(
  provider: string,
  connectionId: string,
  onView?: (view: SignInView) => void,
): Promise<SignInView> {
  const job = crypto.randomUUID();
  return new Promise<SignInView>((resolve, reject) => {
    let started: SignInView | undefined;
    const seen = (value: unknown) => {
      const view = signInViewSchema.safeParse(value);
      if (!view.success) return;
      if (started) {
        onView?.(view.data);
        return;
      }
      started = view.data;
      remoteSignIns.set(view.data.id, { job, connectionId });
      resolve(view.data);
    };
    // Its end, as its computer reported it, or as the request ended without saying.
    const ended = (message: string, phase: 'failed' | 'cancelled') => {
      if (!started) reject(new Error(message || 'Sign-in was cancelled.'));
      else
        onView?.({
          ...started,
          phase,
          url: undefined,
          code: false,
          codeExpected: false,
          userCode: undefined,
          message,
        });
    };
    routed<unknown>('signIn', { provider, connectionId }, connectionId, seen, job)
      .then((result) => {
        if (result === 'cancelled') ended('', 'cancelled');
        else if (!signInViewSchema.safeParse(result).success)
          ended('The sign-in ended without saying how.', 'failed');
        else if (!started) reject(new Error('The sign-in ended before it showed its page.'));
        else seen(result);
      })
      .catch((error) => ended(String(error instanceof Error ? error.message : error), 'failed'))
      .finally(() => {
        if (started) remoteSignIns.delete(started.id);
      });
  });
}
/**
 * A sign-in another device opened on this computer: started without opening a page here, and
 * followed through this computer's own sign-in events until it ends, each state going to that
 * device as the job's event.
 */
async function hostSignIn(
  args: Record<string, unknown>,
  onEvent?: (event: RunEvent) => void,
): Promise<SignInView> {
  const send = (view: SignInView) => onEvent?.(view as unknown as RunEvent);
  let id: string | undefined;
  const early: SignInView[] = [];
  let finish!: (view: SignInView) => void;
  const ended = new Promise<SignInView>((resolve) => (finish = resolve));
  const take = (view: SignInView) => {
    if (view.id !== id) return;
    send(view);
    if (view.phase !== 'waiting') finish(view);
  };
  const stop = await listen<unknown>('studio-sign-in', ({ payload }) => {
    const view = signInViewSchema.safeParse(payload);
    if (!view.success) return;
    if (id) take(view.data);
    else early.push(view.data);
  });
  try {
    const first = signInViewSchema.parse(
      await invoke('sign_in', {
        provider: args.provider,
        connectionId: args.connectionId,
        remote: true,
      }),
    );
    id = first.id;
    send(first);
    for (const view of early) take(view);
    return await ended;
  } finally {
    stop();
  }
}
/** The sign-ins this computer waits on, for a window that opens or reloads. */
export async function listSignIns(): Promise<SignInView[]> {
  if (!desktop()) return [];
  return z.array(signInViewSchema).parse(await invoke('sign_ins'));
}
/** Sends the code a Claude sign-in page showed to the CLI waiting for it. */
export async function submitSignInCode(id: string, code: string): Promise<SignInView> {
  const remote = remoteSignIns.get(id);
  if (remote)
    return signInViewSchema.parse(
      await routed(
        'signInCode',
        { connectionId: remote.connectionId, id, code },
        remote.connectionId,
      ),
    );
  return signInViewSchema.parse(await invoke('sign_in_code', { id, code }));
}
export async function cancelSignIn(id: string): Promise<void> {
  const remote = remoteSignIns.get(id);
  // The computer running it stops it once the relay says so.
  if (remote) await relayApi('POST', `v1/jobs/${remote.job}/cancel`);
  else await invoke('cancel_sign_in', { id });
}
export async function watchSignIns(update: (view: SignInView) => void): Promise<() => void> {
  if (!desktop()) return () => {};
  return listen<unknown>('studio-sign-in', ({ payload }) => {
    const view = signInViewSchema.safeParse(payload);
    if (view.success) update(view.data);
  });
}
/**
 * Opens a console window on this computer, in the chat's folder, and runs one code block of a
 * reply there (`src-tauri/core/src/console.rs`). A console opens only where it is seen, so a chat
 * another computer runs has no Run. Resolves with the name of the shell that opened.
 */
export async function runInConsole(
  settings: Pick<ChatSettings, 'provider' | 'connectionId'>,
  conversationId: string,
  location: ChatLocation | undefined,
  shell: ConsoleShell,
  code: string,
): Promise<string> {
  if (!desktop() || remoteTarget(settings.connectionId))
    throw new Error(
      'A console opens on the computer that runs this chat. Open Agent Studio there to run this code.',
    );
  const opened = await invoke<{ shell?: unknown } | null>('run_in_console', {
    provider: settings.provider,
    connectionId: settings.connectionId ?? null,
    conversationId,
    location: location ?? null,
    shell,
    code,
  });
  const name = opened?.shell;
  return typeof name === 'string' && name ? name : 'a console';
}
/**
 * A screen's request, answered by the computer that keeps it (`manage_screen`, src-tauri/src/
 * screens.rs): this one directly, another through its relay job. `environmentId` names that
 * computer, or one of its WSL distributions; the request names the screen by its id alone.
 */
async function screenRequest(environmentId: string, request: ScreenRequest): Promise<unknown> {
  try {
    return await routed('screens', { environmentId, request });
  } catch (e) {
    // A relay older than screens, or than their groups, refuses their requests as an invalid
    // payload.
    if (e instanceof RelayResponseError && e.status === 400)
      throw new Error(
        `The relay does not route ${/Group|moveScreen/.test(request.op) ? 'screen groups' : request.op === 'command' ? 'workflow commands' : 'screens'} yet. It does once it runs the Agent Studio release that brings them.`,
      );
    throw e;
  }
}
/**
 * The screens one computer keeps, named by an environment it owns, and the groups it files them
 * in; a computer of a release before groups reports none.
 */
export async function listScreens(
  environmentId: string,
): Promise<{ screens: ScreenSummary[]; groups?: ScreenGroup[] }> {
  const answer = (await screenRequest(environmentId, { op: 'list' })) as {
    screens?: unknown;
    groups?: unknown;
  };
  return {
    screens: z.array(screenSummarySchema).parse(answer?.screens ?? []),
    ...(answer?.groups === undefined
      ? {}
      : { groups: z.array(screenGroupSchema).parse(answer.groups) }),
  };
}
/**
 * Changes how a computer's screens are grouped, routed by an environment of that computer: a
 * new group, a renamed, moved or removed one, or a screen filed in a group. It answers with the
 * groups as they are then.
 */
export async function regroupScreens(
  environmentId: string,
  request: Extract<
    ScreenRequest,
    { op: 'createGroup' | 'renameGroup' | 'moveGroup' | 'deleteGroup' | 'moveScreen' }
  >,
): Promise<ScreenGroups> {
  try {
    return screenGroupsSchema.parse(await screenRequest(environmentId, request));
  } catch (e) {
    // A computer of a release before groups knows no such request.
    if (/unknown variant/.test(e instanceof Error ? e.message : String(e)))
      throw new Error('This computer’s Agent Studio does not group screens yet.');
    throw e;
  }
}
export async function readScreen(environmentId: string, id: string): Promise<ScreenDetail> {
  return screenDetailSchema.parse(await screenRequest(environmentId, { op: 'read', id }));
}
/** Runs one of a screen's actions and waits for its end, as workflow steps run them. */
export async function runScreenAction(
  environmentId: string,
  id: string,
  action: string,
  params: Record<string, unknown>,
): Promise<ScreenOutcome> {
  return screenOutcomeSchema.parse(
    await screenRequest(environmentId, { op: 'run', id, action, params }),
  );
}
/**
 * Starts a workflow's command (a Command step's, a Watch trigger's) as a job on the computer of
 * `environmentId`, in `folder` as that environment reaches it, or its home folder. The job is
 * kept under `owner`, its run or workflow, until its end is read.
 */
export async function startWorkflowCommand(
  environmentId: string,
  owner: string,
  command: {
    folder: string;
    shell: 'bash' | 'powershell';
    script: string;
    params: Record<string, string>;
    timeout?: number;
  },
): Promise<ScreenJob> {
  return screenJobSchema.parse(
    await screenRequest(environmentId, {
      op: 'command',
      id: owner,
      environmentId,
      folder: command.folder,
      shell: command.shell,
      script: command.script,
      ...(Object.keys(command.params).length ? { params: command.params } : {}),
      ...(command.timeout ? { timeout: command.timeout } : {}),
    }),
  );
}
/**
 * How a workflow's command ended, what it waits for at the reservations gate before it starts,
 * or undefined while it runs. Reading its end takes its output from its computer, which keeps it
 * no longer.
 */
export async function workflowCommandOutcome(
  environmentId: string,
  owner: string,
  job: string,
): Promise<
  | {
      exitCode: number | null;
      stdout: string;
      stderr: string;
      timedOut: boolean;
      stopped: boolean;
      interrupted: boolean;
    }
  | { waiting: string }
  | undefined
> {
  const state = await screenJobOutput(environmentId, owner, job, Number.MAX_SAFE_INTEGER, {
    peek: true,
  });
  if (state.job.state === 'running')
    return state.job.waiting ? { waiting: state.job.waiting } : undefined;
  const whole = await screenJobOutput(environmentId, owner, job, 0);
  let stdout = '';
  let stderr = '';
  for (const chunk of whole.chunks)
    if (chunk.stream === 'stderr') stderr += chunk.text;
    else stdout += chunk.text;
  const record = whole.job;
  return {
    exitCode: record.state === 'failed' ? null : (record.exitCode ?? null),
    stdout,
    // A command that never ran says why.
    stderr: record.state === 'failed' ? (record.error ?? 'Its command could not run.') : stderr,
    timedOut: !!record.timedOut,
    stopped: record.state === 'stopped',
    interrupted: record.state === 'interrupted',
  };
}
/**
 * Starts one of a screen's actions, or a command its page passes, as a job on its computer. It
 * goes on whoever follows it; a kept job stays until a page forgets it.
 */
export async function startScreenJob(
  environmentId: string,
  id: string,
  start: {
    action?: string;
    command?: ScreenCommand;
    params?: Record<string, unknown>;
    keep?: boolean;
  },
): Promise<ScreenJob> {
  return screenJobSchema.parse(await screenRequest(environmentId, { op: 'start', id, ...start }));
}
/** A screen's jobs on its computer, the newest first. */
export async function screenJobs(environmentId: string, id: string): Promise<ScreenJob[]> {
  const answer = (await screenRequest(environmentId, { op: 'jobs', id })) as { jobs?: unknown };
  return z.array(screenJobSchema).parse(answer?.jobs ?? []);
}
/**
 * A job's output from byte `after` of its log, waiting a while for some when asked to. A page's
 * read of a job's end lets a job that is not kept go; `peek` reads without that.
 */
export async function screenJobOutput(
  environmentId: string,
  id: string,
  job: string,
  after: number,
  { wait = false, peek = false }: { wait?: boolean; peek?: boolean } = {},
): Promise<ScreenOutput> {
  return screenOutputSchema.parse(
    await screenRequest(environmentId, { op: 'output', id, job, after, wait, peek }),
  );
}
export async function stopScreenJob(
  environmentId: string,
  id: string,
  job: string,
): Promise<ScreenJob> {
  return screenJobSchema.parse(await screenRequest(environmentId, { op: 'stop', id, job }));
}
export async function forgetScreenJob(environmentId: string, id: string, job: string) {
  await screenRequest(environmentId, { op: 'forget', id, job });
}
/**
 * Calls an MCP tool for a screen through the CLI of an account where the screen runs, or in the
 * place named: the account named first, then the others there until one has the server.
 */
export async function callScreenTool(
  environmentId: string,
  id: string,
  server: string,
  tool: string,
  args: Record<string, unknown>,
  reach: { where?: string; account?: string } = {},
): Promise<ScreenToolResult> {
  return screenToolResultSchema.parse(
    await screenRequest(environmentId, { op: 'mcp', id, server, tool, arguments: args, ...reach }),
  );
}
/** The MCP servers an account has where the screen runs, or in the place named. */
export async function screenMcpServers(
  environmentId: string,
  id: string,
  reach: { where?: string; account?: string } = {},
): Promise<ScreenServers> {
  return screenServersSchema.parse(
    await screenRequest(environmentId, { op: 'tools', id, ...reach }),
  );
}
/** A model's answer to a screen's question, from the screen's account without tools. */
export async function askScreenModel(
  environmentId: string,
  id: string,
  question: { prompt: string; model?: string; system?: string },
): Promise<string> {
  const answer = (await screenRequest(environmentId, { op: 'ask', id, ...question })) as {
    text?: unknown;
  };
  return z.string().parse(answer?.text);
}
export async function deleteScreen(environmentId: string, id: string): Promise<void> {
  await screenRequest(environmentId, { op: 'delete', id });
}
/** The values a screen keeps on its computer with `studio.save`. */
export async function loadScreenData(
  environmentId: string,
  id: string,
): Promise<Record<string, unknown>> {
  const answer = (await screenRequest(environmentId, { op: 'load', id })) as { values?: unknown };
  return z.record(z.string(), z.unknown()).parse(answer?.values ?? {});
}
export async function saveScreenData(
  environmentId: string,
  id: string,
  key: string,
  value: unknown,
): Promise<void> {
  await screenRequest(environmentId, { op: 'save', id, key, value });
}
/**
 * The icon a linked site serves for itself, read on this computer for a reply's link marks.
 * A paired browser asks its relay instead, since its window may not load one itself.
 */
export async function siteIcon(origin: string): Promise<string | null> {
  if (desktop()) return (await invoke<string | null>('site_icon', { origin })) ?? null;
  // A paired browser has its relay read the icon: its own window may load images from that
  // origin alone, and the relay keeps one reading for every device.
  const read = await relayApi<{ icon?: string | null }>(
    'GET',
    `v1/icon/${encodeURIComponent(origin)}`,
  );
  return read?.icon ?? null;
}
export async function openLink(url: string) {
  if (!/^https?:\/\//i.test(url)) return;
  if (desktop()) {
    const { openUrl } = await import('@tauri-apps/plugin-opener');
    await openUrl(url);
  } else window.open(url, '_blank', 'noopener,noreferrer');
}

// ---- claude.ai artifacts inside the window (src-tauri/src/claude_pages.rs) --------------------

/** Where a view's slot is in the window, in CSS pixels. */
export type PagePlace = { x: number; y: number; width: number; height: number };
/** What a view asks of the claude.ai pane of its account: the artifact, and where it shows. */
export type PageRequest = {
  view: string;
  account: string;
  url: string;
  load: string;
  /** None while the view is hidden or something covers its slot. */
  bounds?: PagePlace;
  dark: boolean;
  /** Why it hides the pane, for the app's journal of the panes. */
  why?: string;
};
/**
 * Whether this window shows claude.ai artifacts inside itself, in a WebView2 of their own over
 * the panel holding them; elsewhere they open in the browser.
 */
export const claudePagesInApp = (): boolean =>
  desktop() && runtime?.installation.platform === 'windows' && !serverHost();
let pageRequests = 0;
// The app carries out the pane requests one after another, in the order the page made them:
// sent at once, a later one could get there first, and an earlier one it dropped could leave a
// pane as it was.
let pageTurn: Promise<unknown> = Promise.resolve();
function inTurn<T>(work: () => Promise<T>): Promise<T> {
  const done = pageTurn.then(work, work);
  pageTurn = done.catch(() => {});
  return done;
}
export async function showClaudePage(request: PageRequest): Promise<void> {
  watchPageFocus();
  const seq = ++pageRequests;
  await inTurn(() =>
    invoke('claude_page', { request: { ...request, bounds: request.bounds ?? null, seq } }),
  );
}
/** Closes the claude.ai sessions of every account but `keep`, whose artifacts chats still show. */
export async function closeClaudePages(keep: string[]): Promise<void> {
  if (claudePagesInApp()) await inTurn(() => invoke('close_claude_pages', { keep }));
}
// Whether a claude.ai pane has keyboard focus, which this window then still has, and when one
// last gave it back.
const pageFocus = { focused: false, left: 0 };
let pageFocusWatched = false;
function watchPageFocus() {
  if (pageFocusWatched || !desktop()) return;
  pageFocusWatched = true;
  void listen<unknown>('studio-claude-page-focus', ({ payload }) => {
    const focused = payload === true;
    if (pageFocus.focused && !focused) pageFocus.left = Date.now();
    pageFocus.focused = focused;
    // The chat beside the pane is still the one read.
    void publishNotificationView();
  });
}
const pageEnds = new Set<(account: string) => void>();
let pageEndsWatched = false;
/** Hears of the claude.ai panes that ended with their browser process, which Reload builds again. */
export function onClaudePageEnded(listener: (account: string) => void): () => void {
  if (!pageEndsWatched && desktop()) {
    pageEndsWatched = true;
    void listen<unknown>('studio-claude-page-ended', ({ payload }) => {
      if (typeof payload === 'string') for (const heard of pageEnds) heard(payload);
    });
  }
  pageEnds.add(listener);
  return () => void pageEnds.delete(listener);
}
const pageFailures = new Set<(account: string, error: string) => void>();
let pageFailuresWatched = false;
/** Hears of the claude.ai panes that could not start, and why: Reload tries again. */
export function onClaudePageFailed(listener: (account: string, error: string) => void): () => void {
  if (!pageFailuresWatched && desktop()) {
    pageFailuresWatched = true;
    void listen<unknown>('studio-claude-page-failed', ({ payload }) => {
      const failure = payload as { account?: unknown; error?: unknown } | null;
      if (typeof failure?.account === 'string' && typeof failure.error === 'string')
        for (const heard of pageFailures) heard(failure.account, failure.error);
    });
  }
  pageFailures.add(listener);
  return () => void pageFailures.delete(listener);
}
/** Whether keyboard focus is in this window: in its page, or in a claude.ai pane over it. */
export const windowFocused = () =>
  typeof document !== 'undefined' && (document.hasFocus() || pageFocus.focused);
/** Whether the page took focus back from a claude.ai pane just now, rather than from another app. */
export const backFromClaudePage = () => pageFocus.focused || Date.now() - pageFocus.left < 1000;

// ---- Workflows (docs/promises/workflows.md)
// ------------------------------------------------------------

/** The relay's workflow store revision from its revision answer, or undefined without one. */
let relayWorkflows: number | undefined;
const workflowRevisionListeners = new Set<(revision: number | undefined) => void>();
function noteWorkflows(value: unknown) {
  const next =
    typeof value === 'number' && Number.isSafeInteger(value) && value >= 0 ? value : undefined;
  if (next === relayWorkflows) return;
  relayWorkflows = next;
  for (const listener of workflowRevisionListeners) listener(next);
}
/**
 * Tells the listeners of the store again once the connection is made: they heard of it while it
 * was being made, when `relayWorkflowRevision` still said there was none, and it stays the same
 * until the store changes (2026-11-28, after a desktop that reached the relay a while after it
 * started answered workflow_list from its own empty store).
 */
function announceWorkflows() {
  if (relayWorkflows === undefined) return;
  for (const listener of workflowRevisionListeners) listener(relayWorkflows);
}
/**
 * The relay's store of unsent drafts (relay/drafts.ts), as its last answer named it. A server
 * host, where nobody writes, takes no part.
 */
let relayDraftStore: DraftStore | undefined;
const draftStoreListeners = new Set<(store: DraftStore | undefined) => void>();
const draftStoreSchema = z.object({
  id: z.string().min(1),
  revision: z.number().int().nonnegative().max(Number.MAX_SAFE_INTEGER),
});
/** `images`: whether the relay keeps the images drafts name, which one from before them would not. */
function noteDrafts(value: unknown, images = false) {
  const read = draftStoreSchema.safeParse(value);
  const next = read.success && !serverHost() ? { ...read.data, images } : undefined;
  if (
    next?.id === relayDraftStore?.id &&
    next?.revision === relayDraftStore?.revision &&
    next?.images === relayDraftStore?.images
  )
    return;
  relayDraftStore = next;
  for (const listener of draftStoreListeners) listener(next);
}
function announceDrafts() {
  if (relayDraftStore) for (const listener of draftStoreListeners) listener(relayDraftStore);
}
/** The relay's drafts store, while this device reaches one that has it. */
export const relayDrafts = () => (relayConnected ? relayDraftStore : undefined);
export function watchRelayDrafts(listener: (store: DraftStore | undefined) => void) {
  draftStoreListeners.add(listener);
  return () => void draftStoreListeners.delete(listener);
}
async function draftsCall(path: string, body: unknown): Promise<DraftAnswer> {
  const answer = await relayApi<DraftAnswer>('POST', path, body);
  // Where the store now stands, which the next poll has nothing to tell of.
  if (relayDraftStore) relayDraftStore = { ...relayDraftStore, ...draftStoreSchema.parse(answer) };
  return answer;
}
/** The drafts that changed after a revision of the store. */
export const readRelayDrafts = (since: number) => draftsCall('v1/drafts/read', { since });
/** Sends drafts, and answers as a read does, with those the store now holds of all it was sent. */
export const writeRelayDrafts = (since: number, drafts: SentDraft[]) =>
  draftsCall('v1/drafts/write', { since, drafts });
/** The revision of the relay's workflow store, while this device reaches one that has it. */
export const relayWorkflowRevision = () => (relayConnected ? relayWorkflows : undefined);
export function watchRelayWorkflows(listener: (revision: number | undefined) => void) {
  workflowRevisionListeners.add(listener);
  return () => void workflowRevisionListeners.delete(listener);
}
/**
 * The address of a webhook trigger: the relay starts a run of the workflow from each POST to it.
 * Only a relay with the workflow store has webhooks.
 */
export function workflowHookUrl(workflowId: string, nodeId: string, secret: string) {
  if (relayWorkflowRevision() === undefined) return undefined;
  const base = desktop() ? relayUrl : window.location.origin;
  if (!base) return undefined;
  return `${base.replace(/\/+$/, '')}/v1/hooks/${workflowId}/${encodeURIComponent(nodeId)}/${secret}`;
}
/** A request of the relay's workflow store. */
export function workflowRelay(
  method: 'POST' | 'PUT',
  path: string,
  body: unknown,
): Promise<{ status: number; body: any }> {
  return relayRaw(method, `v1/workflows/${path}`, body);
}
/** The files of this computer's own workflow store, in app data. */
export const workflowFiles = {
  read: (name: string) =>
    invoke<string | null>('workflow_file_read', { name }).then((text) => text ?? undefined),
  write: (name: string, text: string) => invoke<void>('workflow_file_write', { name, text }),
  remove: (name: string) => invoke<void>('workflow_file_remove', { name }),
  names: () => invoke<string[]>('workflow_file_names'),
};
export const workflowCallSchema = z.object({
  id: z.string().uuid(),
  runId: z.string().uuid(),
  conversationId: z.string().uuid(),
  connectionId: z.string().uuid().nullable().optional(),
  tool: z.string().min(1),
  input: z.unknown(),
  mission: z
    .object({ runId: z.string().uuid(), role: z.literal('orchestrator') })
    .nullable()
    .optional(),
});
/** A workflow tool call of a reply this computer runs, which this window answers. */
export type WorkflowCall = z.infer<typeof workflowCallSchema>;
export async function watchWorkflowCalls(
  listener: (call: WorkflowCall) => void,
): Promise<() => void> {
  if (!desktop()) return () => {};
  return listen<unknown>('studio-workflow-call', ({ payload }) => {
    const call = workflowCallSchema.safeParse(payload);
    if (call.success) listener(call.data);
  });
}
/** Calls still waiting for this window, as after a reload. */
export async function pendingWorkflowCalls(): Promise<WorkflowCall[]> {
  if (!desktop()) return [];
  return z.array(workflowCallSchema).parse(await invoke('pending_workflow_calls'));
}
export async function answerWorkflowCall(call: WorkflowCall, text: string, error: boolean) {
  await invoke('answer_workflow_call', {
    runId: call.runId,
    connectionId: call.connectionId ?? null,
    id: call.id,
    text,
    error,
  });
}

let appWorkflows = false;
/**
 * Whether this computer's app runs the workflows itself: their store, runs, schedules, triggers
 * and tool calls, and the chats agents start (src-tauri/core/src/workflows/supervisor.rs). The
 * window then reads and writes the store through it and shows what it tells.
 */
export const appRunsWorkflows = () => appWorkflows;
/** Asks this computer's app whether it runs the workflows itself. */
export async function askRunsWorkflows(): Promise<boolean> {
  appWorkflows = false;
  if (!desktop()) return false;
  appWorkflows = await invoke<unknown>('app_runs_workflows').then(
    (answer) => answer === true,
    () => false,
  );
  return appWorkflows;
}
/** What a window asks of the workflow store the app chose (`workflows/calls.rs`). */
export type AppStoreRequest =
  | { op: 'list'; since: number }
  | { op: 'read'; ids: string[]; events: Record<string, number> }
  | {
      op: 'put';
      id: string;
      kind: 'definition' | 'run';
      expected: number | null;
      body: unknown;
      events: unknown[];
    }
  | { op: 'remove'; id: string; expected: number };
/** A request of the workflow store the app chose, answered with the store it came from. */
export const appWorkflowStore = <T>(request: AppStoreRequest) =>
  invoke<T & { store: 'local' | 'relay' }>('workflow_store', { request });
const appWatchSchema = z.object({
  looking: z.boolean(),
  checkedAt: z.string().optional(),
  items: z.number().optional(),
  error: z.string().optional(),
  waiting: z.string().optional(),
});
/** What the app shows of the workflows it runs (`state` in workflows/supervisor.rs). */
export const appWorkflowsSchema = z.object({
  mode: z.enum(['loading', 'local', 'relay']),
  /** Whether its own store stands in for the relay's until the relay it pairs with names one. */
  standIn: z.boolean().default(false),
  revision: z.number(),
  error: z.string(),
  memoryError: z.string(),
  watches: z.record(z.string(), appWatchSchema),
  /** The runs it drives, how many of them go on by themselves, and each orchestrator's run. */
  driving: z.array(z.string()),
  running: z.number(),
  missions: z.record(z.string(), z.string()),
  /** Chats of runs it drives that the store does not list yet. */
  own: z.array(z.string()),
  looked: z.boolean(),
  /** The chats agents started whose starters have yet to hear from them, with their reply's run. */
  unheard: z.record(z.string(), z.string()),
  /** The chats whose agents need an answer of others, which they did not start, each with those. */
  asked: z.record(z.string(), z.array(z.string())).default({}),
});
export type AppWorkflows = z.infer<typeof appWorkflowsSchema>;
/** What the app shows of the workflows it runs, now and whenever it changes. */
export async function watchAppWorkflows(
  listener: (state: AppWorkflows) => void,
): Promise<() => void> {
  if (!desktop()) return () => {};
  const take = (payload: unknown) => {
    const read = appWorkflowsSchema.safeParse(payload);
    if (read.success) listener(read.data);
  };
  const stop = await listen<unknown>('studio-workflows', ({ payload }) => take(payload));
  take(await invoke<unknown>('workflows_state').catch(() => undefined));
  return stop;
}

// Chats whose end alerts stay quiet, every chat of a workflow, and those that raise no alert at
// all, the chats of its runs.
let quietChats: () => Set<string> = () => new Set();
let isolatedChats: () => Set<string> = () => new Set();
export function setQuietChats(chats: () => Set<string>, isolated: () => Set<string>) {
  quietChats = chats;
  isolatedChats = isolated;
}
/** A workflow run's alert, as a desktop notification that opens the workflow. */
export async function notifyWorkflow(
  runId: string,
  alert: {
    id: string;
    kind: 'question' | 'notify' | 'completed' | 'failed';
    title: string;
    text: string;
  },
) {
  if (!desktop() || serverHost()) return;
  await invoke('desktop_notification', {
    notice: {
      kind:
        alert.kind === 'question' ? 'attention' : alert.kind === 'failed' ? 'error' : 'complete',
      workflowId: runId,
      tag: `${runId}:workflow:${alert.id}`,
      title: alert.title,
      body: alert.kind === 'question' ? `Question: ${alert.text}` : alert.text,
    },
  }).catch(() => {});
}
