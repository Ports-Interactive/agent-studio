import { SvelteMap } from 'svelte/reactivity';
import {
  workflowStore,
  type LeaseResult,
  type ListResult,
  type PutResult,
  type ReadResult,
  type WorkflowStore,
} from './workflow-store';
import {
  answerWorkflowCall,
  appRunsWorkflows,
  appWorkflowStore,
  desktop,
  pendingWorkflowCalls,
  relayWorkflowRevision,
  watchAppWorkflows,
  watchRelayWorkflows,
  watchWorkflowCalls,
  workflowFiles,
  workflowRelay,
  type AppWorkflows,
  type WorkflowCall,
} from './transport';
import {
  RunDriver,
  commandWaitText,
  iso,
  staticRun,
  type CommandOutcome,
  type WorkflowHost,
} from './workflow-engine';
import {
  missionCall,
  missionTools,
  newMission,
  tickMission,
  type MissionTool,
} from './workflow-mission';
import {
  generalCall,
  generalTools,
  runStatus,
  statusWait,
  type GeneralTool,
  type RunControl,
  type StoreAccess,
} from './workflow-tools';
import {
  backgroundRun,
  mayContinue,
  nodeConfig,
  ownedChats,
  readDefinition,
  readRun,
  runActive,
  runCaller,
  runOwnsChat,
  startsByItself,
  triggerLabels,
  triggerOf,
  type Actor,
  type EventInput,
  type Lease,
  type RunAlert,
  type RunCommand,
  type RunDriverChoice,
  type RunNote,
  type TriggerKind,
  type WorkflowDefinition,
  type WorkflowDoc,
  type WorkflowEvent,
  type WorkflowRun,
  type WorkflowSummary,
} from './workflow-model';
import { latestSlot, slotRunId } from './workflow-schedule';
import { mergeDefinition } from './workflow-merge';
import { TriggerWatch, eventRunId } from './workflow-triggers';
import {
  TriggerMemory,
  overlapVerdict,
  stillGoing,
  trackOf,
  watchChanges,
  watchItems,
  watchSignature,
  type QueuedEvent,
} from './workflow-watch';
import { workflowRoles, type WorkflowChats } from './app-sends';
import type { Schedule } from './workflow-model';
import { isChatTool } from './chat-tools';
import { deviceStorage } from './device-storage';
import type { QuestionAnswer } from './questions';

/**
 * The page's side of workflows (docs/WORKFLOWS.md): which store it uses (this computer's own,
 * or the relay's once it has one), the summaries lists show, the documents views open, and on a
 * desktop whose app does not run them itself the supervisor that claims, drives and hands over
 * runs and answers the workflow tools of the replies this computer runs. Where the app runs them
 * (src-tauri/core/src/workflows/supervisor.rs, ticket 7 of docs/RUST-MIGRATION.md), the page reads
 * and writes the store the app chose through it and shows what it tells: change both together.
 */

type Backend = {
  kind: 'local' | 'relay' | 'app';
  list(since: number): Promise<ListResult>;
  read(ids: string[], events?: Record<string, number>): Promise<ReadResult>;
  put(input: {
    id: string;
    kind: WorkflowDoc['kind'];
    expected: number | null;
    body: unknown;
    events?: EventInput[];
  }): Promise<PutResult>;
  remove(id: string, expected: number): Promise<PutResult>;
  lease(id: string, holder: string, ttlMs: number, release?: boolean): Promise<LeaseResult>;
};

function localBackend(store: WorkflowStore): Backend {
  return {
    kind: 'local',
    list: (since) => store.list(since),
    read: (ids, events) => store.read(ids, events),
    put: (input) => store.put({ ...input, body: input.body as Record<string, unknown> }),
    remove: (id, expected) => store.remove(id, expected),
    lease: (id, holder, ttl, release) => store.lease(id, holder, ttl, release),
  };
}
/** The store this computer's app chose, which only the app writes to. */
function appBackend(): Backend {
  return {
    kind: 'app',
    list: (since) => appWorkflowStore<ListResult>({ op: 'list', since }),
    read: (ids, events = {}) => appWorkflowStore<ReadResult>({ op: 'read', ids, events }),
    put: ({ id, kind, expected, body, events }) =>
      appWorkflowStore<PutResult>({ op: 'put', id, kind, expected, body, events: events ?? [] }),
    remove: (id, expected) => appWorkflowStore<PutResult>({ op: 'remove', id, expected }),
    lease: () => Promise.reject(new Error('The app drives the runs.')),
  };
}
function relayBackend(): Backend {
  const call = async (method: 'POST' | 'PUT', path: string, body: unknown, conflict = false) => {
    const response = await workflowRelay(method, path, body);
    if (response.status === 200 || (conflict && response.status === 409)) return response.body;
    throw new Error(response.body?.error ?? `The workflow store answered ${response.status}.`);
  };
  return {
    kind: 'relay',
    list: (since) => call('POST', 'list', { since }),
    read: (ids, events = {}) => call('POST', 'read', { ids, events }),
    put: ({ id, ...input }) => call('PUT', id, { events: [], ...input }, true),
    remove: (id, expected) => call('POST', `${id}/delete`, { expected }, true),
    lease: (id, holder, ttlMs, release) =>
      call('POST', `${id}/lease`, { holder, ttlMs, ...(release ? { release } : {}) }),
  };
}

/**
 * A workflow_status call that waits for its run to end (`statusWait`), held until it has. A
 * reloaded page takes it up again from the calls the app still holds.
 */
type RunWait = {
  call: WorkflowCall;
  runId: string;
  /** When the store was first found without its run, which a store still being chosen explains. */
  missing?: number;
  /** Its run was found once, so one missing later was deleted. */
  seen?: boolean;
  busy?: boolean;
};
/** How long a waited run may be missing before the wait says so. */
const MISSING_MS = 60_000;
/**
 * How long an agent's pause, resume or stop of a run waits for its driver to take it before the
 * answer says it has not yet, and how often it looks: a driver here takes it at its next tick, one
 * elsewhere once its next look at the store shows the change.
 */
const CONTROL_WAIT_MS = 20_000;
const CONTROL_LOOK_MS = 1_000;

/** How long a lease lasts, and how often its driver renews it. */
const LEASE_MS = 60_000;
const RENEW_MS = 15_000;
const TICK_MS = 2_000;
const alertReceipts = 'agent-studio.workflow-alerts';

export type WorkflowOptions = {
  /** The page's capabilities; absent until the page has loaded what workflows need. */
  host: () => WorkflowHost | undefined;
  /** The Viewer follows workflows but never drives them. */
  drives: boolean;
  /** Shows an alert a run raised, once per device. */
  alert?: (summary: WorkflowSummary, alert: RunAlert) => void;
  /** Answers the calls by which chats' agents start other chats (src/lib/chat-calls.ts). */
  chatCall?: (call: WorkflowCall) => Promise<void>;
  /**
   * The chats agents started whose starters have yet to hear from them, as the app that follows
   * them tells, where it runs the workflows itself.
   */
  unheard?: (chats: Record<string, string>) => void;
  /**
   * The chats at work for the chat whose agent started them, whose replies no Chat trigger takes
   * for ones of yours, as it leaves the chats of workflows out unless told otherwise.
   */
  startedChats?: () => Iterable<string>;
  /**
   * The chats a workflow started, known by their first message, which it sent: the workflows'
   * until the store has listed its runs (`settled`).
   */
  workflowStarted?: () => ReadonlySet<string>;
  /**
   * Whether this computer's relay connection is still being made, while its own store stands in
   * for the relay's, where the page runs the workflows itself.
   */
  relayPending?: () => boolean;
};

export type OpenDoc = {
  doc: WorkflowDoc;
  events: WorkflowEvent[];
  seq: number;
};

/** A Watch trigger's last look on this computer, or the one it takes now. */
export type WatchStatus = {
  looking: boolean;
  checkedAt?: string;
  items?: number;
  error?: string;
  /** What the look waits for at its computer's reservations gate before it starts, while it does. */
  waiting?: string;
};

export class WorkflowClient {
  mode = $state<'loading' | 'local' | 'relay' | 'unavailable'>('loading');
  error = $state('');
  readonly summaries = new SvelteMap<string, WorkflowSummary>();
  leases = $state<Record<string, Lease>>({});
  readonly docs = new SvelteMap<string, OpenDoc>();
  /** Chats of runs this page drives that the store has not listed yet. */
  private ownChats = $state<string[]>([]);
  private backend: Backend | undefined;
  private local: WorkflowStore | undefined;
  private revision = 0;
  private offset = 0;
  private drivers = new Map<string, { driver: RunDriver; renewedAt: number; busy: boolean }>();
  private known = new Map<string, { revision: number; run: WorkflowRun }>();
  private watched = new Map<string, number>();
  /** The history entries of each run driven here that its view has read. */
  private read = new Map<string, number>();
  private timers: ReturnType<typeof setInterval>[] = [];
  private stops: (() => void)[] = [];
  private refreshing: Promise<void> | undefined;
  private again = false;
  private supervising = false;
  private firstPass: Promise<void>;
  private settleFirst = () => {};
  /** The calls waiting for their run to end, by call id. */
  private waits = new Map<string, RunWait>();
  private fired = new Map<string, number>();
  /** What this computer keeps of its triggers: what Watch triggers saw, runs, waiting events. */
  private memory: TriggerMemory | undefined;
  /** The Watch triggers looking now, by `<workflow>:<trigger step>`. */
  private looking = new Map<string, Promise<void>>();
  private definitions = new Map<string, { body: WorkflowDefinition; revision: number }>();
  /** Why this computer cannot keep what its triggers saw, or ''. */
  memoryError = $state('');
  /** Each Watch trigger's last look on this computer, by `<workflow>:<trigger step>`. */
  watches = $state<Record<string, WatchStatus>>({});
  /** Whether this computer's app runs the workflows, and what it drives then. */
  private onApp = false;
  /** The chats this page kept out of the lists itself, beside those the app names. */
  private mine: string[] = [];
  private appRuns = $state<Pick<AppWorkflows, 'driving' | 'running' | 'missions'>>({
    driving: [],
    running: 0,
    missions: {},
  });
  /** Whether the store in use listed its documents since it was chosen. */
  private listed = $state(false);
  /** Whether the app reads this computer's store only while the relay it pairs with is silent. */
  private standIn = $state(false);
  /** What the stores used before named, kept until the one in use has listed (`settled`). */
  private previous = $state.raw<ReadonlyMap<string, WorkflowSummary>>(new Map());

  constructor(private options: WorkflowOptions) {
    this.firstPass = new Promise((resolve) => (this.settleFirst = resolve));
  }

  /**
   * Whether the store's runs name every chat of the workflows: it listed its documents since it
   * was chosen, and it is the workspace's own, not this computer's standing in while the relay it
   * is paired with has yet to answer. Until then a page that started or loaded again, or chose
   * another store, keeps with the workflows what the stores before named and the chats a workflow
   * started (requested 2026-12-21, after a window that loaded again listed a run's 17 chats as
   * yours while it waited for the relay).
   */
  get settled(): boolean {
    if (!this.listed) return false;
    if (this.onApp) return !this.standIn;
    return !(this.mode === 'local' && this.options.relayPending?.());
  }
  /**
   * The summaries that name the workflows' chats: the store's, and the earlier stores' until it
   * settled.
   */
  private named(): Iterable<WorkflowSummary> {
    if (this.settled || !this.previous.size) return this.summaries.values();
    return [
      ...this.summaries.values(),
      ...[...this.previous.values()].filter((summary) => !this.summaries.has(summary.id)),
    ];
  }
  /** Whether a chat is one a workflow started while the store has yet to settle. */
  private unsettledStart(conversationId: string) {
    return !this.settled && !!this.options.workflowStarted?.().has(conversationId);
  }
  /**
   * Chats the chat lists and their counts leave out: workflows' assistants and every chat a run
   * started, so those lists hold only the chats you started (requested 2026-12-01).
   */
  get chats(): Set<string> {
    const chats = new Set(this.ownChats);
    for (const summary of this.named()) for (const id of ownedChats(summary)) chats.add(id);
    if (!this.settled) for (const id of this.options.workflowStarted?.() ?? []) chats.add(id);
    return chats;
  }
  /**
   * Chats that belong to a run: they raise no alerts of their own, since the run alerts for
   * what matters (docs/WORKFLOWS.md).
   */
  get isolated(): Set<string> {
    const chats = new Set(this.ownChats);
    for (const summary of this.named())
      if (summary.kind === 'run') for (const id of ownedChats(summary)) chats.add(id);
    if (!this.settled) for (const id of this.options.workflowStarted?.() ?? []) chats.add(id);
    return chats;
  }
  /**
   * Whether a run works in the background for the chat or run that started it (`backgroundRun`).
   * A store older than 2026-12-01 leaves that out of its summaries: a run this page drives or
   * follows answers from its own copy, and any other by whether another run started it.
   */
  background(summary: WorkflowSummary): boolean {
    if (summary.kind !== 'run') return false;
    if (summary.background !== undefined) return summary.background;
    const run = this.knownRun(summary.id);
    return run ? backgroundRun(run) : !!summary.parent;
  }
  /**
   * The chat whose agent started a run (`runCaller`). A store older than 2026-12-20 leaves that
   * out of its summaries: a run this page drives or follows answers from its own copy.
   */
  caller(summary: WorkflowSummary): string | undefined {
    if (summary.kind !== 'run') return undefined;
    if (summary.caller) return summary.caller;
    const run = this.knownRun(summary.id);
    return run ? runCaller(run) : undefined;
  }
  /**
   * The chats workflows work in, for this computer's app, which goes on with the others by itself
   * (src-tauri/core/src/sends/watch.rs): those of `chats`, the dynamic workflow each orchestrator's
   * chat drives here, and the static workflows' assistants.
   */
  roles(): WorkflowChats {
    const driven = [...this.drivers].map(([id, { driver }]) => ({
      id,
      sessions: driver.run.sessions,
    }));
    return workflowRoles(this.chats, this.summaries.values(), driven);
  }
  /** Keeps a chat a run is starting out of the chat lists before its run is written. */
  own(conversationId: string) {
    if (!this.mine.includes(conversationId)) this.mine.push(conversationId);
    if (!this.ownChats.includes(conversationId)) this.ownChats = [...this.ownChats, conversationId];
  }
  /** The run a chat belongs to, or writes to, for the banner above it. */
  runOf(conversationId: string): WorkflowSummary | undefined {
    for (const summary of this.summaries.values())
      if (
        summary.kind === 'run' &&
        (summary.conversations.includes(conversationId) || summary.listed.includes(conversationId))
      )
        return summary;
    return undefined;
  }
  /**
   * Whether a chat is the workflow's to drive: every chat a run started, read but never written
   * in, except the chat you talk to a dynamic workflow you started in, its orchestrator's.
   */
  readOnly(conversationId: string): boolean {
    const yours = (mode?: string, parent?: unknown, chat?: string) =>
      mode === 'dynamic' && !parent && chat === conversationId;
    for (const summary of this.named())
      if (summary.kind === 'run' && ownedChats(summary).includes(conversationId))
        return !yours(summary.mode, summary.parent, summary.chat);
    if (!this.ownChats.includes(conversationId)) return this.unsettledStart(conversationId);
    // A chat a run driven here started a moment ago, before the store lists it: the app names
    // only its agents' chats.
    if (this.onApp) return true;
    for (const { driver } of this.drivers.values()) {
      const run = driver.run;
      if (!run.agents.some((a) => a.conversationId === conversationId && runOwnsChat(run, a)))
        continue;
      const session = run.sessions.filter((s) => !s.endedAt).at(-1) ?? run.sessions.at(-1);
      return !yours(run.mode, run.parent, session?.conversationId);
    }
    return false;
  }
  get now() {
    return Date.now() + this.offset;
  }
  driving(id: string) {
    return this.onApp ? this.appRuns.driving.includes(id) : this.drivers.has(id);
  }
  /** The runs this computer drives that go on by themselves, paused ones aside. */
  drivenRuns() {
    if (this.onApp) return this.appRuns.running;
    let count = 0;
    for (const { driver } of this.drivers.values()) if (driver.run.status === 'running') count++;
    return count;
  }

  start() {
    if (this.options.drives && appRunsWorkflows()) return this.startOnApp();
    void this.chooseMode();
    this.stops.push(
      watchRelayWorkflows(() => {
        void this.chooseMode().then(() => this.refresh());
      }),
    );
    this.timers.push(
      setInterval(() => void this.refresh(), 10_000),
      ...(this.options.drives && desktop()
        ? [setInterval(() => void this.supervise(), TICK_MS)]
        : []),
    );
    if (this.options.drives && desktop()) {
      this.memory ??= new TriggerMemory(workflowFiles, (error) => {
        this.memoryError = error ? `Triggers cannot keep what they saw on this computer: ${error}` : '';
      });
      void watchWorkflowCalls((call) => void this.answer(call)).then((stop) =>
        this.stops.push(stop),
      );
      void this.firstPass.then(async () => {
        for (const call of await pendingWorkflowCalls().catch(() => [])) void this.answer(call);
      });
    } else this.settleFirst();
  }
  /** Shows the workflows this computer's app runs, reading and writing their store through it. */
  private startOnApp() {
    this.onApp = true;
    this.backend = appBackend();
    this.timers.push(setInterval(() => void this.refresh(), 10_000));
    void watchAppWorkflows((state) => this.heard(state)).then((stop) => {
      if (this.onApp) this.stops.push(stop);
      else stop();
    });
    this.settleFirst();
  }
  /** What the app tells of the workflows it runs. */
  private heard(state: AppWorkflows) {
    if (state.mode !== this.mode) {
      // Its runs go on from the other store.
      this.leaveStore();
      this.summaries.clear();
      this.docs.clear();
      this.leases = {};
      this.revision = 0;
      this.mode = state.mode;
    }
    this.standIn = state.standIn;
    this.error = state.error;
    this.memoryError = state.memoryError;
    if (JSON.stringify(state.watches) !== JSON.stringify(this.watches)) this.watches = state.watches;
    this.appRuns = { driving: state.driving, running: state.running, missions: state.missions };
    const own = [...new Set([...state.own, ...this.mine])];
    if (own.join() !== this.ownChats.join()) this.ownChats = own;
    this.options.unheard?.(state.unheard);
    if (state.mode !== 'loading' && (state.revision !== this.revision || !this.listed))
      void this.refresh();
  }
  stop() {
    this.onApp = false;
    for (const timer of this.timers.splice(0)) clearInterval(timer);
    for (const stop of this.stops.splice(0)) stop();
    for (const [id] of this.drivers)
      void this.backend?.lease(id, this.self(), LEASE_MS, true).catch(() => {});
    this.drivers.clear();
  }
  private self() {
    return this.options.host()?.self().environmentId ?? '';
  }

  /** Uses the relay's store once it has one, this computer's own otherwise. */
  private async chooseMode() {
    const relay = relayWorkflowRevision() !== undefined;
    const next = relay ? 'relay' : desktop() ? 'local' : 'unavailable';
    if (next === this.mode && this.backend) return;
    const previous = this.backend;
    if (next === 'local') {
      this.local ??= workflowStore(workflowFiles);
      this.backend = localBackend(this.local);
    } else this.backend = next === 'relay' ? relayBackend() : undefined;
    // Runs driven against the other store go on from this one.
    for (const [id] of this.drivers) this.drivers.delete(id);
    this.leaveStore();
    this.summaries.clear();
    this.docs.clear();
    this.leases = {};
    this.revision = 0;
    this.mode = next;
    if (next === 'relay' && previous?.kind !== 'relay' && desktop()) await this.moveUp();
    await this.refresh();
  }
  /**
   * Keeps what the store left behind names, with what the stores before it named unless it had
   * settled, until the next one has listed its documents.
   */
  private leaveStore() {
    const kept = new Map(this.settled ? [] : this.previous);
    for (const [id, summary] of this.summaries) kept.set(id, summary);
    this.previous = kept;
    this.listed = false;
  }
  /** Moves this computer's own workflows to the relay's store, once it has one. */
  private async moveUp() {
    try {
      this.local ??= workflowStore(workflowFiles);
      const local = await this.local.list(0);
      if (!local.docs.length) return;
      const relay = await this.backend!.list(0);
      const there = new Set(relay.docs.map((d) => d.id));
      for (const summary of local.docs) {
        const read = await this.local.read([summary.id], { [summary.id]: 0 });
        const doc = read.docs[0];
        if (!doc) continue;
        if (!there.has(summary.id))
          await this.backend!.put({
            id: doc.id,
            kind: doc.kind,
            expected: null,
            body: doc.body,
            events: (read.events[doc.id] ?? []).map(({ seq, ...event }) => event),
          });
        // The relay holds it from now on; a copy kept here would bring it back once deleted there.
        await this.local.remove(doc.id, doc.revision);
      }
    } catch (error) {
      this.error = `Workflows of this computer could not move to the relay: ${String(error).replace(/^Error: /, '')}`;
    }
  }

  /** Takes in what changed in the store since the last look. */
  refresh(): Promise<void> {
    if (this.refreshing) {
      this.again = true;
      return this.refreshing;
    }
    this.refreshing = (async () => {
      do {
        this.again = false;
        await this.refreshOnce();
      } while (this.again);
    })().finally(() => (this.refreshing = undefined));
    return this.refreshing;
  }
  private async refreshOnce() {
    const backend = this.backend;
    // The app has yet to choose its store.
    if (!backend || (this.onApp && this.mode === 'loading')) return;
    let list: ListResult & { store?: string };
    try {
      list = await backend.list(this.revision);
    } catch (error) {
      this.error = String(error).replace(/^Error: /, '');
      return;
    }
    if (backend !== this.backend) return;
    // The app chose another store meanwhile, which it tells next.
    if (this.onApp && list.store !== this.mode) return;
    this.error = '';
    this.offset = list.now - Date.now();
    const alerts: [WorkflowSummary, RunAlert][] = [];
    for (const summary of list.docs) {
      for (const alert of summary.alerts) alerts.push([summary, alert]);
      this.summaries.set(summary.id, summary);
    }
    for (const id of list.removed) {
      this.summaries.delete(id);
      this.docs.delete(id);
    }
    this.leases = list.leases;
    this.revision = list.revision;
    this.listed = true;
    if (this.settled && this.previous.size) this.previous = new Map();
    if (alerts.length) this.alertOnce(alerts);
    if (this.waits.size) void this.checkWaits();
    // Open documents and runs driven elsewhere that moved.
    const stale = [...this.watched.keys()].filter((id) => {
      const summary = this.summaries.get(id);
      const open = this.docs.get(id);
      return summary && (!open || open.doc.revision < summary.revision);
    });
    if (stale.length) await this.load(stale);
  }
  private alertOnce(alerts: [WorkflowSummary, RunAlert][]) {
    if (!this.options.alert) return;
    let seen: string[] = [];
    try {
      seen = JSON.parse(deviceStorage()?.getItem(alertReceipts) ?? '[]');
    } catch {
      seen = [];
    }
    const now = this.now;
    let changed = false;
    for (const [summary, alert] of alerts) {
      if (seen.includes(alert.id)) continue;
      seen.push(alert.id);
      changed = true;
      const at = Date.parse(alert.at);
      if (Number.isFinite(at) && at > now - 600_000) this.options.alert(summary, alert);
    }
    if (changed) deviceStorage()?.setItem(alertReceipts, JSON.stringify(seen.slice(-500)));
  }

  /** Follows a document while a view shows it. */
  watch(id: string) {
    this.watched.set(id, (this.watched.get(id) ?? 0) + 1);
    if (!this.docs.has(id)) void this.load([id]);
    return () => {
      const count = (this.watched.get(id) ?? 1) - 1;
      if (count > 0) this.watched.set(id, count);
      else {
        this.watched.delete(id);
        if (!this.drivers.has(id)) this.docs.delete(id);
      }
    };
  }
  private async load(ids: string[]) {
    const backend = this.backend;
    if (!backend || (this.onApp && this.mode === 'loading')) return;
    const after = Object.fromEntries(ids.map((id) => [id, this.docs.get(id)?.seq ?? 0]));
    let read: ReadResult;
    try {
      read = await backend.read(ids, after);
    } catch (error) {
      this.error = String(error).replace(/^Error: /, '');
      return;
    }
    if (backend !== this.backend) return;
    for (const doc of read.docs) {
      // Reads may overlap: each entry is taken once, and a copy a driver here published since
      // is not replaced by an older one.
      const open = this.docs.get(doc.id);
      const known = open?.seq ?? 0;
      const fresh = (read.events[doc.id] ?? []).filter((event) => event.seq > known);
      const events = [...(open?.events ?? []), ...fresh];
      const kept = open && open.doc.revision > doc.revision ? open.doc : doc;
      this.docs.set(doc.id, { doc: kept, events, seq: Math.max(known, doc.seq) });
    }
  }
  /** A document's current copy: the driver's own for a run this page drives. */
  doc(id: string): OpenDoc | undefined {
    return this.docs.get(id);
  }

  // ---- Writes ---------------------------------------------------------------------------------

  private async put(
    id: string,
    kind: WorkflowDoc['kind'],
    expected: number | null,
    body: unknown,
    events?: EventInput[],
  ) {
    if (!this.backend) throw new Error('Workflows need the relay to be updated.');
    const result = await this.backend.put({
      id,
      kind,
      expected,
      body,
      ...(events ? { events } : {}),
    });
    void this.refresh();
    return result;
  }
  readonly access: StoreAccess = {
    summaries: () => [...this.summaries.values()],
    read: async (id, events) => {
      if (!this.backend) return undefined;
      const read = await this.backend.read([id], events === undefined ? {} : { [id]: events });
      const doc = read.docs[0];
      return doc
        ? { body: doc.body, revision: doc.revision, kind: doc.kind, events: read.events[id] ?? [] }
        : undefined;
    },
    put: (id, kind, expected, body) => this.put(id, kind, expected, body),
    command: (id, kind) => this.control(id, kind),
  };

  async saveDefinition(
    id: string,
    expected: number | null,
    body: WorkflowDefinition,
  ): Promise<PutResult> {
    const result = await this.put(id, 'definition', expected, body);
    if (result.ok) await this.load([id]);
    return result;
  }
  async remove(id: string) {
    const summary = this.summaries.get(id);
    if (!summary || !this.backend) return;
    const result = await this.backend.remove(id, summary.revision);
    if (!result.ok) throw new Error('It changed meanwhile. Try again.');
    this.docs.delete(id);
    this.summaries.delete(id);
    void this.refresh();
  }
  /** Creates a run and, on a desktop it prefers, drives it at once. */
  async createRun(id: string, run: WorkflowRun) {
    const result = await this.put(id, 'run', null, run, [{ kind: 'started', text: 'Started' }]);
    if (!result.ok) throw new Error('A run with this id exists already.');
    void this.supervise();
  }
  /** Starts a run of a workflow at a trigger: its first manual one unless `trigger` names one. */
  async startRun(
    definitionId: string,
    inputs: Record<string, string>,
    driver: string | RunDriverChoice,
    actor: Actor,
    trigger?: string,
  ) {
    const read = await this.access.read(definitionId);
    const definition = read ? readDefinition(read.body) : undefined;
    if (!read || !definition) throw new Error('This workflow is no longer saved.');
    const id = crypto.randomUUID();
    await this.createRun(
      id,
      staticRun(
        definitionId,
        definition,
        read.revision,
        inputs,
        typeof driver === 'string'
          ? {
              preferred: driver,
              elsewhere: definition.elsewhere,
              ...(definition.continueOn ? { continueOn: definition.continueOn } : {}),
            }
          : driver,
        actor,
        Date.now(),
        trigger ? { nodeId: trigger, kind: 'manual' } : undefined,
      ),
    );
    return id;
  }
  /**
   * Starts a dynamic workflow. One started from a chat is driven here at once, so the tools of
   * the reply about to start in that chat already answer.
   */
  async startMission(spec: Omit<Parameters<typeof newMission>[0], 'now'>) {
    const id = crypto.randomUUID();
    await this.createRun(id, newMission({ ...spec, now: Date.now() }));
    if (spec.chat && spec.driver.preferred === this.self()) {
      await this.refresh();
      await this.supervise();
    }
    return id;
  }
  /**
   * Saves your edits of a workflow made over `base`, its body at `revision`. When the agent or
   * another device saved meanwhile, your changes are merged over theirs and saved again.
   */
  async saveDraft(
    id: string,
    revision: number,
    base: WorkflowDefinition,
    mine: WorkflowDefinition,
  ): Promise<{ revision: number; body: WorkflowDefinition }> {
    let expected = revision;
    let body = mine;
    for (let attempt = 0; attempt < 8; attempt++) {
      const result = await this.put(id, 'definition', expected, body);
      if (result.ok) {
        await this.load([id]);
        return { revision: result.doc.revision, body };
      }
      const theirs = result.current ? readDefinition(result.current.body) : undefined;
      if (!result.current || !theirs) throw new Error('This workflow is no longer saved.');
      body = mergeDefinition(base, mine, theirs);
      expected = result.current.revision;
    }
    throw new Error('The workflow kept changing. Try again.');
  }
  /** Changes a saved workflow, retrying over newer copies. */
  async changeDefinition(id: string, change: (definition: WorkflowDefinition) => void) {
    for (let attempt = 0; attempt < 8; attempt++) {
      const read = await this.access.read(id);
      const current = read ? readDefinition(read.body) : undefined;
      if (!read || !current) throw new Error('This workflow is no longer saved.');
      change(current);
      current.updatedAt = new Date(this.now).toISOString();
      const result = await this.put(id, 'definition', read.revision, current);
      if (result.ok) {
        await this.load([id]);
        return;
      }
    }
    throw new Error('The workflow kept changing. Try again.');
  }
  /**
   * The workflow whose chat this is: a static workflow's assistant, or the orchestrator of a
   * dynamic workflow you started.
   */
  workflowOf(conversationId: string): WorkflowSummary | undefined {
    for (const summary of this.summaries.values())
      if (summary.chat === conversationId && !summary.parent) return summary;
    return undefined;
  }
  /** Changes a run as the user asks: through its driver when this page drives it. */
  private async changeRun(id: string, change: (run: WorkflowRun) => void) {
    const own = this.drivers.get(id);
    if (own) {
      change(own.driver.run);
      own.driver.change();
      await own.driver.flush();
      this.publish(own.driver);
      void this.supervise();
      return;
    }
    for (let attempt = 0; attempt < 8; attempt++) {
      const read = await this.access.read(id);
      const base = read ? readRun(read.body) : undefined;
      if (!read || !base) throw new Error('This run is no longer saved.');
      const mine = structuredClone(base);
      change(mine);
      mine.updatedAt = new Date(this.now).toISOString();
      const result = await this.put(id, 'run', read.revision, mine);
      // Someone else wrote first: the change applies again over their copy.
      if (result.ok) {
        await this.load([id]);
        return;
      }
    }
    throw new Error('The run kept changing. Try again.');
  }
  command(
    id: string,
    kind: RunCommand['kind'],
    activationId?: string,
    driver?: RunDriverChoice,
  ) {
    return this.changeRun(id, (run) =>
      this.addCommand(run, crypto.randomUUID(), kind, activationId, driver),
    );
  }
  private addCommand(
    run: WorkflowRun,
    commandId: string,
    kind: RunCommand['kind'],
    activationId?: string,
    driver?: RunDriverChoice,
  ) {
    run.commands.push({
      id: commandId,
      kind,
      ...(activationId ? { activationId } : {}),
      ...(driver ? { driver } : {}),
      at: new Date(this.now).toISOString(),
      by: this.self(),
    });
    // The driver takes the command; a pause shows at once.
    if (kind === 'pause' && run.status === 'running') run.status = 'paused';
  }
  /**
   * A pause, resume or stop an agent's workflow_control sends a run, as its buttons do, waiting a
   * little for its driver to take it so that the answer says what came of it: the run as its
   * driver left it, or nothing while it has not taken it, as when the computer driving it is away
   * (it takes it once back, or the computer that takes the run over does).
   */
  private async control(id: string, kind: RunControl): Promise<WorkflowRun | undefined> {
    const commandId = crypto.randomUUID();
    await this.changeRun(id, (run) => this.addCommand(run, commandId, kind));
    const until = Date.now() + CONTROL_WAIT_MS;
    for (;;) {
      const own = this.drivers.get(id)?.driver.run;
      const read = own ? undefined : await this.access.read(id).catch(() => undefined);
      const run = own ?? (read?.kind === 'run' ? readRun(read.body) : undefined);
      if (run?.handled.includes(commandId)) return run;
      if (Date.now() >= until) return undefined;
      this.nudge();
      await new Promise((resolve) => setTimeout(resolve, CONTROL_LOOK_MS));
    }
  }
  answerQuestion(id: string, answer: QuestionAnswer) {
    return this.changeRun(id, (run) => {
      const question = run.questions.find((q) => q.id === answer.requestId);
      if (!question || question.status !== 'pending')
        throw new Error('This question is no longer open.');
      Object.assign(question, {
        status: 'answered',
        revision: question.revision + 1,
        answers: answer.answers,
        skipped: answer.skipped,
        answeredAt: new Date(this.now).toISOString(),
        answeredBy: this.self(),
      });
    });
  }
  writeNote(
    id: string,
    note: Pick<RunNote, 'title' | 'text'> & { id?: string; deleted?: boolean },
  ) {
    return this.changeRun(id, (run) => {
      const existing = note.id ? run.notes.find((n) => n.id === note.id) : undefined;
      const at = new Date(this.now).toISOString();
      if (existing)
        Object.assign(existing, {
          title: note.title,
          text: note.text,
          deleted: note.deleted,
          revision: existing.revision + 1,
          updatedAt: at,
          author: 'user',
        });
      else
        run.notes.push({
          id: crypto.randomUUID().slice(0, 8),
          revision: 1,
          title: note.title,
          text: note.text,
          author: 'user',
          updatedAt: at,
        });
      if (run.mode === 'dynamic')
        run.inbox.push({
          id: crypto.randomUUID(),
          at,
          kind: 'note',
          text: `The user ${existing ? (note.deleted ? 'deleted' : 'changed') : 'wrote'} the note "${note.title || 'Untitled'}".`,
        });
    });
  }

  // ---- Driving --------------------------------------------------------------------------------

  /** A run driver's progress, for views showing the run before the store has it back. */
  private publish(driver: RunDriver) {
    const open = this.docs.get(driver.id);
    const doc: WorkflowDoc = {
      id: driver.id,
      kind: 'run',
      revision: driver.revision,
      updatedAt: driver.run.updatedAt,
      body: structuredClone(driver.run) as unknown as Record<string, unknown>,
    };
    if (this.watched.has(driver.id) || open) {
      this.docs.set(driver.id, { doc, events: open?.events ?? [], seq: open?.seq ?? 0 });
      // The history it wrote since, read back for the view showing its run.
      if (this.read.get(driver.id) !== driver.written) {
        this.read.set(driver.id, driver.written);
        void this.load([driver.id]);
      }
    }
    const own = new Set(this.ownChats);
    let added = false;
    for (const agent of driver.run.agents)
      if (runOwnsChat(driver.run, agent) && !own.has(agent.conversationId)) {
        own.add(agent.conversationId);
        added = true;
      }
    if (added) this.ownChats = [...own];
  }
  /** Runs a tick of every run this page drives soon, as after a reply ended. */
  nudge() {
    // The app looks as each reply ends.
    if (this.nudging || this.onApp) return;
    this.nudging = setTimeout(() => {
      this.nudging = undefined;
      void this.supervise();
    }, 150);
  }
  private nudging: ReturnType<typeof setTimeout> | undefined;

  private eligible(summary: WorkflowSummary, now: number) {
    const me = this.self();
    const lease = this.leases[summary.id];
    if (lease && lease.expiresAt > now && lease.holder !== me) return false;
    if (lease?.holder === me) return true;
    if (summary.preferred === me || !summary.preferred) return true;
    if (!mayContinue({ elsewhere: summary.elsewhere, continueOn: summary.continueOn }, me))
      return false;
    const host = this.options.host();
    const since = now - (lease?.expiresAt ?? Date.parse(summary.updatedAt));
    // The computer a run prefers drives it while it is online, unless it leaves it for long.
    if (host?.online(summary.preferred) === true && since < 120_000) return false;
    return since >= (host?.self().server ? 0 : 30_000);
  }

  /** Claims, renews and advances the runs this desktop drives. */
  async supervise() {
    const host = this.options.host();
    const backend = this.backend;
    if (!host || !backend || this.supervising || this.onApp) return;
    this.supervising = true;
    try {
      const me = host.self().environmentId;
      const now = this.now;
      for (const summary of this.summaries.values()) {
        if (summary.kind !== 'run') continue;
        const own = this.drivers.get(summary.id);
        if (!runActive(summary.status)) {
          if (own && !runActive(own.driver.run.status)) {
            this.drivers.delete(summary.id);
            void backend.lease(summary.id, me, LEASE_MS, true).catch(() => {});
          }
          if (!own) continue;
        }
        if (own) continue;
        if (!this.eligible(summary, now)) continue;
        // A webhook's run whose trigger lets an earlier run end first waits for it.
        if (summary.pending && !(await this.pendingMayStart(summary.id, backend))) continue;
        let lease: LeaseResult;
        try {
          lease = await backend.lease(summary.id, me, LEASE_MS);
        } catch {
          continue;
        }
        if (!lease.granted) continue;
        const read = await backend.read([summary.id]).catch(() => undefined);
        const doc = read?.docs[0];
        let run = doc ? readRun(doc.body) : undefined;
        if (!doc || !run) continue;
        let revision = doc.revision;
        if (run.pending) {
          // A webhook's request: the run is built from its workflow here.
          const built = await this.materialize(doc.id, run, revision, backend);
          if (!built) continue;
          ({ run, revision } = built);
        }
        const driver = new RunDriver(doc.id, run, revision, host, {
          put: (id, expected, body, events) =>
            backend.put({ id, kind: 'run', expected, body, events }),
        });
        this.drivers.set(doc.id, { driver, renewedAt: Date.now(), busy: false });
        if (run.status === 'running')
          driver.event('driver', `Driven by ${host.self().name}`, { environmentId: me });
      }
      for (const [id, entry] of this.drivers) {
        if (entry.busy) continue;
        entry.busy = true;
        try {
          await this.advance(id, entry, host, backend);
        } finally {
          entry.busy = false;
        }
      }
      // A run driven here that just ended answers the calls waiting for it.
      if (this.waits.size) void this.checkWaits();
      await this.fireSchedules(host, backend);
      await this.fireTriggers(host, backend);
      await this.fireWatches(host, backend);
      await this.fireQueue(backend);
    } finally {
      this.supervising = false;
      this.settleFirst();
    }
  }
  private async advance(
    id: string,
    entry: { driver: RunDriver; renewedAt: number; busy: boolean },
    host: WorkflowHost,
    backend: Backend,
  ) {
    const driver = entry.driver;
    if (Date.now() - entry.renewedAt >= RENEW_MS) {
      try {
        const lease = await backend.lease(id, host.self().environmentId, LEASE_MS);
        if (!lease.granted) {
          // Another computer drives it now.
          this.drivers.delete(id);
          return;
        }
        entry.renewedAt = Date.now();
        driver.suspended = false;
      } catch {
        // Without a confirmed lease nothing new starts; past its end, another computer drives.
        driver.suspended = true;
        if (Date.now() - entry.renewedAt > LEASE_MS) {
          this.drivers.delete(id);
          return;
        }
      }
    }
    const summary = this.summaries.get(id);
    if (summary && summary.revision > driver.revision) {
      const read = await backend.read([id]).catch(() => undefined);
      const doc = read?.docs[0];
      const theirs = doc ? readRun(doc.body) : undefined;
      if (doc && theirs) driver.absorb(theirs, doc.revision);
    }
    await this.followChildren(driver, backend);
    try {
      await driver.tick(tickMission);
    } catch (error) {
      this.error = String(error).replace(/^Error: /, '');
    }
    if (driver.removed) {
      this.drivers.delete(id);
      return;
    }
    this.publish(driver);
    if (!runActive(driver.run.status)) {
      this.drivers.delete(id);
      void backend.lease(id, host.self().environmentId, LEASE_MS, true).catch(() => {});
      void this.refresh();
    }
  }
  /** Reads the runs a driver's run started once their summary shows they ended. */
  private async followChildren(driver: RunDriver, backend: Backend) {
    for (const child of driver.run.children) {
      if (child.status !== 'running' && child.status !== 'paused') continue;
      const own = this.drivers.get(child.runId)?.driver.run;
      if (own) {
        this.known.set(child.runId, { revision: Number.MAX_SAFE_INTEGER, run: own });
        continue;
      }
      const summary = this.summaries.get(child.runId);
      if (!summary || runActive(summary.status)) continue;
      if ((this.known.get(child.runId)?.revision ?? -1) >= summary.revision) continue;
      const read = await backend.read([child.runId]).catch(() => undefined);
      const run = read?.docs[0] ? readRun(read.docs[0].body) : undefined;
      if (run) this.known.set(child.runId, { revision: read!.docs[0].revision, run });
    }
  }
  /** Every definition and run with its whole history, for a workspace export. */
  async exportAll(): Promise<{ docs: WorkflowDoc[]; events: Record<string, WorkflowEvent[]> } | undefined> {
    if (!this.backend) return undefined;
    const list = await this.backend.list(0);
    const ids = list.docs.map((d) => d.id);
    if (!ids.length) return { docs: [], events: {} };
    const read = await this.backend.read(ids, Object.fromEntries(ids.map((id) => [id, 0])));
    return { docs: read.docs.map(({ seq, ...doc }) => doc), events: read.events };
  }
  /** The dynamic workflow a chat orchestrates now, which its replies name for their tools. */
  missionOf(conversationId: string): { runId: string; role: 'orchestrator' } | undefined {
    const driven = this.onApp ? this.appRuns.missions[conversationId] : undefined;
    if (driven) return { runId: driven, role: 'orchestrator' };
    for (const [id, { driver }] of this.drivers)
      if (driver.run.sessions.some((s) => !s.endedAt && s.conversationId === conversationId))
        return { runId: id, role: 'orchestrator' };
    return undefined;
  }
  knownRun(id: string): WorkflowRun | undefined {
    const run = this.drivers.get(id)?.driver.run ?? this.known.get(id)?.run;
    if (run || !this.onApp) return run;
    // A run the app drives, as the page last read it.
    const open = this.docs.get(id)?.doc;
    return open?.kind === 'run' ? readRun(open.body) : undefined;
  }
  async definition(id: string) {
    const read = await this.access.read(id);
    const body = read?.kind === 'definition' ? readDefinition(read.body) : undefined;
    return read && body ? { body, revision: read.revision } : undefined;
  }

  /**
   * Whether this computer runs a workflow's triggered runs: the computer it names (or any, when
   * it names none), or, while that one is offline, one it may continue on: those it lists, or
   * servers when it lists none.
   */
  private triggersHere(summary: WorkflowSummary, host: WorkflowHost) {
    const me = host.self();
    const runsOn = summary.runsOn || me.environmentId;
    if (runsOn === me.environmentId) return true;
    if (host.online(runsOn) === true) return false;
    if (!mayContinue({ elsewhere: summary.elsewhere, continueOn: summary.continueOn }, me.environmentId))
      return false;
    return summary.continueOn ? true : me.server;
  }
  /** The run a trigger starts, from the workflow as saved now. */
  private async triggered(
    summary: WorkflowSummary,
    trigger: {
      nodeId: string;
      kind: TriggerKind;
      text?: string;
      payload?: unknown;
      key?: string;
      previous?: string;
      headers?: Record<string, string>;
    },
    actor: Actor,
    now: number,
  ) {
    const definition = await this.definition(summary.id).catch(() => undefined);
    if (!definition) return undefined;
    this.definitions.set(summary.id, definition);
    const me = this.self();
    return staticRun(
      summary.id,
      definition.body,
      definition.revision,
      {},
      {
        preferred: definition.body.runsOn || me,
        elsewhere: definition.body.elsewhere,
        ...(definition.body.continueOn ? { continueOn: definition.body.continueOn } : {}),
      },
      actor,
      now,
      trigger,
    );
  }
  /**
   * A saved workflow, read again only once it changed: by its summary, or by the copy this page
   * saved or read since, which its summary names only once the list is read again.
   */
  private async cachedDefinition(summary: WorkflowSummary) {
    const known = this.definitions.get(summary.id);
    const revision = Math.max(summary.revision, this.docs.get(summary.id)?.doc.revision ?? 0);
    if (known && known.revision >= revision) return known;
    const read = await this.definition(summary.id).catch(() => undefined);
    if (read) this.definitions.set(summary.id, read);
    return read ?? known;
  }
  /**
   * Whether a workflow's trigger may start a run by itself at `at`, as it is saved now: its
   * workflow may be paused, or the trigger held to its days and hours (`startsByItself`).
   */
  private async automaticAt(summary: WorkflowSummary, nodeId: string, at: number) {
    const definition = await this.cachedDefinition(summary);
    return !definition || startsByItself(definition.body, nodeId, at);
  }
  /** What a trigger does while a run it started still goes on, as its workflow is saved. */
  private async overlapOf(summary: WorkflowSummary, nodeId: string) {
    const definition = await this.cachedDefinition(summary);
    const node = definition?.body.graph.nodes.find((n) => n.id === nodeId);
    return node ? nodeConfig(node, 'start').overlap : 'parallel';
  }
  /**
   * Starts the run an event calls for, under `id`, the same on every computer that sees the
   * event, unless its trigger lets an earlier run it started (for a Watch trigger, one for the
   * same item) end first: `skip` starts none, `queue` keeps the event here until that run ended.
   */
  private async startTriggered(
    summary: WorkflowSummary,
    nodeId: string,
    id: string,
    trigger: QueuedEvent['trigger'],
    actor: Actor,
    events: EventInput[],
    backend: Backend,
    extra: { item?: string; slot?: { scheduleId: string; at: string } } = {},
  ): Promise<'start' | 'queue' | 'skip' | 'none' | { failed: string }> {
    // A paused workflow, or a trigger outside its days and hours, starts none by itself: a Watch
    // trigger's item is looked at again once it may.
    if (!(await this.automaticAt(summary, nodeId, this.now))) return 'skip';
    const memory = this.memory;
    const overlap = await this.overlapOf(summary, nodeId);
    const track = trackOf(summary.id, nodeId, extra.item);
    const now = this.now;
    if (memory && overlap !== 'parallel') {
      await memory.load();
      const verdict = overlapVerdict(
        overlap,
        stillGoing(memory.state.runs[track], (runId) => this.summaries.get(runId), now),
        memory.state.queue.some((queued) => queued.track === track),
      );
      if (verdict === 'skip') return 'skip';
      if (verdict === 'queue') {
        memory.state.queue.push({
          track,
          definitionId: summary.id,
          nodeId,
          runId: id,
          trigger,
          actor: actor as Record<string, unknown>,
          ...(extra.slot ? { slot: extra.slot } : {}),
          at: iso(now),
        });
        void memory.save();
        return 'queue';
      }
    }
    const run = await this.triggered(
      summary,
      { nodeId, ...trigger, kind: trigger.kind as TriggerKind },
      actor,
      now,
    );
    if (!run) return 'none';
    if (extra.slot) run.slot = extra.slot;
    // Another computer that saw the same event already holds its run, or it was deleted: either
    // way the event is handled. A store that could not take it leaves the event to start again,
    // which its caller does, rather than lose it.
    try {
      await backend.put({ id, kind: 'run', expected: null, body: run, events });
    } catch (error) {
      return { failed: String(error).replace(/^Error: /, '') };
    }
    if (memory && overlap !== 'parallel') {
      memory.state.runs[track] = { runId: id, at: iso(now) };
      void memory.save();
    }
    return 'start';
  }
  /** Starts the runs schedules call for, once per slot across computers. */
  private async fireSchedules(host: WorkflowHost, backend: Backend) {
    const now = this.now;
    for (const summary of this.summaries.values()) {
      if (summary.kind !== 'definition' || !summary.schedules.length) continue;
      if (!this.triggersHere(summary, host)) continue;
      for (const schedule of summary.schedules) {
        const slot = latestSlot({ ...(schedule as Schedule), enabled: true }, now);
        if (slot == null) continue;
        const key = `${summary.id}:${schedule.id}`;
        const fired = this.fired.get(key) ?? 0;
        if (fired >= slot) continue;
        this.fired.set(key, slot);
        // A slot more than a day old is not started late, nor one that came while its workflow
        // was paused or outside its trigger's days and hours.
        if (slot < now - 24 * 60 * 60 * 1000) continue;
        const nodeId =
          schedule.nodeId ??
          (await this.definition(summary.id).catch(() => undefined))?.body.graph.nodes.find(
            (n) => n.type === 'start',
          )?.id;
        if (!nodeId || !(await this.automaticAt(summary, nodeId, slot))) continue;
        const at = new Date(slot).toISOString();
        const done = await this.startTriggered(
          summary,
          nodeId,
          await slotRunId(summary.id, schedule.id, slot),
          { kind: 'schedule', text: at, payload: { scheduledFor: at } },
          { kind: 'schedule', scheduleId: schedule.id },
          [{ kind: 'started', text: 'Started by its schedule' }],
          backend,
          { slot: { scheduleId: schedule.id, at } },
        );
        // A slot whose run the store could not take starts at the next tick, under the same id.
        if (typeof done === 'object') this.fired.set(key, fired);
      }
    }
    void this.refresh();
  }
  private triggerWatch = new TriggerWatch();
  /** Trigger events whose run the store could not take, started again at the next tick. */
  private unstarted: ReturnType<TriggerWatch['observe']> = [];
  /** Starts the runs that chat, workflow, computer and usage triggers call for. */
  private async fireTriggers(host: WorkflowHost, backend: Backend) {
    const summaries = [...this.summaries.values()];
    const watched = summaries.filter(
      (s) => s.kind === 'definition' && s.triggers.length && this.triggersHere(s, host),
    );
    const fires = [
      ...this.unstarted.splice(0),
      ...this.triggerWatch.observe(
        host,
        watched,
        summaries.filter((s) => s.kind === 'run'),
        watched.some((s) => s.triggers.some((trigger) => trigger.kind === 'chat'))
          ? new Set([...this.chats, ...(this.options.startedChats?.() ?? [])])
          : this.chats,
      ),
    ];
    for (const fire of fires) {
      const summary = this.summaries.get(fire.definitionId);
      if (!summary) continue;
      const done = await this.startTriggered(
        summary,
        fire.nodeId,
        await eventRunId(fire.definitionId, fire.nodeId, fire.key),
        { kind: fire.kind, text: fire.text, payload: fire.payload },
        { kind: 'trigger', nodeId: fire.nodeId, trigger: fire.kind },
        [
          {
            kind: 'started',
            text: `Started by its ${triggerLabels[fire.kind].toLowerCase()} trigger`,
          },
        ],
        backend,
      );
      if (typeof done === 'object') this.unstarted.push(fire);
    }
    if (fires.length) void this.refresh();
  }
  /**
   * Starts the looks of Watch triggers that are due on this computer: each runs its command and
   * starts a run for every item that is new or changed since its last look. A look goes on while
   * the page ticks on, and the next starts once its interval passed since the last ended.
   */
  private async fireWatches(host: WorkflowHost, backend: Backend) {
    const memory = this.memory;
    if (!memory) return;
    await memory.load();
    // What the last looks found before the page loaded, for the triggers' settings.
    for (const [key, state] of Object.entries(memory.state.watches))
      if (!this.watches[key] && state.checkedAt)
        this.watches[key] = {
          looking: false,
          checkedAt: state.checkedAt,
          ...(state.items !== undefined ? { items: state.items } : {}),
          ...(state.error ? { error: state.error } : {}),
        };
    const now = this.now;
    for (const summary of this.summaries.values()) {
      if (summary.kind !== 'definition' || !this.triggersHere(summary, host)) continue;
      const definition = await this.cachedDefinition(summary);
      if (!definition) continue;
      for (const node of definition.body.graph.nodes) {
        if (node.type !== 'start' || triggerOf(node) !== 'watch') continue;
        // A watch looks only while it may start runs by itself, and looks at once when it may
        // again, since its interval has passed.
        if (!startsByItself(definition.body, node.id, now)) continue;
        const watch = nodeConfig(node, 'start').watch;
        const key = `${summary.id}:${node.id}`;
        if (!watch.script.trim() || this.looking.has(key)) continue;
        const state = memory.state.watches[key];
        const signature = watchSignature(watch);
        const every = watch.every * (watch.unit === 'hours' ? 3_600_000 : 60_000);
        // Changed settings look at once; otherwise a look waits its interval after the last.
        const last = Date.parse(state?.checkedAt ?? '');
        if (state?.lookedWith === signature && now - last < every) continue;
        this.looking.set(
          key,
          this.look(summary, node.id, watch, signature, host, backend).finally(() =>
            this.looking.delete(key),
          ),
        );
      }
    }
    // What watches of workflows deleted since saw goes with them.
    if (this.revision > 0)
      for (const key of Object.keys(memory.state.watches)) {
        const definitionId = key.split(':')[0];
        if (!this.summaries.has(definitionId)) {
          delete memory.state.watches[key];
          void memory.save();
        }
      }
  }
  /** One look of a Watch trigger: its command's items, compared with what it saw before. */
  private async look(
    summary: WorkflowSummary,
    nodeId: string,
    watch: ReturnType<typeof nodeConfig<'start'>>['watch'],
    signature: string,
    host: WorkflowHost,
    backend: Backend,
  ) {
    const memory = this.memory!;
    const key = `${summary.id}:${nodeId}`;
    const before = memory.state.watches[key];
    this.watches[key] = { ...this.watches[key], looking: true };
    // A look that failed keeps what was seen, and the next one waits its interval.
    const failed = (error: string) => {
      const checkedAt = iso(this.now);
      memory.state.watches[key] = {
        seen: before?.seen ?? {},
        signature: before?.signature ?? '',
        ...(before?.items !== undefined ? { items: before.items } : {}),
        checkedAt,
        lookedWith: signature,
        error,
      };
      this.watches[key] = { looking: false, checkedAt, error };
      void memory.save();
    };
    const environmentId = watch.location?.environmentId ?? host.self().environmentId;
    let outcome: CommandOutcome | undefined;
    try {
      if (host.online(environmentId) === false)
        throw new Error(
          `${host.computers().find((c) => c.environmentId === environmentId)?.name ?? 'Its computer'} is offline.`,
        );
      const job = await host.commands.start({
        owner: summary.id,
        environmentId,
        folder: watch.location?.path ?? '',
        shell: watch.shell,
        script: watch.script,
        params: {},
        ...(watch.timeout ? { timeout: watch.timeout } : {}),
      });
      for (;;) {
        const polled = await host.commands.poll(environmentId, summary.id, job);
        if (polled && !('waiting' in polled)) {
          outcome = polled;
          break;
        }
        // A look waits at its computer's reservations gate as a chat's commands do.
        const waiting = polled ? commandWaitText(polled.waiting) : undefined;
        const shown = this.watches[key];
        if (shown?.waiting !== waiting) {
          const next: WatchStatus = { ...shown, looking: true, waiting };
          if (!waiting) delete next.waiting;
          this.watches[key] = next;
        }
        await new Promise((resolve) => setTimeout(resolve, 1_000));
      }
    } catch (error) {
      return failed(String(error).replace(/^Error: /, ''));
    }
    if (outcome.interrupted || outcome.stopped) return failed('Its command was stopped.');
    if (outcome.timedOut) return failed(`Its command ran past its ${watch.timeout} seconds.`);
    if (outcome.exitCode !== 0)
      return failed(outcome.stderr.trim() || `Its command ended with code ${outcome.exitCode}.`);
    const { items, problem } = watchItems(outcome.stdout, watch.id, watch.version);
    if (problem && !items.length) return failed(problem);
    // A command changed since its last look watches anew.
    const seen = before?.signature === signature ? before.seen : undefined;
    const changes = watchChanges(seen, items, watch.initial);
    const changing = new Set(changes.map((change) => change.id));
    // Items listed now are kept, those gone are forgotten: one listed again is new.
    const next: Record<string, string> = {};
    for (const item of items)
      if (!changing.has(item.id)) next[item.id] = item.version;
      else if (seen?.[item.id] !== undefined) next[item.id] = seen[item.id];
    let unsaved = '';
    for (const change of changes) {
      const done = await this.startTriggered(
        summary,
        nodeId,
        await eventRunId(summary.id, nodeId, `watch:${change.id}:${change.previous}>${change.version}`),
        {
          kind: 'watch',
          text: JSON.stringify(change.item, null, 2),
          payload: change.item,
          key: change.id,
          previous: change.previous,
        },
        { kind: 'trigger', nodeId, trigger: 'watch' },
        [{ kind: 'started', text: 'Started by its watch trigger' }],
        backend,
        { item: change.id },
      );
      // A change whose run waits starts it later; a skipped one is looked at again, and so is one
      // whose run the store could not take.
      if (done === 'start' || done === 'queue') next[change.id] = change.version;
      else if (typeof done === 'object') unsaved = done.failed;
    }
    const error = unsaved ? `Could not start a run: ${unsaved}` : problem;
    const checkedAt = iso(this.now);
    memory.state.watches[key] = {
      seen: next,
      signature,
      checkedAt,
      lookedWith: signature,
      items: items.length,
      ...(error ? { error } : {}),
    };
    this.watches[key] = {
      looking: false,
      checkedAt,
      items: items.length,
      ...(error ? { error } : {}),
    };
    void memory.save();
    if (changes.length) void this.refresh();
  }
  /** Starts the waiting events whose earlier run ended, one at a time for each trigger and item. */
  private async fireQueue(backend: Backend) {
    const memory = this.memory;
    if (!memory) return;
    await memory.load();
    if (this.revision === 0) return;
    const now = this.now;
    const tracks = new Set<string>();
    let changed = false;
    // A run that ended, with nothing waiting for it, needs remembering no longer.
    for (const [track, started] of Object.entries(memory.state.runs))
      if (
        !stillGoing(started, (id) => this.summaries.get(id), now) &&
        !memory.state.queue.some((queued) => queued.track === track)
      ) {
        delete memory.state.runs[track];
        changed = true;
      }
    for (const event of [...memory.state.queue]) {
      if (tracks.has(event.track)) continue;
      tracks.add(event.track);
      const summary = this.summaries.get(event.definitionId);
      const going = stillGoing(memory.state.runs[event.track], (id) => this.summaries.get(id), now);
      if (summary && going) continue;
      // While its workflow is paused, or its trigger outside its days and hours, its events wait.
      if (summary && !(await this.automaticAt(summary, event.nodeId, now))) continue;
      memory.state.queue = memory.state.queue.filter((queued) => queued !== event);
      changed = true;
      // An event of a workflow deleted since starts nothing.
      if (!summary) continue;
      const run = await this.triggered(
        summary,
        { nodeId: event.nodeId, ...event.trigger, kind: event.trigger.kind as TriggerKind },
        event.actor as Actor,
        now,
      );
      if (!run) continue;
      if (event.slot) run.slot = event.slot;
      try {
        await backend.put({
          id: event.runId,
          kind: 'run',
          expected: null,
          body: run,
          events: [{ kind: 'started', text: 'Started once the run before it ended' }],
        });
      } catch {
        // The store could not take it: it waits first in line for the next tick.
        memory.state.queue.unshift(event);
        continue;
      }
      memory.state.runs[event.track] = { runId: event.runId, at: iso(now) };
    }
    if (changed) {
      void memory.save();
      void this.refresh();
    }
  }
  /**
   * Whether a run a webhook started may be built now: while an earlier run of its trigger goes
   * on, one whose trigger waits stays pending, and one whose trigger skips is removed.
   */
  private async pendingMayStart(id: string, backend: Backend): Promise<boolean> {
    const read = await backend.read([id]).catch(() => undefined);
    const doc = read?.docs[0];
    const run = doc ? readRun(doc.body) : undefined;
    const summary = run?.definition ? this.summaries.get(run.definition.id) : undefined;
    if (!doc || !run?.pending || !run.trigger || !summary) return true;
    // A request that came while its workflow was paused, or its trigger outside its days and
    // hours, which a relay before them took, starts nothing.
    const createdAt = Date.parse(run.createdAt) || this.now;
    if (!(await this.automaticAt(summary, run.trigger.nodeId, createdAt))) {
      await backend.remove(id, doc.revision).catch(() => {});
      void this.refresh();
      return false;
    }
    const memory = this.memory;
    if (!memory) return true;
    const overlap = await this.overlapOf(summary, run.trigger.nodeId);
    if (overlap === 'parallel') return true;
    await memory.load();
    const track = trackOf(summary.id, run.trigger.nodeId);
    if (!stillGoing(memory.state.runs[track], (runId) => this.summaries.get(runId), this.now)) {
      memory.state.runs[track] = { runId: id, at: iso(this.now) };
      void memory.save();
      return true;
    }
    if (overlap === 'skip') {
      await backend.remove(id, doc.revision).catch(() => {});
      void this.refresh();
    }
    return false;
  }
  /**
   * Builds a run a webhook started through the relay, which knows only its workflow, trigger and
   * request, from the workflow as saved now. Undefined when another computer did, or the
   * workflow is gone (the run then fails).
   */
  private async materialize(id: string, pending: WorkflowRun, revision: number, backend: Backend) {
    const definitionId = pending.definition?.id;
    const summary = definitionId ? this.summaries.get(definitionId) : undefined;
    const trigger = pending.trigger;
    const built =
      summary && trigger
        ? await this.triggered(
            summary,
            {
              nodeId: trigger.nodeId,
              kind: 'webhook',
              text: trigger.text,
              payload: trigger.payload,
              ...(trigger.headers ? { headers: trigger.headers } : {}),
            },
            pending.createdBy,
            Date.parse(pending.createdAt) || this.now,
          )
        : undefined;
    const run: WorkflowRun = built
      ? { ...built, createdAt: pending.createdAt, startedAt: pending.startedAt, driver: pending.driver }
      : {
          ...pending,
          pending: undefined,
          status: 'failed',
          detail: 'Its workflow is no longer saved.',
          endedAt: new Date(this.now).toISOString(),
        };
    delete run.pending;
    const result = await backend
      .put({
        id,
        kind: 'run',
        expected: revision,
        body: run,
        events: built ? [] : [{ kind: 'failed', text: 'Its workflow is no longer saved.' }],
      })
      .catch(() => undefined);
    if (!result?.ok || !built) return undefined;
    return { run, revision: result.doc.revision };
  }

  // ---- Tool calls -----------------------------------------------------------------------------

  /** Answers a workflow tool call of a reply this computer runs. */
  async answer(call: WorkflowCall) {
    await this.firstPass;
    if (isChatTool(call.tool) && this.options.chatCall) return this.options.chatCall(call);
    const host = this.options.host();
    // A wait for a run's end is answered once it has ended, however long that takes.
    const waited = call.tool === 'workflow_status' ? statusWait(call.input) : undefined;
    if (waited && host && this.backend) {
      if (!this.waits.has(call.id)) this.waits.set(call.id, { call, runId: waited });
      return this.checkWaits();
    }
    let text: string;
    let error = false;
    try {
      if (!host || !this.backend)
        throw new Error('Workflows are not available on this computer yet.');
      if ((generalTools as readonly string[]).includes(call.tool)) {
        const conversation = host.conversation(call.conversationId);
        text = await generalCall(this.access, host, call.tool as GeneralTool, call.input, {
          conversationId: call.conversationId,
          title: conversation?.title ?? '',
        });
      } else if ((missionTools as readonly string[]).includes(call.tool)) {
        let entry = call.mission ? this.drivers.get(call.mission.runId) : undefined;
        // A dynamic workflow started from this chat a moment ago may still be being claimed here.
        for (let tries = 0; !entry && call.mission && tries < 20; tries++) {
          const known = this.summaries.get(call.mission.runId);
          if (known && (!runActive(known.status) || known.preferred !== this.self())) break;
          await new Promise((resolve) => setTimeout(resolve, 250));
          void this.supervise();
          entry = this.drivers.get(call.mission.runId);
        }
        if (!entry) {
          const summary = call.mission ? this.summaries.get(call.mission.runId) : undefined;
          throw new Error(
            summary && !runActive(summary.status)
              ? `This dynamic workflow has ended (${summary.status}).`
              : 'This dynamic workflow continues on another computer; this session no longer orchestrates it.',
          );
        }
        const session = entry.driver.run.sessions.find(
          (s) => !s.endedAt && s.conversationId === call.conversationId,
        );
        if (!session) throw new Error('This session no longer orchestrates this dynamic workflow.');
        text = await missionCall(entry.driver, call.tool as MissionTool, call.input);
        await entry.driver.flush();
        this.publish(entry.driver);
        this.nudge();
      } else throw new Error(`Unknown workflow tool ${call.tool}.`);
    } catch (failure) {
      text = String(failure).replace(/^Error: /, '');
      error = true;
    }
    await answerWorkflowCall(call, text, error).catch(() => {});
  }

  /**
   * Answers the calls whose run has ended with what workflow_status reports of it (requested
   * 2026-11-28, after a reply that started a workflow ended its turn to wait for it, which no
   * one woke it from). A call whose reply ended meanwhile refuses the answer, which ends it too.
   */
  private async checkWaits() {
    const host = this.options.host();
    if (!host || !this.backend) return;
    for (const [id, wait] of this.waits) {
      if (wait.busy) continue;
      const status =
        this.drivers.get(wait.runId)?.driver.run.status ?? this.summaries.get(wait.runId)?.status;
      if (runActive(status)) {
        wait.seen = true;
        wait.missing = undefined;
        continue;
      }
      wait.busy = true;
      try {
        // It ended, or the list does not hold it (yet): its document says which.
        const doc = await this.access.read(wait.runId, 0);
        const run = doc?.kind === 'run' ? readRun(doc.body) : undefined;
        if (run && runActive(run.status)) {
          wait.seen = true;
          wait.missing = undefined;
          continue;
        }
        if (!doc) {
          wait.missing ??= this.now;
          if (this.now - wait.missing < MISSING_MS) continue;
        }
        if (!this.waits.delete(id)) continue;
        const text =
          doc && run
            ? JSON.stringify(runStatus(host, run, doc.events), null, 2)
            : wait.seen && !doc
              ? 'This run is no longer saved.'
              : 'No run has that id. workflow_list lists them.';
        await answerWorkflowCall(wait.call, text, !run).catch(() => {});
      } catch {
        // The store did not answer: the next look tries again.
      } finally {
        wait.busy = false;
      }
    }
  }
}
