/**
 * Where the sidebar shows the chats workflows start (requested 2026-12-20: "Show subchats on the
 * left sidemenu like it's a subitem of the chat, also count background/"hidden" workflows"). Every
 * chat a run starts belongs to the run and stays out of the chat lists (docs/WORKFLOWS.md), so
 * each run in progress lists its chats under the row it works for instead: in the Agent mode
 * under the chat of yours whose agent started it (workflow_run, dynamic_start), else under its
 * own row atop the Active tab; in the Workflow mode under its workflow's row. A run another run
 * started, or one a run's own chat started, works for that run, and its chats go with that run's.
 * Only chats at work are listed (requested 2026-12-24: "it should only [show] the currently running
 * chats rather than everything"): a chat's Sub-chats list the others (src/lib/related.ts).
 * Each run in progress that works for no other run counts on the Workflow tab, those working in
 * the background for a chat included.
 */

/** A row under another: a chat working for it, or a run none of whose chats works now. */
export type Subchat = { kind: 'chat'; id: string; run: string } | { kind: 'run'; id: string };

/** A run in progress as placing reads it. */
export type PlacedRun = {
  id: string;
  mode?: 'static' | 'dynamic';
  /** The run that started it. */
  parent?: string;
  /** The chat whose agent started it. */
  caller?: string;
  /** A static run's saved workflow. */
  definitionId?: string;
  /** A dynamic workflow's orchestrator chat, which its own row opens. */
  chat?: string;
  createdAt?: string;
  /** Its chats, in the order its agents started. */
  chats: readonly string[];
};

export type SubchatPlaces = {
  /** The runs no other run works for, oldest first: those the Workflow tab counts. */
  roots: string[];
  /** Agent mode: what works under each chat of yours. */
  byChat: Map<string, Subchat[]>;
  /** The runs no other run works for that lie under a chat of yours, by that chat. */
  placed: Map<string, string>;
  /** Agent mode: the runs no chat of yours started, which lead the Active tab, oldest first. */
  atop: string[];
  /** The chats under each of those runs' rows. */
  byRun: Map<string, Subchat[]>;
  /** Workflow mode: the chats under each workflow's row. */
  byWorkflow: Map<string, Subchat[]>;
};

export type PlaceOptions = {
  /** Whether a chat is one of yours, which the chat lists show. */
  yours: (id: string) => boolean;
  /** Whether a chat has a row under another now: one the workspace holds that works, or shows. */
  shows: (id: string) => boolean;
  /** The chat of yours under whose row one of them lies, itself unless told. */
  row?: (id: string) => string;
  /** The Workflow mode's rows (saved workflows, dynamic workflows of their own), by the chat each opens. */
  workflowRows: ReadonlyMap<string, string | undefined>;
};

const none: Subchat[] = [];
export const noSubchats: readonly Subchat[] = none;

const byAge = (a: PlacedRun, b: PlacedRun) =>
  (a.createdAt ?? '').localeCompare(b.createdAt ?? '') || a.id.localeCompare(b.id);

/** Places the chats of the runs in progress under the rows they work for. */
export function placeSubchats(runs: readonly PlacedRun[], options: PlaceOptions): SubchatPlaces {
  const byId = new Map(runs.map((run) => [run.id, run]));
  const owner = new Map<string, string>();
  for (const run of runs) for (const chat of run.chats) if (!owner.has(chat)) owner.set(chat, run.id);
  // The run each one works for: the run that started it, else the run whose chat started it.
  const over = new Map<string, string>();
  for (const run of runs) {
    const up =
      run.parent && byId.has(run.parent)
        ? run.parent
        : run.caller
          ? owner.get(run.caller)
          : undefined;
    if (up && up !== run.id) over.set(run.id, up);
  }
  // A chain that comes back to where it began works for no one there.
  for (const run of runs) {
    const seen = new Set([run.id]);
    let at = over.get(run.id);
    while (at && !seen.has(at)) {
      seen.add(at);
      at = over.get(at);
    }
    if (at === run.id) over.delete(run.id);
  }
  const children = new Map<string, PlacedRun[]>();
  const roots: PlacedRun[] = [];
  for (const run of [...runs].sort(byAge)) {
    const up = over.get(run.id);
    if (!up) roots.push(run);
    else children.set(up, [...(children.get(up) ?? []), run]);
  }
  /** A run and the runs working for it, each before those it started. */
  const tree = (root: PlacedRun) => {
    const order: PlacedRun[] = [];
    const visit = (run: PlacedRun) => {
      order.push(run);
      for (const child of children.get(run.id) ?? []) visit(child);
    };
    visit(root);
    return order;
  };
  const chatsOf = (runs: PlacedRun[], skip?: string) => {
    const items: Subchat[] = [];
    const seen = new Set<string>();
    for (const run of runs)
      for (const id of run.chats)
        if (id !== skip && !seen.has(id) && options.shows(id)) {
          seen.add(id);
          items.push({ kind: 'chat', id, run: run.id });
        }
    return items;
  };
  const add = (places: Map<string, Subchat[]>, key: string, items: Subchat[]) => {
    if (items.length) places.set(key, [...(places.get(key) ?? []), ...items]);
  };

  const byChat = new Map<string, Subchat[]>();
  const placed = new Map<string, string>();
  const byRun = new Map<string, Subchat[]>();
  const atop: string[] = [];
  for (const root of roots) {
    const runs = tree(root);
    if (root.caller && options.yours(root.caller)) {
      const row = options.row?.(root.caller) ?? root.caller;
      placed.set(root.id, row);
      // While none of its chats works, as before the first starts, the run itself stands there.
      const chats = chatsOf(runs);
      add(byChat, row, chats.length ? chats : [{ kind: 'run', id: root.id }]);
    } else {
      atop.push(root.id);
      // Its row opens a dynamic workflow's orchestrator, which is not listed again below it.
      add(byRun, root.id, chatsOf(runs, root.mode === 'dynamic' ? root.chat : undefined));
    }
  }

  // The Workflow mode lists saved workflows and dynamic workflows of their own: a run lists its
  // chats under its own row there, and a run with none, such as a dynamic workflow another
  // started, under the row of the nearest run it works for that has one.
  const rowOf = (run: PlacedRun): string | undefined => {
    if (run.mode === 'dynamic') return options.workflowRows.has(run.id) ? run.id : undefined;
    return run.definitionId && options.workflowRows.has(run.definitionId)
      ? run.definitionId
      : undefined;
  };
  const byWorkflow = new Map<string, Subchat[]>();
  for (const root of roots) {
    const visit = (run: PlacedRun, home: string | undefined) => {
      const row = rowOf(run) ?? home;
      if (row) add(byWorkflow, row, chatsOf([run], options.workflowRows.get(row)));
      for (const child of children.get(run.id) ?? []) visit(child, row);
    };
    visit(root, undefined);
  }
  // A chat two runs of one row list, such as one a step keeps for its pull request in every run
  // about it, shows once, where it first came.
  for (const places of [byChat, byWorkflow])
    for (const [key, items] of places) {
      const seen = new Set<string>();
      places.set(
        key,
        items.filter((item) => !seen.has(item.id) && !!seen.add(item.id)),
      );
    }
  return { roots: roots.map((run) => run.id), byChat, placed, atop, byRun, byWorkflow };
}
