import { createServer, type IncomingMessage, type ServerResponse } from 'node:http';
import { sessionStore } from './sessions.ts';
import { workspaceRegistry, WorkspaceAdminError, type RelayWorkspace } from './workspaces.ts';
import { copyFileSync, existsSync, mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { z } from 'zod';
import { browserSessions, publicFiles, servePublic } from './web.ts';
import { serveDownloads } from './downloads.ts';
import { siteIcons, siteOrigin, type SiteIcons } from './icons.ts';
import {
  sameChoice,
  sameOrigin,
  sharedSchema,
  emptyShared,
  type Presence,
  type RelayJob,
  type SharedWorkspace,
} from '../src/lib/sync.ts';
import { sameData } from '../src/lib/json-equal.ts';
import { withSettings } from '../src/lib/queue.ts';
import { savedState, type NamingWorkspace, type RelayState } from './saved-state.ts';
import { stateParts } from '../scripts/vps/state-file.ts';
import { lightChat, messagesById, restoreChat } from '../src/lib/light-chats.ts';
import { MissingPiece, pieceHash, readNaming, type NamingChat } from '../src/lib/pieces.ts';
import { cutChat, pieceStore } from './pieces.ts';
import type { Conversation } from '../src/lib/domain.ts';
import { jobAwaitsAnswer, pushService, type PushSender } from './push.ts';
import { signedInDevices } from './devices.ts';
import { listedPendingCount, quietRun } from '../src/lib/comparisons.ts';
import { toldEnd, worksForAgent } from '../src/lib/started-chats.ts';
import { MonitorReports } from '../src/lib/monitored-chats.ts';
import { answerSchema } from '../src/lib/questions.ts';
import { elicitationInputSchema } from '../src/lib/elicitations.ts';
import { steeringMessageSchema, toldSchema } from '../src/lib/steering.ts';
import { mcpRequestSchema } from '../src/lib/mcp.ts';
import { pluginRequestSchema } from '../src/lib/plugins.ts';
import { mentionRequestSchema } from '../src/lib/mentions.ts';
import { accountUpdateSchema, accountActionSchema } from '../src/lib/live-usage.ts';
import { livePlaceSchema } from '../src/lib/live-output.ts';
import { executionHost } from '../src/lib/fleet.ts';
import { screenRequestSchema } from '../src/lib/screens.ts';
import { repositoryRequestSchema } from '../src/lib/chat-worktrees.ts';
import { samePersistence } from '../src/lib/persistent-mode.ts';
import { cutOffSchema, sameMarks } from '../src/lib/cut-off.ts';
import { chatSettingsSchema } from '../src/lib/domain.ts';
import { relayDrafts, sentDraftSchema } from './drafts.ts';
import {
  handleWorkflows,
  hookPath,
  recentAlerts,
  relayWorkflows,
  startFromHook,
} from './workflows.ts';
import {
  ImageUploadError,
  imageStore,
  imageType,
  inlineImages,
  inlineMessages,
  referencedImages,
  storeInlineImages,
  storeInlineMessages,
  validImageHash,
} from './images.ts';

const uuid = z.string().uuid();
const path = z.string().min(1);
const pullAddress = z.string().url();
/** What another device asks about a chat's pull requests (src-tauri/core/src/worktrees/pulls.rs). */
const pullsRequest = z.discriminatedUnion('op', [
  z
    .object({
      op: z.literal('list'),
      path,
      named: z.array(pullAddress).optional(),
      since: z.string().optional(),
      quiet: z.boolean().optional(),
    })
    .strict(),
  z.object({ op: z.literal('files'), url: pullAddress }).strict(),
  z
    .object({
      op: z.literal('merge'),
      url: pullAddress,
      how: z.enum(['squash', 'merge', 'rebase']),
      delete: z.boolean(),
    })
    .strict(),
  z.object({ op: z.literal('draft'), url: pullAddress, draft: z.boolean() }).strict(),
  z.object({ op: z.literal('close'), url: pullAddress }).strict(),
  z.object({ op: z.literal('reopen'), url: pullAddress }).strict(),
]);
/** The files of a chat's folder, or the text of one (worktrees/files.rs). */
const projectRequest = z.discriminatedUnion('op', [
  z.object({ op: z.literal('list'), path }).strict(),
  z.object({ op: z.literal('read'), path, file: path }).strict(),
]);
/** What memories, instructions and skills say, and a memory's new text or its end (memories/files.rs). */
const memoriesRequest = z.discriminatedUnion('op', [
  z.object({ op: z.literal('read'), paths: z.array(path), whole: z.boolean().optional() }).strict(),
  z
    .object({ op: z.literal('skills'), names: z.array(z.string().min(1)), folder: path.optional() })
    .strict(),
  z
    .object({ op: z.literal('write'), path, text: z.string(), was: z.string().min(1) })
    .strict(),
  z.object({ op: z.literal('forget'), path, was: z.string().min(1) }).strict(),
  z
    .object({
      op: z.literal('restore'),
      path,
      text: z.string(),
      listed: z
        .array(
          z
            .object({
              at: z.number().int().nonnegative(),
              was: z.string(),
              now: z.string().optional(),
            })
            .strict(),
        )
        .optional(),
    })
    .strict(),
]);
/** A file as whoever changes it saw it, a skill with all its folder held. */
const fileSeen = z
  .object({ path, was: z.string().min(1), holds: z.string().min(1).optional() })
  .strict();
/** Everything a computer tells its agents, how it is used, and its changes (context_files.rs). */
const contextFilesRequest = z.discriminatedUnion('op', [
  z.object({ op: z.literal('look'), again: z.boolean().optional() }).strict(),
  z.object({ op: z.literal('open'), path }).strict(),
  z
    .object({
      op: z.literal('history'),
      conversationId: uuid,
      replies: z.array(z.number().int()),
      one: z.number().int().nonnegative().optional(),
    })
    .strict(),
  z.object({ op: z.literal('write'), path, text: z.string(), was: z.string().min(1) }).strict(),
  z.object({ op: z.literal('delete'), files: z.array(fileSeen) }).strict(),
  z.object({ op: z.literal('move'), files: z.array(fileSeen), to: path }).strict(),
  z
    .object({
      op: z.literal('switch'),
      files: z.array(z.object({ path, name: z.string().min(1) }).strict()),
      to: z.enum(['off', 'name']).optional(),
    })
    .strict(),
  z.object({ op: z.literal('list'), files: z.array(fileSeen) }).strict(),
  z.object({ op: z.literal('mend'), files: z.array(fileSeen) }).strict(),
  z.object({ op: z.literal('drop'), folders: z.array(fileSeen) }).strict(),
  z.object({ op: z.literal('undo'), id: uuid }).strict(),
  z
    .object({
      op: z.literal('ask'),
      projects: z.array(path).optional(),
      files: z.array(path).optional(),
      words: z.string().optional(),
    })
    .strict(),
  z.object({ op: z.literal('begun'), id: uuid, chat: uuid }).strict(),
  z.object({ op: z.literal('proposal'), id: uuid }).strict(),
  z.object({ op: z.literal('accept'), id: uuid, changes: z.array(z.string().min(1)) }).strict(),
  z
    .object({
      op: z.literal('dismiss'),
      id: uuid,
      changes: z.array(z.string().min(1)).optional(),
      unread: z.boolean().optional(),
    })
    .strict(),
]);
const jobInput = z
  .object({
    id: uuid,
    source: uuid,
    target: uuid,
    method: z.enum([
      'run',
      'usage',
      'account',
      'models',
      'title',
      'folderIcon',
      'folders',
      'context',
      'mentions',
      'nativeInstructions',
      'liveOutput',
      'toolOutput',
      'toolOutputImage',
      'toolOutputModel',
      'toolOutputModelViews',
      'toolOutputTable',
      'toolOutputDocument',
      'toolOutputFile',
      'mcp',
      'plugins',
      'undoFiles',
      'answer',
      'elicitation',
      'steer',
      'release',
      'stopWork',
      'tellAgent',
      'untellAgent',
      'goOn',
      'screens',
      'repository',
      'pulls',
      'project',
      'memories',
      'contextFiles',
      'signIn',
      'signInCode',
    ]),
    args: z.record(z.string(), z.unknown()),
  })
  .superRefine((job, ctx) => {
    if (
      job.method === 'screens' &&
      !z.object({ environmentId: uuid, request: screenRequestSchema }).strict().safeParse(job.args)
        .success
    )
      ctx.addIssue({ code: 'custom', message: 'Invalid screen request' });
    // The branches and worktrees of a folder there (src/lib/chat-worktrees.ts).
    if (
      job.method === 'repository' &&
      !z
        .object({ environmentId: uuid, request: repositoryRequestSchema })
        .strict()
        .safeParse(job.args).success
    )
      ctx.addIssue({ code: 'custom', message: 'Invalid repository request' });
    // The pull requests of a chat there, which its own `gh` reads and changes, and the files of its folder.
    if (
      job.method === 'pulls' &&
      !z.object({ environmentId: uuid, request: pullsRequest }).strict().safeParse(job.args).success
    )
      ctx.addIssue({ code: 'custom', message: 'Invalid pull request request' });
    if (
      job.method === 'project' &&
      !z.object({ environmentId: uuid, request: projectRequest }).strict().safeParse(job.args)
        .success
    )
      ctx.addIssue({ code: 'custom', message: 'Invalid project request' });
    if (
      job.method === 'memories' &&
      !z.object({ environmentId: uuid, request: memoriesRequest }).strict().safeParse(job.args)
        .success
    )
      ctx.addIssue({ code: 'custom', message: 'Invalid memories request' });
    if (
      job.method === 'contextFiles' &&
      !z.object({ environmentId: uuid, request: contextFilesRequest }).strict().safeParse(job.args)
        .success
    )
      ctx.addIssue({ code: 'custom', message: 'Invalid context files request' });
    // `closed`: the chat was moved to History, so what its work held goes too (leases).
    if (
      job.method === 'release' &&
      !z
        .object({ conversationId: uuid, connectionId: uuid, closed: z.boolean().optional() })
        .strict()
        .safeParse(job.args).success
    )
      ctx.addIssue({ code: 'custom', message: 'Invalid release request' });
    // One background command, Monitor or sub-agent of a chat there, by the call that started it.
    if (
      job.method === 'stopWork' &&
      !z
        .object({ conversationId: uuid, connectionId: uuid, id: z.string().min(1) })
        .strict()
        .safeParse(job.args).success
    )
      ctx.addIssue({ code: 'custom', message: 'Invalid stop request' });
    // What its user writes to a sub-agent of a chat there while it works, and takes back unread.
    if (
      job.method === 'tellAgent' &&
      !z
        .object({
          conversationId: uuid,
          connectionId: uuid,
          agent: z.string().min(1),
          words: toldSchema,
        })
        .strict()
        .safeParse(job.args).success
    )
      ctx.addIssue({ code: 'custom', message: 'Invalid message to a sub-agent' });
    if (
      job.method === 'untellAgent' &&
      !z
        .object({
          conversationId: uuid,
          connectionId: uuid,
          runId: uuid,
          agent: z.string().min(1),
          id: uuid,
        })
        .strict()
        .safeParse(job.args).success
    )
      ctx.addIssue({ code: 'custom', message: 'Invalid message to a sub-agent' });
    // Chats a stop cut off, each with the settings its user chose for it, what they answer to what it had
    // asked (src/lib/cut-off.ts), and whether it goes on with the chat that `started` it.
    if (
      job.method === 'goOn' &&
      !z
        .object({
          connectionId: uuid,
          chats: z
            .array(
              z
                .object({
                  chat: uuid,
                  reply: uuid,
                  settings: chatSettingsSchema.optional(),
                  answer: answerSchema.optional(),
                  started: z.literal(true).optional(),
                })
                .strict(),
            )
            .min(1),
        })
        .strict()
        .safeParse(job.args).success
    )
      ctx.addIssue({ code: 'custom', message: 'Invalid request to go on' });
    // A sign-in opened from another device, and the code its page showed there.
    if (
      job.method === 'signIn' &&
      !z
        .object({ provider: z.enum(['claude', 'codex']), connectionId: uuid })
        .strict()
        .safeParse(job.args).success
    )
      ctx.addIssue({ code: 'custom', message: 'Invalid sign-in request' });
    if (
      job.method === 'signInCode' &&
      !z
        .object({ connectionId: uuid, id: uuid, code: z.string().min(1) })
        .strict()
        .safeParse(job.args).success
    )
      ctx.addIssue({ code: 'custom', message: 'Invalid sign-in code' });
    if (job.method === 'mentions' && !mentionRequestSchema.safeParse(job.args).success)
      ctx.addIssue({ code: 'custom', message: 'Invalid mention search' });
    if (
      job.method === 'folderIcon' &&
      !z
        .object({
          conversationId: uuid,
          provider: z.enum(['claude', 'codex', 'gemini']),
          folder: z.string().min(1),
          firstMessage: z.string(),
          connectionId: uuid,
        })
        .strict()
        .safeParse(job.args).success
    )
      ctx.addIssue({ code: 'custom', message: 'Invalid folder icon request' });
    if (
      job.method === 'account' &&
      !z.object({ connectionId: uuid, input: accountActionSchema }).strict().safeParse(job.args)
        .success
    )
      ctx.addIssue({ code: 'custom', message: 'Invalid account action' });
    if (job.method === 'plugins' && !pluginRequestSchema.safeParse(job.args).success)
      ctx.addIssue({ code: 'custom', message: 'Invalid plugin management request' });
    if (
      job.method === 'elicitation' &&
      !z
        .object({ runId: uuid, connectionId: uuid, input: elicitationInputSchema })
        .strict()
        .safeParse(job.args).success
    )
      ctx.addIssue({ code: 'custom', message: 'Invalid MCP input request' });
    if (job.method === 'mcp' && !mcpRequestSchema.safeParse(job.args).success)
      ctx.addIssue({ code: 'custom', message: 'Invalid MCP management request' });
    if (
      job.method === 'undoFiles' &&
      !z
        .object({
          conversationId: uuid,
          runId: uuid,
          connectionId: uuid,
          commit: z.boolean(),
          // Which files, by the names the computer told; all of the chat's; and the Undo to bring back.
          files: z.array(z.string()).optional(),
          whole: z.boolean().optional(),
          back: uuid.optional(),
        })
        .strict()
        .safeParse(job.args).success
    ) {
      ctx.addIssue({ code: 'custom', message: 'Invalid Undo request' });
    }
    if (
      job.method === 'steer' &&
      !z
        .object({ runId: uuid, connectionId: uuid, input: steeringMessageSchema })
        .strict()
        .safeParse(job.args).success
    )
      ctx.addIssue({ code: 'custom', message: 'Invalid steering request' });
    if (
      job.method === 'nativeInstructions' &&
      !z
        .object({
          conversationId: uuid,
          provider: z.enum(['claude', 'codex', 'gemini']),
          connectionId: uuid,
        })
        .strict()
        .safeParse(job.args).success
    ) {
      ctx.addIssue({ code: 'custom', message: 'Invalid native instruction request' });
    }
    const toolId = z
      .string()
      .min(1)
      .refine((id) => !/[\u0000-\u001f\u007f]/.test(id));
    if (
      job.method === 'toolOutput' &&
      !z
        .object({ runId: uuid, toolId, connectionId: uuid, full: z.boolean().optional() })
        .strict()
        .safeParse(job.args).success
    )
      ctx.addIssue({ code: 'custom', message: 'Invalid tool output request' });
    // What a command prints while it runs, from the reader's place on (src/lib/live-output.ts).
    if (
      job.method === 'liveOutput' &&
      !z
        .object({ runId: uuid, toolId, connectionId: uuid, after: livePlaceSchema.optional() })
        .strict()
        .safeParse(job.args).success
    )
      ctx.addIssue({ code: 'custom', message: 'Invalid live output request' });
    if (
      job.method === 'toolOutputImage' &&
      !z
        .object({
          runId: uuid,
          toolId,
          index: z.number().int().nonnegative(),
          connectionId: uuid,
        })
        .strict()
        .safeParse(job.args).success
    )
      ctx.addIssue({ code: 'custom', message: 'Invalid tool output image request' });
    if (
      (job.method === 'toolOutputModel' || job.method === 'toolOutputModelViews') &&
      !z
        .object({
          runId: uuid,
          toolId,
          index: z.number().int().nonnegative(),
          connectionId: uuid,
        })
        .strict()
        .safeParse(job.args).success
    )
      ctx.addIssue({ code: 'custom', message: 'Invalid tool output model request' });
    // A table's page, a document's text and a whole file a reply showed, by the call that kept it.
    const shown = {
      runId: uuid,
      toolId,
      index: z.number().int().nonnegative(),
      connectionId: uuid,
    };
    const position = z.number().int().nonnegative().max(Number.MAX_SAFE_INTEGER);
    if (
      job.method === 'toolOutputTable' &&
      !z
        .object({ ...shown, sheet: position, start: position, count: position })
        .strict()
        .safeParse(job.args).success
    )
      ctx.addIssue({ code: 'custom', message: 'Invalid tool output table request' });
    if (
      job.method === 'toolOutputDocument' &&
      !z
        .object({ ...shown, head: z.number().int().positive().optional() })
        .strict()
        .safeParse(job.args).success
    )
      ctx.addIssue({ code: 'custom', message: 'Invalid tool output document request' });
    if (job.method === 'toolOutputFile' && !z.object(shown).strict().safeParse(job.args).success)
      ctx.addIssue({ code: 'custom', message: 'Invalid tool output file request' });
    if (
      job.method === 'answer' &&
      !z
        .object({ runId: uuid, connectionId: uuid, answer: answerSchema })
        .strict()
        .safeParse(job.args).success
    )
      ctx.addIssue({ code: 'custom', message: 'Invalid question response' });
  });
/** How a request goes, as the computer that does it tells. */
const jobUpdate = z.object({
  status: z.enum(['running', 'complete', 'cancelled', 'error']),
  events: z.array(z.unknown()),
  result: z.unknown().optional(),
  error: z.string().optional(),
  cutOff: cutOffSchema.optional().catch(undefined),
  // What was asked and by whom, for a relay that does not know it (src-tauri/core/src/devices/jobs.rs).
  request: z.record(z.string(), z.unknown()).optional(),
});
const presenceInput = z.object({
  accountUpdates: z.array(accountUpdateSchema).optional(),
  features: z.array(z.enum(['signIn', 'server'])).optional(),
  // The computer sends the messages devices queue for its chats (src/lib/queue.ts).
  queues: z.literal(true).optional(),
  // It answers other devices about its folders' git repositories (src/lib/chat-worktrees.ts).
  repositories: z.literal(true).optional(),
  // It takes what a user writes to a sub-agent of its chats (src-tauri/core/src/background_work/tells.rs).
  subAgents: z.literal(true).optional(),
  // The chats its Monitors keep at work (src/lib/monitored-chats.ts), and the start of its app,
  // with which those of an earlier one ended.
  monitoring: z.array(uuid).optional(),
  start: uuid.optional(),
  // The chats whose commands wait for PowerShell, and when it was found not to start there
  // (src-tauri/core/src/powershell.rs).
  hangs: z
    .object({ since: z.number().int().nonnegative(), chats: z.array(uuid).min(1) })
    .optional(),
  environmentId: uuid,
  connections: z.array(
    z.object({
      connectionId: uuid,
      installed: z.boolean(),
      auth: z.enum(['ready', 'login', 'unknown']),
      detail: z.string(),
      version: z.string().nullable(),
    }),
  ),
  running: z.array(uuid),
});
const count = z.number().int().nonnegative();
/** The replicated fields other than the conversations, which move together. */
const metaSchema = sharedSchema.omit({ conversations: true });
const chatSchema = z.unknown().transform(readNaming);
const patchInput = z.object({
  revision: count,
  // The name its sender gives this upload, by which it asks whether it came where the answer was lost.
  upload: uuid.optional(),
  // Its sender knows of pieces: it names those of its chats, and sent this relay any that it lacked.
  pieces: z.literal(true).optional(),
  meta: metaSchema.optional(),
  upsert: z.array(chatSchema).optional(),
  remove: z.array(uuid).optional(),
});
/** Everything but the conversations, as stored. */
const metaOf = (workspace: NamingWorkspace): z.infer<typeof metaSchema> => {
  const { conversations, ...meta } = workspace;
  return meta;
};
const terminal = (status: string) => ['complete', 'error', 'cancelled'].includes(status);
/** The messages a run request carries, whose images the image store keeps. */
const runMessages = (job: { method: string; args: Record<string, unknown> }) => {
  if (job.method !== 'run') return undefined;
  const messages = (job.args.request as { messages?: unknown } | undefined)?.messages;
  return Array.isArray(messages) ? (messages as { images?: unknown[] }[]) : undefined;
};
/**
 * How much conversation data one answer to `v1/state/chats` carries before it names the rest for
 * the device to ask for next: it always carries at least one, whatever its size, and refuses none.
 * Uploads, requests and their updates have no size limit (requested 2026-10-10).
 */
const chatsAnswerBudget = 32_000_000;
const hashesInput = z.strictObject({ hashes: z.array(pieceHash) });
const piecesInput = z.strictObject({ pieces: z.record(pieceHash, z.unknown()) });
/** How long at a time chats from before pieces are cut into them, in milliseconds. */
const cutFor = 40;
/** How many uploads of a device it knows by name: what the user of a page changes in some hours. */
const rememberedUploads = 50;
/**
 * Optional reads of a kept tool result, and screen requests, whose large results leave as soon
 * as the requester has them, or a minute after they finish when it never asks.
 */
const resultRead = (method: string) =>
  method === 'screens' ||
  method === 'repository' ||
  method === 'pulls' ||
  method === 'project' ||
  method === 'memories' ||
  method === 'contextFiles' ||
  // A sign-in's page and codes leave the relay once the device that opened it has them.
  method === 'signIn' ||
  method === 'signInCode' ||
  method === 'liveOutput' ||
  method === 'toolOutput' ||
  method === 'toolOutputImage' ||
  method === 'toolOutputModel' ||
  method === 'toolOutputModelViews' ||
  method === 'toolOutputTable' ||
  method === 'toolOutputDocument' ||
  method === 'toolOutputFile';
export function createRelay({
  token,
  directory,
  webDirectory,
  downloadsDirectory,
  now = Date.now,
  pushSender,
  icons = siteIcons({ now }),
  limits: { answer = chatsAnswerBudget } = {},
}: {
  token: string;
  directory: string;
  webDirectory?: string;
  downloadsDirectory?: string;
  now?: () => number;
  pushSender?: PushSender;
  icons?: SiteIcons;
  /** The conversation answer budget, in characters. */
  limits?: { answer?: number };
}) {
  if (token.length < 32)
    throw new Error('AGENT_STUDIO_RELAY_TOKEN must have at least 32 characters.');
  const files = publicFiles(webDirectory);
  const registry = workspaceRegistry(directory, token);
  const contexts = new Map<string, ReturnType<typeof createContext>>();
  function createContext(workspace: RelayWorkspace) {
    const { directory, secret: token } = workspace;
    let retired = false;
    const active = () => {
      try {
        return !retired && registry.active(workspace);
      } catch {
        return false;
      }
    };
    mkdirSync(directory, { recursive: true, mode: 0o700 });
    const sessions = sessionStore(directory, token, now);
    // Definitions and runs of workflows, beside the workspace.
    const workflows = relayWorkflows(directory, now);
    const images = imageStore(directory, now);
    // What the replies of its chats recorded and the pages they showed, which the chats name.
    const pieces = pieceStore(directory, now);
    /**
     * A chat as those read it who go by what it says and how it stands: without the work and the pages,
     * which it names. Made once for each copy of it.
     */
    const lights = new WeakMap<NamingChat, Conversation>();
    const light = (chat: NamingChat) => {
      const made = lights.get(chat) ?? lightChat(chat as Conversation, undefined, true);
      lights.set(chat, made);
      return made;
    };
    const held = (id: string | undefined) => state.workspace.conversations.find((c) => c.id === id);
    /** Throws for the first of these chats that can't be read whole, as a piece of it is gone. */
    const complete = (conversations: readonly NamingChat[]) => {
      const lacks = conversations.find((chat) => pieces.lacking([chat]).length);
      if (lacks) throw new MissingPiece(lacks);
    };
    // What the devices' composers hold and have not sent, beside it too (relay/drafts.ts).
    const drafts = relayDrafts(directory, now, images.renew);
    const devices = signedInDevices({
      directory,
      now,
      sessionActive: (identity) => active() && sessions.active(identity),
    });
    // The chats each computer's Monitors keep at work, which have not finished.
    const monitors = new MonitorReports(now());
    const push = pushService({
      directory,
      token,
      now,
      active,
      sessionActive: (identity) => active() && sessions.active(identity),
      send: pushSender,
      // A workflow's chats stay out of the count, as they stay out of the chat lists, and so do
      // the chats Monitors keep at work and those a usage limit holds back; a comparison counts
      // once.
      pendingCount: () =>
        listedPendingCount(
          state.workspace.conversations.map(light),
          state.workspace.comparisons,
          workflows.workflowChats(),
          new Map(
            [...jobs.values()]
              .filter((job) => job.method === 'run')
              .map((job) => [job.id, jobAwaitsAnswer(job) ? 'waiting' : job.status]),
          ),
          monitors.chats(now()),
          now(),
        ),
      conversationTitle: (id) => held(id)?.title,
      conversationExists: (id) => !!held(id),
      work: pieces.work,
      // The runs of a comparison end quietly but the last, which announces them all, and so does
      // a chat that did its work for another chat's agent, which started it or asked it for something.
      quiet: (id, run) => {
        const chat = held(id);
        return (
          workflows.workflowChats().has(id) ||
          (!!chat && worksForAgent(light(chat), run)) ||
          quietRun(
            id,
            state.workspace.conversations.map(light),
            state.workspace.comparisons,
            monitors.chats(now()),
          )
        );
      },
      isolated: (id) => workflows.runChats().has(id),
      monitors,
      passed: (id, runId) => {
        const chat = held(id);
        if (!chat) return true;
        // A run the chat does not hold yet ended before its computer's checkpoint arrived.
        const reply = chat.messages.findLastIndex((m) => m.runId === runId);
        // What it answers another chat's agent meanwhile leaves that reply its user's last.
        const later = chat.messages.slice(reply + 1, toldEnd(chat.messages));
        return reply >= 0 && later.some((m) => m.role === 'assistant' && !m.idleCompact);
      },
    });
    const saved = savedState(directory, now);
    let found: ReturnType<typeof saved.read>;
    try {
      found = saved.read();
    } catch {
      throw new Error('Relay data is unreadable; preserved without overwriting.');
    }
    // The whole workspace stays in memory: push, pending counts, titles and the whole-state routes
    // all read it.
    let state: RelayState = found?.state ?? {
      instanceId: crypto.randomUUID(),
      version: 2,
      revision: 0,
      workspace: emptyShared(),
      chatRevisions: {},
      metaRevision: 0,
      cut: true,
    };
    const peers = new Map<string, Presence>();
    const jobs = new Map<string, RelayJob & { created: number; updated: number }>();
    /**
     * Conversations as a device sent them, with the recorded work of each message that left it out
     * (tool calls, reasoning and file diffs) put back from this relay's copy of that message, its
     * own conversation's first: the Viewer uploads light chats (src/lib/light-chats.ts), and no
     * app's upload ever erases the work a reply recorded. Nor does one that does not know of
     * worktrees or of chats agents start erase where a chat works or which chat started it, which
     * never change, or one that does not know of Codex's Persistent mode erase whether the chat, or
     * a reply of it, is in it, or one that knows of no stops which message a chat went on after one
     * with, or of no such messages which chat's agent wrote one that needs an answer. When a chat's
     * settings were chosen stays as long as they do. What an app that knows of no pieces sends is cut
     * into them (`cuts`).
     *
     * These go by what a chat says of itself, and pass on what it names as it is.
     */
    const restored = (sent: NamingChat[], cuts: boolean): NamingChat[] => {
      const conversations = sent as Conversation[];
      const all = state.workspace.conversations as Conversation[];
      const held = new Map(all.map((c) => [c.id, c]));
      let everywhere: ReturnType<typeof messagesById> | undefined;
      return conversations.map((conversation) => {
        const own = held.get(conversation.id);
        const mine = own ? messagesById([own]) : undefined;
        // Whoever sends it knows the messages that wait in it here, and what they carry.
        const queue = state.workspace.queuedMessages ?? [];
        const waiting = queue.filter((m) => m.conversationId === conversation.id);
        const [, known] = sameChoice(
          sameMarks(samePersistence(sameOrigin([own, conversation]))),
          true,
          waiting.map((m) => m.chosenAt),
        );
        const chat = restoreChat(
          known!,
          (id) => mine?.get(id) ?? (everywhere ??= messagesById(all)).get(id),
          (message) =>
            pieces.whole({ ...conversation, messages: [message], rewind: undefined }).messages[0],
        );
        return cuts ? cutChat(chat, [own], pieces.keep) : chat;
      });
    };
    /** Settings as a device sent them, with what its app may not know of a queued message. */
    const restoredMeta = <M extends Pick<SharedWorkspace, 'queuedMessages'>>(meta: M): M => {
      const queue = withSettings(meta.queuedMessages, state.workspace.queuedMessages);
      return queue ? { ...meta, queuedMessages: queue } : meta;
    };
    /** A whole workspace from an app without the incremental routes, marking what moved. */
    const replaced = (workspace: NamingWorkspace): RelayState => {
      const revision = state.revision + 1;
      const before = new Map(state.workspace.conversations.map((c) => [c.id, c]));
      const chatRevisions: Record<string, number> = {};
      // One that did not change stays the object it was, which is saved.
      const conversations = workspace.conversations.map((conversation) => {
        const { id } = conversation;
        const own = before.get(id);
        const kept = own && sameData(own, conversation) ? own : undefined;
        chatRevisions[id] = kept ? (state.chatRevisions[id] ?? revision) : revision;
        return kept ?? conversation;
      });
      return {
        instanceId: state.instanceId,
        version: 2,
        revision,
        workspace: { ...workspace, conversations },
        chatRevisions,
        metaRevision: sameData(metaOf(state.workspace), metaOf(workspace))
          ? state.metaRevision
          : revision,
        took: state.took,
        cut: state.cut,
      };
    };
    /** The conversations and meta a device sent, over what this relay already holds. */
    const patched = (value: z.infer<typeof patchInput>, device?: string): RelayState => {
      const revision = state.revision + 1;
      const chatRevisions = { ...state.chatRevisions };
      const remove = new Set(value.remove ?? []);
      for (const id of remove) delete chatRevisions[id];
      const conversations = state.workspace.conversations.filter((c) => !remove.has(c.id));
      for (const conversation of value.upsert ?? []) {
        const at = conversations.findIndex((c) => c.id === conversation.id);
        // Data a device already holds must not look new to the others.
        if (at >= 0 && sameData(conversations[at], conversation)) continue;
        if (at >= 0) conversations[at] = conversation;
        else conversations.push(conversation);
        chatRevisions[conversation.id] = revision;
      }
      const meta = metaOf(state.workspace);
      const moved = !!value.meta && !sameData(meta, value.meta);
      return {
        instanceId: state.instanceId,
        version: 2,
        revision,
        workspace: { ...(moved ? value.meta! : meta), conversations },
        chatRevisions,
        metaRevision: moved ? revision : state.metaRevision,
        took:
          value.upload && device
            ? {
                ...state.took,
                [device]: [...(state.took?.[device] ?? []), value.upload].slice(-rememberedUploads),
              }
            : state.took,
        cut: state.cut,
      };
    };
    const manifest = (device?: string) => ({
      instanceId: state.instanceId,
      revision: state.revision,
      metaRevision: state.metaRevision,
      chats: state.chatRevisions,
      took: device && state.took?.[device],
    });
    const save = (next: RelayState) => {
      // What the chats name is there before they are.
      pieces.settled();
      saved.save(next);
      state = next;
    };
    // Images saved inline before the image store move into it once, with the file they came
    // from kept beside it.
    if (found?.whole && storeInlineImages(state.workspace.conversations, images)) {
      const backup = join(directory, 'workspace-before-images.json');
      if (!existsSync(backup)) copyFileSync(join(directory, 'workspace.json'), backup);
    }
    // A paired but empty relay must retain its identity before the first workspace edit, and
    // conversations that have no files of their own yet get them.
    if (!found || found.whole) save(state);
    /** The chats of a relay from before pieces that are yet to be cut into them. */
    const uncut = state.cut ? [] : state.workspace.conversations.map(({ id }) => id);
    let cutting = false;
    /**
     * Cuts them a few milliseconds at a time, beside what the relay answers meanwhile. Each holds what it
     * did, so its revision stays and no device reads it again.
     */
    async function cutOlder() {
      if (cutting) return;
      cutting = true;
      try {
        while (uncut.length && active()) {
          const until = performance.now() + cutFor;
          const conversations = [...state.workspace.conversations];
          const places = new Map(conversations.map(({ id }, at) => [id, at]));
          let done = 0;
          while (done < uncut.length && (!done || performance.now() < until)) {
            const at = places.get(uncut[done++]);
            if (at !== undefined) conversations[at] = cutChat(conversations[at], [], pieces.keep);
          }
          save({
            ...state,
            workspace: { ...state.workspace, conversations },
            cut: done === uncut.length || undefined,
          });
          uncut.splice(0, done);
          await new Promise((go) => setTimeout(go, cutFor).unref());
        }
      } catch {
        /* A disk that is full, or a folder that is gone: the relay goes on with them as they are. */
      } finally {
        cutting = false;
      }
    }
    let imagesPrunedAt = 0;
    const expire = () => {
      for (const [id, job] of jobs) {
        // A request runs as long as its computer keeps reporting it, however long that is; only a
        // computer that stops reporting for 45 seconds ends it.
        if (!terminal(job.status) && now() - job.updated > 45_000) {
          job.status = 'error';
          // It may run on all the same, so what that computer tells of it later stands.
          job.silent = true;
          job.error =
            'The execution environment disconnected or the request expired. It will not be replayed automatically.';
          job.updated = now();
          push.jobUpdated(job);
        }
        if (
          terminal(job.status) &&
          now() - job.updated > (resultRead(job.method) ? 60_000 : 600_000)
        )
          jobs.delete(id);
      }
      for (const [id, peer] of peers)
        if (now() - peer.seenAt > 24 * 60 * 60 * 1000) peers.delete(id);
      saved.tidy();
      drafts.tidy();
      // Images nothing refers to any more leave the store, an hour apart at most.
      if (now() - imagesPrunedAt >= 60 * 60 * 1000) {
        imagesPrunedAt = now();
        const runs = [...jobs.values()].flatMap((job) => runMessages(job) ?? []);
        // Messages queued behind a reply name images too, until the computer running it sends
        // them, and so do drafts not sent yet.
        images.prune(
          referencedImages(state.workspace.conversations, [
            runs,
            state.workspace.queuedMessages ?? [],
            drafts.entries(),
          ]),
        );
        pieces.tidy(state.workspace.conversations);
      }
    };
    async function body(req: IncomingMessage, authorized: () => boolean, allowEmpty = false) {
      let length = 0;
      const chunks: Buffer[] = [];
      for await (const chunk of req) {
        length += chunk.length;
        chunks.push(chunk);
      }
      if (!authorized()) throw new Error('Workspace access was revoked. Pair this device again.');
      if (allowEmpty && length === 0) return {};
      return JSON.parse(Buffer.concat(chunks).toString('utf8'));
    }
    async function handle(
      req: IncomingMessage,
      res: ServerResponse,
      bearer: boolean,
      browserActor: string | undefined,
      sessionIdentity: string | undefined,
    ) {
      const head = { 'Content-Type': 'application/json', 'Cache-Control': 'no-store' };
      const send = (code: number, data: unknown) => {
        res.writeHead(code, head);
        res.end(JSON.stringify(data));
      };
      // Each part once the device took those before it: a whole state outgrows what one text can hold, and
      // 720 MB of it what Node keeps for a device to take.
      const sendParts = async (code: number, parts: Iterable<string | Uint8Array>) => {
        res.writeHead(code, head);
        for (const part of parts) {
          if (res.destroyed) return;
          if (res.write(part)) continue;
          await new Promise<void>((taken) => {
            const go = () => {
              res.off('drain', go).off('close', go);
              taken();
            };
            res.on('drain', go).on('close', go);
          });
        }
        res.end();
      };
      const actor = req.headers['x-environment-id'];
      const device = uuid.safeParse(actor).data;
      // Apps that know the image store say so; the others read images inline.
      const references = req.headers['x-studio-images'] === '1';
      // A chat as an app reads it that does not ask for the names of its pieces.
      const forApp = (chat: NamingChat): Conversation => {
        const whole = pieces.whole(chat);
        return references ? whole : inlineImages([whole], images)[0];
      };
      // The whole state, a conversation at a time. Which uploads the relay took of each device is for that
      // device alone, and whether it cut its chats into pieces for itself.
      const sendState = async (code: number, conversations = state.workspace.conversations) => {
        // One left out would count as deleted.
        complete(conversations);
        const { took: _, cut: __, ...value } = state;
        const all = { ...value.workspace, conversations };
        await sendParts(
          code,
          stateParts({ ...value, workspace: all, workspaceId: workspace.id }, forApp),
        );
      };
      const authorized = () =>
        active() && (bearer || (!!sessionIdentity && sessions.active(sessionIdentity)));
      if (!authorized()) {
        send(401, { error: 'Workspace access was revoked. Pair this device again.' });
        return;
      }
      expire();
      if (sessionIdentity) devices.seen(sessionIdentity, req.headers['user-agent']);
      try {
        const url = new URL(req.url ?? '/', 'http://relay.local');
        if (
          url.pathname === '/v1/workspace-admin' ||
          url.pathname.startsWith('/v1/workspace-admin/')
        ) {
          try {
            if (url.search)
              throw new WorkspaceAdminError(
                400,
                'invalid_admin_payload',
                'Workspace administration does not accept query parameters.',
              );
            const capability = registry.administration(workspace);
            if (url.pathname === '/v1/workspace-admin' && req.method === 'GET') {
              send(200, capability);
              return;
            }
            if (capability.role !== 'admin')
              throw new WorkspaceAdminError(
                403,
                'admin_required',
                'An administrator role is required to manage workspaces.',
              );
            if (url.pathname === '/v1/workspace-admin/workspaces' && req.method === 'POST') {
              const input = await body(req, authorized);
              send(201, registry.adminCreate(workspace, authorized, input, now));
              return;
            }
            const match = url.pathname.match(
              /^\/v1\/workspace-admin\/workspaces\/(owner|[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12})(?:\/(rotate|disable))?$/,
            );
            if (!match) {
              send(404, { error: 'Unknown workspace administration operation.' });
              return;
            }
            if (!match[2] && req.method === 'PUT') {
              const input = await body(req, authorized);
              send(200, registry.adminEdit(workspace, authorized, match[1], input));
              return;
            }
            if (match[2] && req.method === 'POST') {
              z.object({})
                .strict()
                .parse(await body(req, authorized, true));
              send(
                200,
                match[2] === 'rotate'
                  ? registry.adminRotate(workspace, authorized, match[1])
                  : registry.adminDisable(workspace, authorized, match[1]),
              );
              return;
            }
            send(405, { error: 'Method not allowed.' });
          } catch (error) {
            if (!authorized())
              send(401, {
                code: 'workspace_revoked',
                error: 'Workspace access was revoked. Pair this device again.',
              });
            else if (error instanceof WorkspaceAdminError)
              send(error.status, { code: error.code, error: error.message });
            else if (error instanceof z.ZodError || error instanceof SyntaxError)
              send(400, {
                code: 'invalid_admin_payload',
                error: 'Invalid workspace administration request.',
              });
            else
              send(503, {
                error: 'Workspace administration storage is unavailable. Please try again shortly.',
              });
          }
          return;
        }
        // The phones and browsers signed in here, and whether they are told of chats.
        if (url.pathname === '/v1/devices' || url.pathname === '/v1/devices/alerts') {
          const changes = url.pathname === '/v1/devices/alerts';
          if (req.method !== (changes ? 'PUT' : 'GET')) {
            send(405, { error: 'Method not allowed.' });
            return;
          }
          if (changes) {
            const asked = z.object({ on: z.boolean() }).strict();
            const value = asked.safeParse(await body(req, authorized));
            if (!value.success) {
              send(400, { error: 'Say whether they are told.' });
              return;
            }
            push.tell(value.data.on);
          }
          const subscribed = push.subscribed();
          send(200, {
            alerts: push.tells(),
            devices: devices.list().map(({ session, ...device }) => ({
              ...device,
              id: session.slice(0, 16),
              alerts: subscribed.has(session),
            })),
          });
          return;
        }
        if (url.pathname === '/v1/notification-view' && req.method === 'POST') {
          const value = z
            .object({
              viewId: uuid,
              revision: z.number().int().positive().max(Number.MAX_SAFE_INTEGER),
              conversationId: uuid.nullable(),
            })
            .strict()
            .parse(await body(req, authorized));
          push.view(
            `${sessionIdentity ?? actor}:${value.viewId}`,
            value.revision,
            value.conversationId,
            sessionIdentity,
          );
          // A browser's alerts for chats read since they arrived, for its page to close.
          send(200, { ok: true, close: sessionIdentity ? push.stale(sessionIdentity) : [] });
          return;
        }
        if (url.pathname === '/v1/push' || url.pathname === '/v1/push/test') {
          if (!browserActor || actor !== browserActor) {
            send(403, { error: 'Manage notifications from the paired browser on this device.' });
            return;
          }
          const session = sessionIdentity!;
          try {
            if (url.pathname === '/v1/push/test' && req.method === 'POST') {
              push.test(session);
              send(202, { queued: true });
            } else if (url.pathname === '/v1/push' && req.method === 'GET') {
              send(200, push.status(session));
            } else if (url.pathname === '/v1/push' && req.method === 'PUT') {
              push.subscribe(
                session,
                browserActor,
                await body(req, authorized),
                req.headers.origin!,
              );
              send(200, push.status(session));
            } else if (url.pathname === '/v1/push' && req.method === 'DELETE') {
              push.unsubscribe(session);
              send(200, { enabled: false });
            } else send(405, { error: 'Method not allowed.' });
          } catch (error) {
            if (!authorized()) throw error;
            send(400, {
              error:
                error instanceof z.ZodError
                  ? 'Invalid push subscription.'
                  : error instanceof Error && /^Enable notifications/.test(error.message)
                    ? error.message
                    : 'Notification settings could not be saved. Please try again.',
            });
          }
          return;
        }
        if (url.pathname === '/v1/state' && req.method === 'GET') {
          // The Viewer starts from light chats and reads a chat whole when it shows it, and asks
          // for them without their pages' source once this relay says it keeps that too.
          const pages = url.searchParams.get('pages') === '1';
          const all = state.workspace.conversations;
          const without = (c: NamingChat) => lightChat(c as Conversation, undefined, pages);
          await sendState(200, url.searchParams.get('light') === '1' ? all.map(without) : all);
          return;
        }
        // Pollers holding the current revision skip downloading the whole workspace.
        if (url.pathname === '/v1/state/revision' && req.method === 'GET') {
          send(200, {
            instanceId: state.instanceId,
            workspaceId: workspace.id,
            revision: state.revision,
            // Messages here keep references to images this relay stores.
            images: 1,
            // Chats can be read light, and uploads keep the recorded work they leave out.
            light: 1,
            // Light chats can leave out the source of their pages too, which uploads also keep.
            pages: 1,
            // What replies recorded and the pages they showed are kept as pieces, which chats can name.
            pieces: 1,
            // When a chat's settings were chosen stays here (src/lib/queue.ts).
            choices: 1,
            // The workflow store's revision: it moves with every change of a workflow.
            workflows: workflows.revision(),
            // The drafts store's id and revision, which moves with every change of a draft.
            drafts: drafts.state(),
            // Drafts name their images there, which this relay keeps for them.
            draftImages: 1,
          });
          return;
        }
        // Unsent drafts: those that changed after a revision of the store, and the drafts a
        // device sends, each taken when it had seen the one held (relay/drafts.ts).
        if (url.pathname === '/v1/drafts/read' && req.method === 'POST') {
          const value = z
            .object({ since: count })
            .strict()
            .parse(await body(req, authorized));
          send(200, drafts.read(value.since));
          return;
        }
        if (url.pathname === '/v1/drafts/write' && req.method === 'POST') {
          const value = z
            .object({ since: count, drafts: z.array(sentDraftSchema) })
            .strict()
            .parse(await body(req, authorized));
          send(200, drafts.write(value.drafts, value.since));
          return;
        }
        // Which revision last changed each conversation, so a device downloads and uploads only
        // what moved. Apps without these routes keep using the whole-state ones above.
        if (url.pathname === '/v1/state/manifest' && req.method === 'GET') {
          send(200, manifest(device));
          return;
        }
        if (url.pathname === '/v1/state/meta' && req.method === 'GET') {
          send(200, { ...manifest(), meta: metaOf(state.workspace) });
          return;
        }
        if (url.pathname === '/v1/state/chats' && req.method === 'POST') {
          const value = z
            .object({
              ids: z.array(uuid),
              // Light chats, except those named in `full`, such as the one the Viewer shows, and
              // with `pages` without the source of their pages either.
              light: z.boolean().optional(),
              pages: z.boolean().optional(),
              full: z.array(uuid).optional(),
              // Naming their pieces, of which the device asks for those it does not have.
              pieces: z.literal(true).optional(),
            })
            .strict()
            .parse(await body(req, authorized));
          const held = new Map(state.workspace.conversations.map((c) => [c.id, c]));
          const whole = new Set(value.full ?? []);
          // One answer carries conversations up to a budget, always at least one, in the order
          // asked for, and names the rest, so a device asking for many large ones reads them in
          // turns. Each is written as text once, and the rest not at all: a computer that syncs
          // for the first time asks for every one of them.
          const texts: string[] = [];
          const rest: string[] = [];
          const broken: string[] = [];
          let lost: MissingPiece | undefined;
          let size = 0;
          for (const id of new Set(value.ids)) {
            const conversation = held.get(id);
            if (!conversation) continue;
            if (!rest.length) {
              const copy =
                value.light && !whole.has(id)
                  ? lightChat(conversation as Conversation, undefined, value.pages)
                  : conversation;
              let text: string;
              try {
                text = JSON.stringify(value.pieces ? copy : forApp(copy));
              } catch (error) {
                if (!(error instanceof MissingPiece)) throw error;
                lost ??= error;
                broken.push(id);
                continue;
              }
              if (!texts.length || size + text.length <= answer) {
                texts.push(text);
                size += text.length;
                continue;
              }
            }
            rest.push(id);
          }
          // One that can't be given whole is yet to come, and where nothing else comes its sender hears why. Were
          // it left out without a word, an app up to 2.0.5 would take its own older copy for the relay's, and
          // send that over what others wrote since.
          if (lost && !texts.length) throw lost;
          rest.push(...broken);
          const { chats: chatRevisions, ...known } = manifest();
          // Nobody reads these any more: for 2,984 chats they were twice as long as most answers are.
          const unread = value.pieces ? {} : { chatRevisions };
          const start = JSON.stringify({ ...known, rest, ...unread }).slice(0, -1);
          res.writeHead(200, head);
          res.end(`${start},"chats":[${texts.join(',')}]}`);
          return;
        }
        // The pieces chats name: which of these this relay lacks, so that a device sends each one once,
        // those a device sends, before a chat that names them, and those one asks for.
        if (url.pathname === '/v1/pieces/missing' && req.method === 'POST') {
          const { hashes } = hashesInput.parse(await body(req, authorized));
          send(200, { missing: pieces.missing(hashes) });
          return;
        }
        if (url.pathname === '/v1/pieces/keep' && req.method === 'POST') {
          const value = piecesInput.parse(await body(req, authorized));
          for (const [hash, piece] of Object.entries(value.pieces)) pieces.take(hash, piece);
          send(200, {});
          return;
        }
        if (url.pathname === '/v1/pieces' && req.method === 'POST') {
          const { hashes } = hashesInput.parse(await body(req, authorized));
          // As with conversations, one answer carries pieces up to a budget and names the rest.
          const found: (string | Uint8Array)[] = [];
          const gone: string[] = [];
          const rest: string[] = [];
          let size = 0;
          for (const hash of new Set(hashes)) {
            const text = size < answer ? pieces.text(hash) : undefined;
            if (text) {
              found.push(`${size ? ',' : ''}"${hash}":`, text);
              size += text.length;
            } else (size < answer ? gone : rest).push(hash);
          }
          const end = `},"gone":${JSON.stringify(gone)},"rest":${JSON.stringify(rest)}}`;
          await sendParts(200, ['{"pieces":{', ...found, end]);
          return;
        }
        if (url.pathname === '/v1/state/patch' && req.method === 'POST') {
          const value = patchInput.parse(await body(req, authorized));
          storeInlineImages(value.upsert ?? [], images);
          if (value.revision !== state.revision) {
            // The sender's manifest is stale; it can retry without downloading everything.
            send(409, manifest(device));
            return;
          }
          const lacks = pieces.lacking(value.upsert ?? []);
          if (lacks.length) {
            send(422, { error: 'The relay lacks pieces that these chats name.', lacks });
            return;
          }
          const previous = state.workspace;
          save(
            patched(
              {
                ...value,
                ...(value.meta ? { meta: restoredMeta(value.meta) } : {}),
                ...(value.upsert ? { upsert: restored(value.upsert, !value.pieces) } : {}),
              },
              device,
            ),
          );
          push.changed(previous, state.workspace);
          send(200, manifest(device));
          return;
        }
        if (url.pathname === '/v1/state' && req.method === 'PUT') {
          const value = z
            .object({ revision: z.number().int().nonnegative(), workspace: sharedSchema })
            .parse(await body(req, authorized));
          storeInlineImages(value.workspace.conversations, images);
          if (value.revision !== state.revision) {
            await sendState(409);
            return;
          }
          const previous = state.workspace;
          const conversations = restored(value.workspace.conversations, true);
          // Its answer is all of them, so what can't be read for that is not taken either.
          conversations.forEach(pieces.whole);
          // Record what actually moved, so a device on the incremental routes still sees
          // exactly the conversations this whole upload changed.
          save(replaced({ ...restoredMeta(value.workspace), conversations }));
          push.changed(previous, state.workspace);
          await sendState(200);
          return;
        }
        // Which of these images this relay lacks, so a device uploads each one once.
        if (url.pathname === '/v1/images/missing' && req.method === 'POST') {
          const value = z
            .object({ hashes: z.array(z.string().regex(/^[0-9a-f]{64}$/)) })
            .strict()
            .parse(await body(req, authorized));
          send(200, { missing: value.hashes.filter((hash) => !images.has(hash)) });
          return;
        }
        const image = url.pathname.match(/^\/v1\/images\/([^/]+)$/)?.[1];
        if (image && req.method === 'PUT') {
          await images.receive(req, image, authorized);
          send(200, { hash: image });
          return;
        }
        if (image && req.method === 'GET') {
          const bytes = validImageHash(image) ? images.read(image) : undefined;
          if (!bytes) {
            send(404, { error: 'This image is not on the relay.' });
            return;
          }
          res.writeHead(200, {
            'Content-Type': imageType(bytes) ?? 'application/octet-stream',
            'Content-Length': bytes.length,
            'Cache-Control': 'no-store',
            'X-Content-Type-Options': 'nosniff',
          });
          res.end(bytes);
          return;
        }
        if (url.pathname.startsWith('/v1/workflows/')) {
          if (
            await handleWorkflows({
              method: req.method ?? 'GET',
              path: url.pathname,
              body: () => body(req, authorized),
              store: workflows,
              actor: typeof actor === 'string' ? actor : '',
              desktop: bearer,
              send,
              written: (id, kind, value) => {
                if (kind !== 'run') return;
                const title = typeof value.title === 'string' ? value.title : 'Workflow';
                push.workflowAlerts(id, title, recentAlerts(value, now()));
              },
            })
          )
            return;
        }
        if (url.pathname === '/v1/heartbeat' && req.method === 'POST') {
          const value = presenceInput.parse(await body(req, authorized));
          if (
            !bearer &&
            (value.connections.length ||
              value.running.length ||
              value.accountUpdates?.length ||
              value.features?.length ||
              value.queues ||
              value.repositories ||
              value.subAgents ||
              value.monitoring?.length ||
              value.hangs)
          ) {
            send(403, { error: 'Browser devices cannot execute agent jobs.' });
            return;
          }
          if (value.environmentId !== actor) {
            send(403, { error: 'Environment identity mismatch.' });
            return;
          }
          if (
            value.accountUpdates?.some((update) => {
              const connection = state.workspace.fleet.connections.find(
                (c) => c.id === update.connectionId,
              );
              const account = state.workspace.fleet.accounts.find(
                (a) => a.id === connection?.accountId,
              );
              return (
                !connection ||
                account?.provider !== update.snapshot.provider ||
                executionHost(state.workspace.fleet, connection.environmentId) !== actor
              );
            })
          ) {
            send(403, { error: 'Account updates belong to another execution host.' });
            return;
          }
          peers.set(value.environmentId, { ...value, seenAt: now(), online: true });
          if (bearer) {
            monitors.hear(value.environmentId, value.monitoring, now(), value.start);
            push.monitorsHeard(value.environmentId);
            if (value.hangs) push.commandsHang(value.environmentId, value.hangs);
          }
          for (const job of jobs.values())
            if (job.target === actor && job.status === 'running' && value.running.includes(job.id))
              job.updated = now();
          send(
            200,
            [...peers.values()].map((p) => ({ ...p, online: now() - p.seenAt < 15_000 })),
          );
          return;
        }
        if (url.pathname === '/v1/jobs' && req.method === 'POST') {
          const value = jobInput.parse(await body(req, authorized));
          const messages = runMessages(value);
          if (messages) storeInlineMessages(messages, images);
          if (value.source !== actor) {
            send(403, { error: 'Source identity mismatch.' });
            return;
          }
          const existing = jobs.get(value.id);
          if (existing) {
            if (
              existing.source !== actor ||
              existing.target !== value.target ||
              existing.method !== value.method ||
              JSON.stringify(existing.args) !== JSON.stringify(value.args)
            ) {
              send(409, { error: 'Request id already belongs to another operation.' });
              return;
            }
            send(200, existing);
            return;
          }
          if (!peers.has(value.target) || now() - peers.get(value.target)!.seenAt >= 15_000) {
            send(409, {
              code: 'host_offline',
              error:
                'That environment is offline. Open Agent Studio there and connect it to the relay.',
            });
            return;
          }
          const job = {
            ...value,
            status: 'queued' as const,
            events: [],
            cancel: false,
            created: now(),
            updated: now(),
          };
          jobs.set(job.id, job);
          send(200, job);
          return;
        }
        if (url.pathname === '/v1/jobs' && req.method === 'GET') {
          if (!bearer) {
            send(403, { error: 'Browser devices cannot claim agent jobs.' });
            return;
          }
          // Claim once. Lost claims expire; retries never execute them again.
          const work = [...jobs.values()].filter(
            (j) => j.target === actor && j.status === 'queued',
          );
          for (const job of work) {
            job.status = 'running';
            job.updated = now();
          }
          send(
            200,
            references
              ? work
              : work.map((job) => {
                  const messages = runMessages(job);
                  if (!messages) return job;
                  const request = job.args.request as Record<string, unknown>;
                  return {
                    ...job,
                    args: {
                      ...job.args,
                      request: { ...request, messages: inlineMessages(messages, images) },
                    },
                  };
                }),
          );
          return;
        }
        const match = url.pathname.match(/^\/v1\/jobs\/([a-f0-9-]+)(\/cancel)?$/);
        if (match) {
          // Only the computer that does a request tells how it goes.
          const tells =
            req.method === 'PUT' && !match[2] && (jobs.get(match[1])?.target ?? actor) === actor;
          const update = tells ? jobUpdate.parse(await body(req, authorized)) : undefined;
          let job = jobs.get(match[1]);
          // Requests are in memory alone, so none is known after a start: the computer that does one
          // tells it anew, and whoever asked follows it, and can stop it, as before.
          if (!job && update?.request && bearer) {
            job = {
              ...jobInput.parse({ ...update.request, id: match[1], target: actor }),
              status: 'running',
              events: [],
              cancel: false,
              created: now(),
              updated: now(),
            };
            jobs.set(job.id, job);
          }
          if (!job) {
            send(404, {
              error: match[2]
                ? 'It can only be stopped on the computer that runs it.'
                : 'Request is no longer available. The relay may have restarted; check the executing device before retrying.',
            });
            return;
          }
          if (actor !== job.source && actor !== job.target && req.method !== 'GET' && !match[2]) {
            send(403, { error: 'Request belongs to another environment.' });
            return;
          }
          if (match[2] && req.method === 'POST') {
            job.cancel = true;
            if (job.status === 'queued') job.status = 'cancelled';
            push.jobUpdated(job);
            send(200, job);
            return;
          }
          if (req.method === 'GET') {
            send(200, job);
            // Only the requester reads a finished read, so its result leaves once sent.
            if (resultRead(job.method) && terminal(job.status) && actor === job.source)
              jobs.delete(job.id);
            return;
          }
          if (update && actor === job.target && (!terminal(job.status) || job.silent)) {
            const { request: _, ...how } = update;
            delete job.silent;
            delete job.error;
            Object.assign(job, { ...how, updated: now() });
            push.jobUpdated(job);
            send(200, job);
            return;
          }
        }
        send(404, { error: 'Unknown relay operation.' });
      } catch (e) {
        if (!authorized()) {
          send(401, { error: 'Workspace access was revoked. Pair this device again.' });
          return;
        }
        if (e instanceof ImageUploadError) {
          if (e.status === 413) res.setHeader('Connection', 'close');
          send(e.status, { error: e.message });
          return;
        }
        send(400, {
          error:
            e instanceof z.ZodError
              ? 'Invalid relay payload.'
              : e instanceof SyntaxError
                ? 'Invalid JSON.'
                : e instanceof Error
                  ? e.message
                  : 'Relay operation failed.',
        });
      }
    }
    return {
      workspace,
      sessions,
      push,
      workflows,
      expire,
      cutOlder,
      handle,
      active,
      retire: () => {
        retired = true;
      },
    };
  }
  function context(workspace: RelayWorkspace) {
    const previous = contexts.get(workspace.id);
    if (previous?.workspace.secret === workspace.secret) return previous;
    previous?.retire();
    const next = createContext(workspace);
    contexts.set(workspace.id, next);
    return next;
  }
  // Preserve owner data and fail startup on unreadable existing data.
  context(registry.owner);
  // Restore independent retry queues even before a user's browser reconnects.
  // A damaged user's files remain unavailable without preventing other users
  // from connecting; their next request reports the storage failure.
  for (const workspace of registry.list()) {
    try {
      context(workspace);
    } catch {
      /* Preserve unreadable private data. */
    }
  }
  const sessions = browserSessions(registry, (workspace) => context(workspace).sessions, now);
  // Webhook requests whose address named no webhook, by address, limited as pairing attempts are.
  const hookAttempts = new Map<string, { count: number; expires: number }>();
  const server = createServer(async (req, res) => {
    // Refusals before a workspace is known close their connection, so a request that will never
    // be read cannot hold one open by sending its body slowly.
    const send = (code: number, data: unknown) => {
      res.writeHead(code, {
        'Content-Type': 'application/json',
        'Cache-Control': 'no-store',
        Connection: 'close',
      });
      res.end(JSON.stringify(data));
    };
    try {
      if (req.url?.split('?')[0] === '/v1/browser-session') {
        await sessions.handle(req, res);
        return;
      }
      // A webhook trigger's request, made without signing in: the secret in
      // its address authorizes it, checked before its body is read.
      const hook = req.url?.split('?')[0].match(hookPath);
      if (hook) {
        if (req.method !== 'POST') {
          send(405, { error: 'A webhook takes POST requests.' });
          return;
        }
        for (const [id, value] of hookAttempts) if (value.expires <= now()) hookAttempts.delete(id);
        const address = req.socket.remoteAddress ?? 'unknown';
        const attempt = hookAttempts.get(address);
        if ((attempt?.count ?? 0) >= 10 || hookAttempts.size >= 10_000) {
          send(429, { error: 'Too many webhook requests. Try again in a minute.' });
          return;
        }
        const result = await startFromHook({
          stores: [...contexts.values()].filter((c) => c.active()).map((c) => c.workflows),
          workflowId: hook[1],
          nodeId: hook[2],
          secret: hook[3],
          // The body as sent, which a signature covers byte for byte.
          read: async () => {
            const chunks: Buffer[] = [];
            for await (const chunk of req) chunks.push(chunk as Buffer);
            return Buffer.concat(chunks);
          },
          headers: req.headers,
          now,
        });
        if (!result.ok) {
          if (result.code === 404)
            hookAttempts.set(address, {
              count: (attempt?.count ?? 0) + 1,
              expires: attempt?.expires ?? now() + 60_000,
            });
          send(result.code, { error: result.error });
          return;
        }
        res.writeHead(202, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store' });
        res.end(
          JSON.stringify({ runId: result.runId, ...(result.duplicate ? { duplicate: true } : {}) }),
        );
        return;
      }
      if (serveDownloads(req, res, downloadsDirectory) || servePublic(req, res, files)) return;
      // A supplied bearer must authenticate on its own; an invalid key never
      // borrows the browser cookie's authority. Conflicting credentials reject.
      const authorization = req.headers.authorization;
      const key = authorization?.startsWith('Bearer ') ? authorization.slice(7) : '';
      const bearerWorkspace = authorization === undefined ? undefined : registry.authenticate(key);
      if (authorization !== undefined && !bearerWorkspace) {
        send(401, { error: 'Relay pairing key rejected.' });
        return;
      }
      const browser = sessions.authenticated(req);
      if (bearerWorkspace && browser && bearerWorkspace.id !== browser.workspace.id) {
        send(403, { error: 'Conflicting workspace credentials.' });
        return;
      }
      const workspace = bearerWorkspace ?? browser?.workspace;
      if (!workspace) {
        send(401, { error: 'Relay pairing key rejected.' });
        return;
      }
      if (!sessions.matches(req, workspace, !!bearerWorkspace)) {
        send(409, {
          code: 'workspace_changed',
          error: 'This browser is now paired with a different workspace. Reload to continue.',
        });
        return;
      }
      const actor = req.headers['x-environment-id'];
      const browserActor = browser?.session.actor;
      if (!bearerWorkspace && actor !== browserActor) {
        send(403, { error: 'Device identity mismatch. Pair this device again.' });
        return;
      }
      if (!uuid.safeParse(actor).success) {
        send(400, { error: 'A valid environment identity is required.' });
        return;
      }
      // A link mark for a paired browser, whose window may load images from this origin
      // alone. It carries no workspace data: an origin goes out and its icon comes back.
      const mark = req.method === 'GET' && req.url?.split('?')[0].match(/^\/v1\/icon\/(.+)$/);
      if (mark) {
        let origin = null;
        try {
          origin = siteOrigin(decodeURIComponent(mark[1]));
        } catch {
          /* A malformed address is not a site. */
        }
        if (!origin) {
          send(400, { error: 'A site icon needs an http or https address.' });
          return;
        }
        res.writeHead(200, {
          'Content-Type': 'application/json',
          'Cache-Control': 'private, max-age=3600',
        });
        res.end(JSON.stringify({ icon: await icons.icon(origin) }));
        return;
      }
      await context(workspace).handle(
        req,
        res,
        !!bearerWorkspace,
        browserActor,
        browser?.sessions.identity(browser.id),
      );
    } catch {
      if (!res.headersSent)
        send(503, { error: 'Relay storage is unavailable. Please try again shortly.' });
      else res.end();
    }
  });
  let pushTimer: ReturnType<typeof setInterval>;
  const drain = () => {
    for (const [id, current] of contexts) {
      if (!current.active()) {
        current.retire();
        contexts.delete(id);
        continue;
      }
      current.expire();
      void current.cutOlder();
      void current.push.drain();
    }
  };
  server.on('listening', () => {
    drain();
    pushTimer = setInterval(drain, 10_000);
    pushTimer.unref();
  });
  server.on('close', () => {
    clearInterval(pushTimer);
    for (const current of contexts.values()) current.retire();
  });
  // Caddy keeps idle connections to the relay for two minutes, and Node closed its side of one
  // after five seconds by default, so a request sent on a connection the relay was closing failed
  // with a reset (a 502): about one in ten of the five-second notification heartbeats. Idle
  // connections now outlive the proxy's.
  server.keepAliveTimeout = 125_000;
  server.headersTimeout = 126_000;
  // A request takes as long as it needs: Node's five-minute limit on receiving one cut off a large
  // upload on a slow connection. Headers keep their limit, and requests refused before
  // authentication close their connection instead of reading on.
  server.requestTimeout = 0;
  return server;
}
