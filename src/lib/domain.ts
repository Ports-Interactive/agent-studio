import { z } from 'zod';
import { fallbackModelSetting } from './claude-options.ts';
import { outputSchemaSetting } from './structured-output.ts';
import { mentionSchema, skillReferenceSchema, type Mention } from './mentions.ts';
import { compactionsSchema, type Compaction } from './compaction.ts';
import { accountUsageSchema, type AccountUsage } from './spend.ts';
import { emptyFleet, fleetSchema, type Fleet } from './fleet.ts';
import {
  awaitsSchema,
  toolActivitySchema,
  type Awaits,
  type ToolActivity,
} from './activity.ts';
import { imageSchema, storedImageSchema, type ChatImage, type StoredImage } from './images.ts';
import { planSchema, type Plan } from './plans.ts';
import { proposedPlansSchema, proposedPlanHistory, type ProposedPlan } from './proposed-plans.ts';
import { visualizationsSchema, type Visualization } from './visualizations.ts';
import { artifactRecordsSchema, type ArtifactRecord } from './artifact-records.ts';
import {
  publishedArtifactsSchema,
  publishedHistory,
  type PublishedArtifact,
} from './published-artifacts.ts';
import {
  extraSentFileGroupsSchema,
  laterSentFileGroupsSchema,
  sentFileGroupsSchema,
  type SentFiles,
} from './sent-files.ts';
import { screenCardsSchema, type ScreenCard } from './screens.ts';
import { fileChangesSchema, type FileChanges } from './file-changes.ts';
import { anyUndone, undoneEditsSchema } from './undone-edits.ts';
import { reasoningBlockSchema } from './reasoning.ts';
import { questionsSchema, questionHistory, type QuestionRequest } from './questions.ts';
import type { QuestionDraft } from './question-drafts.ts';
import { elicitationReceiptsSchema, type ElicitationReceipt } from './elicitations.ts';
import {
  steeringSchema,
  aboutSchema,
  steeringPlacesSchema,
  steeringHistory,
  type About,
  type SteeringReceipt,
} from './steering.ts';
import { autoContinueSchema, usageLimitSchema, type UsageLimit } from './usage-limits.ts';
import { afterStopSchema, cutOffSchema } from './cut-off.ts';
import { reroutedSchema, type Rerouted } from './reroutes.ts';
import {
  goalSnapshotSchema,
  type GoalAction,
  type GoalSnapshot,
  type ReviewRequest,
} from './codex-goals.ts';
import { memoryUseSchema, type MemoryUse } from './memory-use.ts';
import { timeSpentSchema, type TimeSpent } from './time-spent.ts';
import { interimSchema, interimTexts, restingSchema } from './persistent-mode.ts';
import { inputTemplatesSchema } from './input-templates.ts';
import { claudeInstructionsSchema } from './claude-instructions.ts';
import { codexInstructionsSchema } from './codex-instructions.ts';
import {
  autoCompactDefaultsSchema,
  withStartingSize,
  type AutoCompactDefaults,
} from './auto-compact-defaults.ts';
import { fromChatSchema, fromWorkSchema, peerHistory, reportHistory } from './peer-replies.ts';
import { appSessionsSchema } from './app-sessions.ts';
import { folderIconsSchema } from './folder-icons.ts';
import { accountColorsSchema } from './account-colors.ts';
import { snoozesSchema } from './snoozes.ts';
import { pinsSchema } from './pins.ts';
import { sidebarOrderSchema } from './sidebar-order.ts';
import { comparisonsSchema } from './comparisons.ts';
import { chatWorktreeSchema, lastBranchSchema, type ChatWorktree } from './chat-worktrees.ts';
import { sendersSchema, startedBySchema } from './started-by.ts';
import {
  workflowSchema,
  workflowProgressSchema,
  nativeWorkflowsSchema,
  type NativeWorkflows,
  type WorkflowProgress,
} from './workflows.ts';

export const providerIds = ['codex', 'claude', 'gemini'] as const;
export type ProviderId = (typeof providerIds)[number];
export const providers = {
  codex: {
    name: 'Codex',
    company: 'OpenAI',
    account: 'ChatGPT',
    mark: 'O',
    color: '#b9ddcc',
    install: 'npm install -g @openai/codex',
    login: 'codex login',
  },
  claude: {
    name: 'Claude',
    company: 'Anthropic',
    account: 'Claude',
    // The selector asks for the text glyph. Without it Apple's engines can draw the green emoji,
    // which would cover the color of an account's mark.
    mark: '✳\uFE0E',
    color: '#dda987',
    install: 'irm https://claude.ai/install.ps1 | iex',
    login: 'claude auth login',
  },
  gemini: {
    name: 'Gemini',
    company: 'Google',
    account: 'Google',
    mark: '✦',
    color: '#a9bff0',
    install: 'irm https://antigravity.google/cli/install.ps1 | iex',
    login: 'agy',
  },
} satisfies Record<
  ProviderId,
  {
    name: string;
    company: string;
    account: string;
    mark: string;
    color: string;
    install: string;
    login: string;
  }
>;

export const agentSchema = z.object({
  id: z.string().uuid(),
  name: z.string().trim().min(1),
  provider: z.enum(providerIds),
  model: z.string(),
  instructions: z.string(),
  description: z.string(),
});
export type Agent = z.infer<typeof agentSchema>;
export const reasoningSchema = z.enum([
  '',
  'none',
  'minimal',
  'low',
  'medium',
  'high',
  'xhigh',
  'max',
  'ultra',
]);
export type Reasoning = z.infer<typeof reasoningSchema>;
export const chatSettingsSchema = z.object({
  fastMode: z.boolean().optional(),
  fallbackModel: fallbackModelSetting.optional(),
  // Any budget; a provider that accepts less reports its own limit.
  maxThinkingTokens: z.number().int().nonnegative().optional(),
  outputSchema: outputSchemaSetting.optional(),
  planMode: z.boolean().optional(),
  autoCompactTokens: z.number().int().positive().optional(),
  // Codex's Persistent mode (src/lib/persistent-mode.ts), in which `reasoning` is the level the
  // chat goes back to: never a level itself, since releases before it would refuse the whole chat.
  // False once it is turned off; a copy without it came through a release that drops it.
  persistent: z.boolean().optional(),
  connectionId: z.string().uuid().optional(),
  provider: z.enum(providerIds),
  model: z.string(),
  reasoning: reasoningSchema,
  instructions: z.string(),
});
export type ChatSettings = z.infer<typeof chatSettingsSchema>;
export const locationSchema = z.object({
  computerId: z.string().uuid(),
  environmentId: z.string().uuid(),
  // Folder ownership and CLI execution can differ for Desktop + a WSL folder.
  executionEnvironmentId: z.string().uuid().optional(),
  path: z.string(),
});
export type ChatLocation = z.infer<typeof locationSchema>;
export const preferencesSchema = z.object({
  recentLocations: z.array(locationSchema).max(30).optional(),
  connectionByProvider: z.partialRecord(z.enum(providerIds), z.string().uuid()).optional(),
  lastProvider: z.enum(providerIds),
  modelByProvider: z.partialRecord(z.enum(providerIds), z.string()),
  reasoningByProvider: z.partialRecord(z.enum(providerIds), z.record(z.string(), reasoningSchema)),
  // Every account each WSL distribution this computer manages has had, and the connections here
  // they joined from, so adding its accounts there never brings back one removed there or adds
  // one renamed here again (`addHostAccounts`). Kept on this device only.
  distributionAccounts: z.record(z.string().uuid(), z.array(z.string().uuid())).optional(),
  // New chats start on the account of their agent that has used the least, instead of the one
  // last chosen (`src/lib/account-balance.ts`). Off unless set, on this device only.
  balanceAccounts: z.boolean().optional(),
  // The accounts that leaves out on each computer, by connection: a new chat there starts on one
  // of them only when it is chosen. Earlier releases left accounts out on every computer
  // (`balanceExcluded`), which counts until the list is next changed.
  balanceExcludedConnections: z.array(z.string().uuid()).optional(),
  balanceExcluded: z.array(z.string().uuid()).optional(),
  // Idle Claude chats this computer runs compact shortly before their prompt cache expires once
  // their context reached this many tokens (src/lib/idle-compact.ts). Off unless set, on this
  // device only.
  idleCompactTokens: z.number().int().positive().optional(),
  // The folders whose new chats start in a worktree of their own, as last chosen there, by
  // `locationKey`. On this device only.
  worktreeFolders: z.array(z.string()).optional(),
  // The branch last chosen for a new chat in each folder, by `locationKey`, which the next ones
  // there start from. On this device only.
  branchByFolder: z.record(z.string(), lastBranchSchema).optional(),
});
export type Preferences = z.infer<typeof preferencesSchema>;
// One part of a message: reasoning, text, or a call, comment or note of the work.
export const blockSchema = z.discriminatedUnion('type', [
  reasoningBlockSchema,
  z.object({ type: z.literal('markdown'), text: z.string() }),
  z.object({
    type: z.literal('activity'),
    text: z.string(),
    tool: toolActivitySchema.optional(),
    progress: z.object({ id: z.string(), revision: z.number().int().nonnegative() }).optional(),
    order: z.number().int().nonnegative().optional(),
  }),
]);
export type ContentBlock = z.infer<typeof blockSchema>;
const tokenCount = z.number().nonnegative().nullable().optional();
export const tokenUsageSchema = z.object({
  revision: z.number().int().nonnegative().max(Number.MAX_SAFE_INTEGER).optional(),
  input: tokenCount,
  output: tokenCount,
  cachedInput: tokenCount,
  reasoningOutput: tokenCount,
  contextInput: tokenCount,
  contextWindow: tokenCount,
  // The window Claude Code counts the context against, lower than its model's since 2.1.334,
  // and the context it compacts at by itself (src-tauri/core/src/protocol/compact_window.rs).
  compactWindow: tokenCount,
  compactAt: tokenCount,
  // Claude: when the reply's latest request of its own began, on its computer's clock, and how
  // long the provider keeps the conversation's prompt cache from then, in seconds
  // (src-tauri/core/src/protocol/prompt_cache.rs).
  cache: z
    .object({
      at: z.string(),
      ttl: z.number().int().positive().max(Number.MAX_SAFE_INTEGER),
    })
    .optional(),
  costUsd: z.number().nonnegative().nullable().optional(),
  // Claude: the session's running total that the reply's cost was counted from, where it was known
  // (src-tauri/core/src/protocol.rs, src/lib/claude-costs.ts).
  costFrom: z.number().nonnegative().nullable().optional(),
  scope: z.enum(['session', 'reply']).optional(),
  sessionCredits: z
    .number()
    .finite()
    .nonnegative()
    .max(Number.MAX_SAFE_INTEGER)
    .nullable()
    .optional(),
  sessionCostUsd: z
    .number()
    .finite()
    .nonnegative()
    .max(Number.MAX_SAFE_INTEGER)
    .nullable()
    .optional(),
  // Codex: what the reply itself used, where the counts above are its thread's running totals
  // and `sessionCredits` the thread's credits so far (src-tauri/core/src/providers/codex_usage.rs).
  own: z
    .object({
      input: tokenCount,
      output: tokenCount,
      cachedInput: tokenCount,
      reasoningOutput: tokenCount,
    })
    .optional(),
  replyCredits: z
    .number()
    .finite()
    .nonnegative()
    .max(Number.MAX_SAFE_INTEGER)
    .nullable()
    .optional(),
  model: z.string().nullable().optional(),
});
export type TokenUsage = z.infer<typeof tokenUsageSchema>;
export type SkillReference = z.infer<typeof skillReferenceSchema>;
export const messageSchema = z
  .object({
    id: z.string().uuid(),
    role: z.enum(['user', 'assistant']),
    blocks: z.array(blockSchema),
    // The images of the user's message. A reply keeps those of the messages it was steered with,
    // which `steeringPlaces` tells apart, so whatever follows a chat's images follows these too.
    images: z.array(imageSchema).optional(),
    skills: z.array(skillReferenceSchema).optional(),
    mentions: z.array(mentionSchema).optional(),
    // The sub-agent the user's message is about, on whose page they wrote it.
    about: aboutSchema.optional(),
    status: z.enum(['complete', 'running', 'error', 'cancelled']),
    createdAt: z.string(),
    error: z.string().optional(),
    usage: tokenUsageSchema.optional(),
    // Another model answered the reply than the one it asked for, as Codex tells it.
    rerouted: reroutedSchema.optional(),
    // The chat's Codex goal as Codex last reported it in this reply.
    goal: goalSnapshotSchema.optional(),
    accountUsage: accountUsageSchema.optional(),
    promptTokensEstimate: z.number().nonnegative().optional(),
    durationMs: z.number().optional(),
    // Where that time went, as the computer that ran the reply measured it.
    timeSpent: timeSpentSchema.optional(),
    // What its model was given of instructions and memories, and the memories its commands wrote.
    memory: memoryUseSchema.optional(),
    settings: chatSettingsSchema.optional(),
    modelName: z.string().optional(),
    authorName: z.string().optional(),
    executionLabel: z.string().optional(),
    runId: z.string().uuid().optional(),
    plan: planSchema.optional(),
    proposedPlans: proposedPlansSchema.optional(),
    visualizations: visualizationsSchema.optional(),
    // The artifact pages the reply showed with its show_artifact tool, with their source.
    artifacts: artifactRecordsSchema.optional(),
    // The claude.ai artifacts the reply published or opened, which their cards open beside the
    // chat in the account's own claude.ai session on Windows, and in the browser elsewhere.
    publishedArtifacts: publishedArtifactsSchema.optional(),
    sentFiles: sentFileGroupsSchema.optional(),
    // Groups showing a table, a document or a video, which releases before them cannot read:
    // apart from sentFiles, which those releases validate strictly, so they drop these alone.
    extraSentFiles: extraSentFileGroupsSchema.optional(),
    // Groups showing audio, or any kind a later release adds, apart from extraSentFiles for the
    // same reason; this field takes every kind, so no later one makes a release refuse it.
    laterSentFiles: laterSentFileGroupsSchema.optional(),
    // The screens the reply saved, which their cards open from the computer that keeps them.
    screens: screenCardsSchema.optional(),
    questions: questionsSchema.optional(),
    elicitations: elicitationReceiptsSchema.optional(),
    steering: steeringSchema.optional(),
    // Where each of those steers arrived among the reply's work, which divides there.
    steeringPlaces: steeringPlacesSchema.optional(),
    compact: z.boolean().optional(),
    compactions: compactionsSchema.optional(),
    fileChanges: fileChangesSchema.optional(),
    // Every one of those edits is undone, as releases before undoneEdits tell it.
    filesUndone: z.boolean().optional(),
    // Which of them are, until they are brought back.
    undoneEdits: undoneEditsSchema.optional(),
    workflow: workflowProgressSchema.optional(),
    workflowDefinition: workflowSchema.optional(),
    nativeWorkflows: nativeWorkflowsSchema.optional(),
    // A running Claude reply whose turn ended while background work it waits for continues:
    // the number of that idle stretch, in which the next message takes the reply over.
    backgroundWait: z.number().int().positive().max(Number.MAX_SAFE_INTEGER).optional(),
    // The chats a running reply waits for in chat_wait, for the computers that run those to know.
    awaits: awaitsSchema.optional(),
    // Which of its comments the agent sent the user as messages while the reply went on, and when.
    interim: interimSchema.optional(),
    // The running reply's agent rests between two checks, as one in Persistent mode does.
    resting: restingSchema.optional(),
    // The reply this one took over, by id: it goes on waiting for that reply's sub-agents, whose
    // records stay with that reply.
    tookOver: z.string().uuid().optional(),
    // The usage limit that stopped the reply, in the provider's words; never replayed.
    usageLimit: usageLimitSchema.optional(),
    // When the chat goes on by itself once that limit resets, or that it no longer will.
    autoContinue: autoContinueSchema.optional(),
    // What cut the reply off by stopping, from where its chat goes on once its user says so.
    cutOff: cutOffSchema.optional(),
    // A message the user did not write: a workflow's, such as a mission's update, or the one
    // Agent Studio sends once a usage limit that stopped the chat resets (`limit`).
    sentBy: z.enum(['workflow', 'limit']).optional(),
    // The /compact Agent Studio sends by itself while the chat is idle, before the prompt cache
    // of its last reply expires, and the reply that answers it: neither raises an alert, marks
    // the chat or moves it up its list (src/lib/idle-compact.ts). Apart from sentBy, whose values
    // earlier releases validate strictly.
    idleCompact: z.boolean().optional(),
    // The message with which a chat goes on that a stop had cut off, or that had saved for a
    // restart. Agent Studio sent it, and it is replayed as the user's. Apart from sentBy, whose
    // values earlier releases validate strictly.
    afterStop: afterStopSchema.optional(),
    // A message another chat's agent sent this chat after its reply ended, which this chat's
    // agent answered in a reply of its own (src/lib/peer-replies.ts). Apart from sentBy, whose
    // values earlier releases validate strictly.
    fromChat: fromChatSchema.optional(),
    // What began a turn the chat's parked CLI took by itself for its background work, which its
    // agent answered in a reply of its own (src/lib/peer-replies.ts): a Monitor's event or end, or
    // a background command's end, which its text names.
    fromWork: fromWorkSchema.optional(),
    // The chats whose agents wrote this message: the one that started this chat, or ones this
    // chat's agent started, with what came of them (src/lib/started-chats.ts). Agent Studio sent it
    // as it sends the user's, so it is replayed as theirs.
    senders: sendersSchema.optional(),
    // The chat among those whose agent needs this chat's answer: it wrote here while this chat was
    // at rest, though it did not start it, and the answer goes back to it and is nobody else's news.
    answerTo: z.string().uuid().optional(),
    // The message of that agent's own chat which it was answering as it wrote this, and so for whom it needs it.
    neededFor: z.string().uuid().optional(),
    // The message of this chat with whose request it goes on by this one, for whoever had asked that.
    goesOnWith: z.string().uuid().optional(),
    // Its agent wrote back what this chat's agent had asked it for, which goes on with that.
    askedFor: z.literal(true).optional(),
    // The chats through whose agents it came, whoever it is for, and the workflow whose step it is.
    askedThrough: z.array(z.string().uuid()).optional(),
  })
  .refine(
    (message) =>
      !message.accountUsage ||
      (message.role === 'assistant' && message.accountUsage.runId === message.runId),
    { message: 'Account observation does not match its response run' },
  )
  .refine(
    (message) =>
      !message.steering?.length ||
      (message.role === 'assistant' && message.steering.every((s) => s.runId === message.runId)),
    { message: 'Steering does not match its response run' },
  )
  .refine(
    (message) =>
      !message.elicitations?.length ||
      (message.role === 'assistant' &&
        message.elicitations.every((e) => e.runId === message.runId)),
    { message: 'MCP input does not match its response run' },
  )
  .refine(
    (message) =>
      !message.sentFiles?.length ||
      (message.role === 'assistant' &&
        message.sentFiles.every((group) => group.runId === message.runId)),
    { message: 'Shown files do not match their response run' },
  )
  .refine(
    (message) =>
      !message.extraSentFiles?.length ||
      (message.role === 'assistant' &&
        message.extraSentFiles.every((group) => group.runId === message.runId)),
    { message: 'Shown files do not match their response run' },
  )
  .refine(
    (message) =>
      !message.laterSentFiles?.length ||
      (message.role === 'assistant' &&
        message.laterSentFiles.every((group) => group.runId === message.runId)),
    { message: 'Shown files do not match their response run' },
  );
export type Message = z.infer<typeof messageSchema>;
export const conversationSchema = z.object({
  id: z.string().uuid(),
  // A portable history copy starts a new Standalone folder even with prior messages.
  forked: z.literal(true).optional(),
  // The chats it was copied from, nearest first, whose native sessions its first reply forks.
  forkedFrom: z.array(z.string().uuid()).optional(),
  location: locationSchema.optional(),
  // The git worktree it works in, whose folder its location names.
  worktree: chatWorktreeSchema.optional(),
  // The chat whose agent started it, under whose row the lists show it (src/lib/started-chats.ts).
  startedBy: startedBySchema.optional(),
  archived: z.boolean().optional(),
  settings: chatSettingsSchema,
  // When those were last chosen anew, as another model or account, on whichever device: by it a
  // message queued in the chat, which carries the settings its writer saw, knows a later choice.
  chosenAt: z.iso.datetime().optional(),
  title: z.string(),
  titleStatus: z.enum(['pending', 'generated', 'fallback']).optional(),
  titleSource: z.object({ provider: z.enum(providerIds), model: z.string() }).optional(),
  createdAt: z.string(),
  updatedAt: z.string(),
  messages: z.array(messageSchema),
  historyRevision: z.number().int().nonnegative().max(Number.MAX_SAFE_INTEGER).optional(),
  rewind: z
    .object({
      removed: z.array(messageSchema).min(1),
      createdAt: z.string(),
    })
    .optional(),
});
export type Conversation = z.infer<typeof conversationSchema>;
/**
 * A message sent while its chat's reply runs, which goes once that reply ends (src/lib/queue.ts).
 * The workspace keeps it, so every device shows it and the computer that runs the chat sends it,
 * whichever device wrote it and whether or not that device is awake (requested 2026-12-06).
 */
export const queuedMessageSchema = z.object({
  id: z.string().uuid(),
  conversationId: z.string().uuid(),
  text: z.string(),
  // Kept in the image store when it was queued, so the computer sending it can read them.
  images: z.array(storedImageSchema).optional(),
  skills: z.array(skillReferenceSchema).optional(),
  mentions: z.array(mentionSchema).optional(),
  // The account its mentions were chosen for.
  mentionConnectionId: z.string().uuid().optional(),
  // The sub-agent it is about, as the message has it that it becomes.
  about: aboutSchema.optional(),
  // Its chat's settings as its writer saw them, and when those were chosen: the chat travels apart
  // from this list and can come later. Any setting passes, since a later release may know more: read
  // strictly, one message would keep an older app from every setting of the workspace.
  settings: z.record(z.string(), z.unknown()).optional(),
  chosenAt: z.iso.datetime().optional(),
  // The device that queued it, whose composer takes it back once it no longer goes by itself.
  from: z.string().uuid(),
  // When it was queued: a chat's messages go in this order.
  at: z.iso.datetime(),
  // It no longer goes by itself: the reply it waited for stopped or failed, or its mentions were
  // chosen for another account than the chat's.
  held: z.literal(true).optional(),
});
export const queuedMessagesSchema = z
  .array(queuedMessageSchema)
  .refine(
    (messages) => new Set(messages.map((m) => m.id)).size === messages.length,
    'Each queued message is listed once.',
  );
export type QueuedMessage = z.infer<typeof queuedMessageSchema>;
export const workspaceSchema = z.object({
  version: z.literal(3),
  fleet: fleetSchema,
  preferences: preferencesSchema,
  legacyAgents: z.array(agentSchema).optional(),
  conversations: z.array(conversationSchema),
  workflows: z.array(workflowSchema).optional(),
  inputTemplates: inputTemplatesSchema.optional(),
  claudeInstructions: claudeInstructionsSchema.optional(),
  // Workspace-wide developer instructions for Codex chats; none adds nothing.
  codexInstructions: codexInstructionsSchema.optional(),
  // The auto-compaction size new Claude and Codex chats start with; none is Automatic.
  autoCompactDefaults: autoCompactDefaultsSchema.optional(),
  // Starts of the desktop app, which History groups chats by.
  appSessions: appSessionsSchema.optional(),
  // The icon a model chose for each project folder.
  folderIcons: folderIconsSchema.optional(),
  // The color that marks each account wherever it is named.
  accountColors: accountColorsSchema.optional(),
  // Chats snoozed until the desktop app starts again.
  snoozes: snoozesSchema.optional(),
  // Chats pinned to the top of the Active or History tab they are in.
  pins: pinsSchema.optional(),
  // The order the reader gave the sidebar's chats, folders and computers.
  sidebarOrder: sidebarOrderSchema.optional(),
  // Tasks sent as several runs side by side, each a chat of its own.
  comparisons: comparisonsSchema.optional(),
  // Messages waiting for their chat's running reply, which the computer running it sends.
  queuedMessages: queuedMessagesSchema.optional(),
});
export type Workspace = z.infer<typeof workspaceSchema>;
export type ProviderStatus = {
  id: ProviderId;
  installed: boolean;
  version: string | null;
  auth: 'ready' | 'login' | 'unknown';
  detail: string;
  location?: string | null;
  // Signed-in identity reported by the CLI itself (Claude's account email); session-only metadata.
  account?: string | null;
  // The check itself failed, as its detail says, so installation and sign-in are unknown.
  checkFailed?: boolean;
  // Why a separate Claude profile is not sharing this computer's Claude directory yet.
  sharing?: string | null;
  // Windows' one-time permission would let it share settings.json and CLAUDE.md too.
  sharingPermission?: boolean;
};
export type RunEvent = TokenUsage & {
  kind:
    | 'skillschanged'
    | 'text'
    | 'activity'
    | 'usage'
    | 'accountusage'
    | 'error'
    | 'tool'
    | 'progress'
    | 'reasoning'
    | 'plan'
    | 'proposedplan'
    | 'filechanges'
    | 'visualization'
    | 'artifact'
    | 'publishedartifact'
    | 'sentfiles'
    | 'screen'
    | 'question'
    | 'questiondraft'
    | 'elicitation'
    | 'steering'
    | 'compaction'
    | 'workflow'
    | 'nativeworkflow'
    | 'backgroundwait'
    | 'awaits'
    | 'takeover'
    | 'usagelimit'
    | 'timespent'
    | 'memory'
    | 'rerouted'
    | 'goal';
  id?: string;
  accountUsage?: AccountUsage;
  revision?: number;
  // A progress comment the agent sent the user as a message while its reply goes on: when.
  interim?: string;
  // The idle stretch a Claude reply waits in for background work, or null once a turn started.
  wait?: number | null;
  awaits?: Awaits;
  text?: string;
  truncated?: boolean;
  tool?: ToolActivity;
  plan?: Plan;
  proposedPlan?: ProposedPlan;
  visualization?: Visualization;
  artifact?: ArtifactRecord;
  publishedArtifact?: PublishedArtifact;
  // A claude.ai artifact the reply made, changed or opened, which a window following it shows,
  // and whether a page already shown follows that change without loading again.
  open?: boolean;
  live?: boolean;
  sentFiles?: SentFiles;
  screen?: ScreenCard;
  question?: QuestionRequest;
  // The call whose draft a recorded question replaces.
  draft?: string;
  questionDraft?: QuestionDraft;
  elicitation?: ElicitationReceipt;
  steering?: SteeringReceipt;
  // When the reply's computer confirmed that steer, the images it carried and the sub-agent it is about.
  at?: string;
  images?: StoredImage[];
  about?: About;
  compaction?: Compaction;
  fileChanges?: FileChanges;
  workflow?: WorkflowProgress;
  nativeWorkflows?: NativeWorkflows;
  usageLimit?: UsageLimit;
  timeSpent?: TimeSpent;
  memory?: MemoryUse;
  rerouted?: Rerouted;
  goal?: GoalSnapshot;
};
export type RunRequest = {
  compact?: boolean;
  location?: ChatLocation;
  // The git worktree the conversation asked for, which its computer makes there before its first reply.
  worktree?: ChatWorktree;
  conversationId?: string;
  historyRevision?: number;
  assistantId?: string;
  runId: string;
  // An earlier reply in this conversation used another account of the same agent. The
  // host starts a fresh native session for the selected account from the saved messages.
  accountSwitch?: boolean;
  forked?: boolean;
  forkedFrom?: string[];
  // The reply this message follows, the end of which a rewound chat or a new fork continues from
  // in a fork of the native session that holds it.
  lastReply?: { runId: string; steering?: string[] };
  // A rewind came before this message, which the history alone cannot tell when the same message
  // is sent again.
  rewound?: boolean;
  agent: ChatSettings;
  // Workspace-wide Claude chat instructions, appended to the CLI's system prompt.
  claudeInstructions?: string;
  // Workspace-wide Codex chat instructions, which Codex takes as developer instructions.
  codexInstructions?: string;
  // A Codex chat's message that sets, resumes or clears its goal, or starts Codex's own review,
  // in place of a turn of its own.
  goal?: GoalAction;
  review?: ReviewRequest;
  // The sub-agent its last message is about, whom its agent is to pass that on to.
  about?: About;
  // The message this reply answers, without its words: the computer that runs it may have it before the chat.
  answers?: Partial<Message>;
  // The chat whose agent alone hears what comes of it.
  worksFor?: string;
  // The mission this conversation orchestrates, which gives it the mission
  // tools; part of the parked process's identity.
  mission?: { runId: string; role: 'orchestrator' };
  // A static workflow's assistant, which reads and saves its workflow before every change, so a
  // Codex chat keeps workflow_read and workflow_save loaded among its tools.
  workflowAssistant?: boolean;
  // A message sent while the conversation's Claude reply only waits for background work: that
  // reply hands this one its process and ends. `messages` are the user message and the reply
  // placeholder the conversation gains once the host confirms, on the executing host as well.
  takeOver?: { runId: string; wait: number; messages: Message[] };
  messages: {
    role: 'user' | 'assistant';
    text: string;
    images?: ChatImage[];
    skills?: SkillReference[];
    mentions?: Mention[];
    visualizations?: Visualization[];
    artifacts?: ArtifactRecord[];
    // What the agent told the user while it worked on this message, ahead of its answer, for a
    // native session that starts from the saved messages.
    interim?: string[];
  }[];
};

export function initialWorkspace(): Workspace {
  return {
    version: 3,
    fleet: emptyFleet(),
    preferences: { lastProvider: 'codex', modelByProvider: {}, reasoningByProvider: {} },
    conversations: [],
  };
}
export const messageText = (message: Message) =>
  message.blocks
    .filter((b) => b.type === 'markdown')
    .map((b) => b.text)
    .join('\n\n');
/** What a file Undo adds to a reply's saved text, which the host recognizes in a binding's history. */
export const filesUndoneMark =
  '\n\n[The user undid this response’s recorded file edits after the response. Check the current files before continuing.]';
export function historyFor(conversation: Conversation): RunRequest['messages'] {
  // What a reply told the user while it went on was said, however the reply ended, and goes with
  // the message it worked on: a stopped reply has no entry of its own.
  const interim = new Map<string, string[]>();
  let asked: string | undefined;
  for (const m of conversation.messages) {
    if (m.role === 'user') asked = m.id;
    else if (asked && m.interim?.length)
      interim.set(asked, [...(interim.get(asked) ?? []), ...interimTexts(m)]);
  }
  // Interrupted and failed responses never become fabricated assistant history.
  return conversation.messages
    .filter(
      (m) =>
        m.role === 'user' ||
        m.status === 'complete' ||
        questionHistory(m.questions) ||
        m.steering?.length,
    )
    .map((m) => ({
      role: m.role === 'assistant' && m.status !== 'complete' ? ('user' as const) : m.role,
      text: m.fromWork
        ? reportHistory(messageText(m))
        : m.fromChat
          ? peerHistory(m.fromChat, messageText(m))
          : (m.role === 'assistant' && m.status !== 'complete' ? '' : messageText(m)) +
            (anyUndone(m) ? filesUndoneMark : '') +
            (m.role === 'assistant'
              ? questionHistory(m.questions) +
                steeringHistory(m.steering) +
                (m.status === 'complete'
                  ? proposedPlanHistory(m.proposedPlans) + publishedHistory(m.publishedArtifacts)
                  : '')
              : ''),
      ...(m.role === 'user' && m.images?.length ? { images: m.images } : {}),
      ...(m.role === 'user' && m.skills?.length ? { skills: m.skills } : {}),
      ...(m.role === 'user' && m.mentions?.length ? { mentions: m.mentions } : {}),
      ...(m.role === 'assistant' && m.status === 'complete' && m.visualizations?.length
        ? { visualizations: m.visualizations }
        : {}),
      ...(m.role === 'assistant' && m.status === 'complete' && m.artifacts?.length
        ? { artifacts: m.artifacts }
        : {}),
      ...(interim.get(m.id)?.length ? { interim: interim.get(m.id) } : {}),
    }))
    .filter(
      (m) => m.text.trim() || m.images?.length || m.visualizations?.length || m.artifacts?.length,
    );
}
/** The conversation's latest reply as a run request names it (`lastReply`). */
export function lastReplyOf(conversation: Pick<Conversation, 'messages'>) {
  const reply = conversation.messages.findLast((m) => m.role === 'assistant' && m.runId);
  if (!reply?.runId) return undefined;
  const steering = reply.steering?.map((input) => input.id) ?? [];
  return { runId: reply.runId, ...(steering.length ? { steering } : {}) };
}
// Loading a saved workspace cannot regain a run that was live when the app stopped.
export const interruptedReplyError = 'This response was interrupted when the app closed.';
/**
 * Whether a later reply follows the reply at `index` that could not have started while it ran, so
 * that it ran no longer: a conversation runs one reply at a time, and only a reply that takes over
 * one waiting for background work joins while that one still runs, ending it as it hands over. A
 * later reply that ended, or that took over another, came after its end. A copy that still holds
 * such a reply as running is stale, and nothing would ever end it (reported 2026-12-16).
 */
export function followedPast(messages: readonly Message[], index: number): boolean {
  const reply = messages[index];
  for (let at = index + 1; at < messages.length; at++) {
    const later = messages[at];
    if (later.role === 'assistant' && (later.status !== 'running' || later.tookOver !== reply.id))
      return true;
  }
  return false;
}
/** A conflict copy's reply, whose run went on in the chat it was copied from. */
export const copiedReplyError = 'This response went on in the original chat.';
/** A reply saved as running that its computer holds no run for, which nothing else would end. */
export const abandonedReplyError = 'This response is no longer running.';
/** What was asked of another computer and never came there, so nothing of it was done. */
export const unreachedError = 'It never reached the other computer. Try again.';
/**
 * Whether a reply ended without an end of its own: a conflict copy's, or one its computer found it
 * no longer runs. Each is the record catching up, never news, so neither alerts anyone.
 */
export const endedWithoutRun = (message: Pick<Message, 'error'>) =>
  message.error === copiedReplyError || message.error === abandonedReplyError;
/**
 * A saved workspace, migrated and validated. Replies saved as running were interrupted with the
 * app, unless `followsRuns`: the Viewer runs none, so its reload stops nothing, and it keeps
 * following each one as its computer reports it.
 */
/**
 * A saved workspace, ready to use. Replies saved as running stopped with the app that ran them,
 * so they read as interrupted, unless this device follows runs other computers report (the
 * Viewer), or names the replies that stopped (`runsHere`: a server's restart leaves the replies
 * of other computers running, and a reload of the window those its computer still runs). A reply
 * a later reply follows ran no longer on any device (`followedPast`), and reads as interrupted
 * everywhere. `changed` receives the id of each conversation this changes over what a version 3
 * file holds.
 */
export function restoreWorkspace(
  value: unknown,
  {
    followsRuns = false,
    runsHere,
    changed,
  }: {
    followsRuns?: boolean;
    runsHere?: (conversation: Conversation, message: Message, fleet: Fleet) => boolean;
    changed?: Set<string>;
  } = {},
): Workspace {
  const oldSchema = z.object({
    version: z.literal(1),
    agents: z.array(agentSchema).min(1),
    conversations: z.array(
      conversationSchema.omit({ settings: true }).extend({ agent: agentSchema }),
    ),
  });
  let data: Workspace;
  if ((value as { version?: number } | null)?.version === 1) {
    const old = oldSchema.parse(value);
    data = initialWorkspace();
    data.legacyAgents = old.agents;
    data.conversations = old.conversations.map(({ agent, ...conversation }) => {
      const settings = migrateSettings(agent);
      return {
        ...conversation,
        settings,
        messages: conversation.messages.map((message) => ({
          ...message,
          ...(message.role === 'assistant'
            ? { settings: { ...settings }, authorName: agent.name }
            : {}),
        })),
      };
    });
    const remember = (settings: ChatSettings) => {
      rememberModel(data.preferences, settings);
      rememberAgent(data.preferences, settings);
    };
    for (const agent of old.agents) remember(migrateSettings(agent));
    for (const conversation of [...data.conversations].sort((a, b) =>
      a.updatedAt.localeCompare(b.updatedAt),
    ))
      remember(conversation.settings);
  } else if ((value as { version?: number } | null)?.version === 2) {
    const old = workspaceSchema
      .omit({ version: true, fleet: true })
      .extend({ version: z.literal(2) })
      .parse(value);
    data = workspaceSchema.parse({ ...old, version: 3, fleet: emptyFleet() });
  } else data = workspaceSchema.parse(value);
  for (const c of data.conversations) {
    if (c.titleStatus === 'pending') {
      c.titleStatus = 'fallback';
      changed?.add(c.id);
    }
    for (const [index, m] of c.messages.entries())
      if (
        m.status === 'running' &&
        ((!followsRuns && (!runsHere || runsHere(c, m, data.fleet))) ||
          followedPast(c.messages, index))
      ) {
        m.status = 'cancelled';
        m.error = interruptedReplyError;
        delete m.backgroundWait;
        delete m.awaits;
        delete m.resting;
        changed?.add(c.id);
      }
  }
  return data;
}

function migrateSettings(agent: Agent): ChatSettings {
  let model = agent.model;
  let reasoning: Reasoning = '';
  if (agent.provider === 'gemini') {
    const match = model.match(/^(gemini-.+)-(low|medium|high)$/);
    model = match?.[1] ?? (model || 'gemini-3.8-flash');
    reasoning = (match?.[2] as Reasoning) ?? (model.includes('-pro') ? 'high' : 'medium');
  }
  return { provider: agent.provider, model, reasoning, instructions: agent.instructions };
}

// The model the user last chose for an agent, with the reasoning it took, which new chats of that
// agent start with. Only a choice in the Model picker remembers it: opening, sending in or changing
// another setting of a chat on another model never does (requested 2026-12-20: "only my manual
// pick should matter").
export function rememberModel(
  preferences: Preferences,
  settings: Pick<ChatSettings, 'provider' | 'model' | 'reasoning'>,
) {
  preferences.modelByProvider[settings.provider] = settings.model;
  rememberReasoning(preferences, settings);
}
// The reasoning the user last chose for a model, which new chats on it start with. It leaves the
// model new chats start with as it was, also when chosen in a chat on another model.
export function rememberReasoning(
  preferences: Preferences,
  settings: Pick<ChatSettings, 'provider' | 'model' | 'reasoning'>,
) {
  preferences.reasoningByProvider[settings.provider] = {
    ...preferences.reasoningByProvider[settings.provider],
    [settings.model]: settings.reasoning,
  };
}
// The agent and account the user last chose, which new chats start with. Replies and other
// settings of existing chats never replace it; a choice without an account keeps the one
// remembered for that agent.
export function rememberAgent(
  preferences: Preferences,
  settings: Pick<ChatSettings, 'provider' | 'connectionId'>,
) {
  preferences.lastProvider = settings.provider;
  if (settings.connectionId)
    preferences.connectionByProvider = {
      ...preferences.connectionByProvider,
      [settings.provider]: settings.connectionId,
    };
}

/**
 * What a new chat of `provider` starts with: the account, model and reasoning remembered on this
 * device, and the workspace's auto-compaction size for its agent.
 */
export function settingsFor(
  preferences: Preferences,
  provider = preferences.lastProvider,
  autoCompactDefaults?: AutoCompactDefaults,
): ChatSettings {
  // CLI default until a model is chosen, for Gemini too: Antigravity's plans list different
  // models, and one named for every account is refused where a plan lacks it.
  const model = preferences.modelByProvider[provider] ?? '';
  return withStartingSize(
    {
      ...(preferences.connectionByProvider?.[provider]
        ? { connectionId: preferences.connectionByProvider[provider] }
        : {}),
      provider,
      model,
      reasoning:
        preferences.reasoningByProvider[provider]?.[model] ??
        (provider === 'gemini' && model ? 'medium' : ''),
      instructions: '',
    },
    autoCompactDefaults,
  );
}
