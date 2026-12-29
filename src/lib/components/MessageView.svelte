<script lang="ts">
  import {
    RotateCcw,
    CircleAlert,
    ArrowRightLeft,
    GitFork,
    Rewind,
    RotateCw,
    Undo2,
    Hourglass,
    Moon,
    MessageCircleQuestionMark,
    LayoutDashboard,
    AppWindow,
    Mail,
    ExternalLink,
    ShipWheel,
    TimerReset,
    Workflow,
    Activity,
    SquareTerminal,
    Layers,
    Unplug,
  } from '@lucide/svelte';
  import Spinner from './Spinner.svelte';
  import {
    messageText,
    providers,
    type Message,
    type ChatSettings,
    type TokenUsage,
  } from '$lib/domain';
  import { heldForAnswer, type QuestionAnswer } from '$lib/questions';
  import type { CutOffShown } from '$lib/after-stop';
  import { wentOn } from '$lib/cut-off';
  import { restsNow } from '$lib/persistent-mode';
  import { getAllContexts, mount, onDestroy, untrack } from 'svelte';
  import { commentOf } from '$lib/activity';
  import { recall } from '$lib/chat-recall';
  import { draftRequest, shownQuestionDrafts, type QuestionDraft } from '$lib/question-drafts';
  import {
    filesKey,
    highlightCode,
    replyContent,
    sentContent,
    visualKey,
    workContent,
    type PlacedPart,
    type ReplyContent,
    type ReplyPart,
  } from '$lib/markdown';
  import { openLink } from '$lib/transport';
  import {
    replyModelMismatch,
    replyModelName,
    switchedTo,
    type ReplyTimeTotal,
  } from '$lib/replies';
  import { limitWait } from '$lib/limit-resets';
  import { replyUsageLimit, savedLimitComment } from '$lib/usage-limits';
  import type { LimitUse } from '$lib/limit-use';
  import { continueLabel } from '$lib/auto-continue';
  import { clock as ticks } from '$lib/clock';
  import { modelMark } from '$lib/model-marks';
  import ModelMark from './ModelMark.svelte';
  import LimitMark from './LimitMark.svelte';
  import { separateMemory, summarizeFileChanges, type SeparatedChanges } from '$lib/file-changes';
  import { allUndone, anyUndone } from '$lib/undone-edits';
  import ToolActivity from './ToolActivity.svelte';
  import { closingComment, replyParts } from '$lib/activity-groups';
  import { placedSteering } from '$lib/steering';
  import CompactionRow from './CompactionRow.svelte';
  import ReplyFooter from './ReplyFooter.svelte';
  import ImageAttachments from './ImageAttachments.svelte';
  import type { BackgroundRun } from '$lib/background-work';
  import { replyTools, runningSubagents, type RunningSubagent } from '$lib/subagents';
  import ShownCard from './ShownCard.svelte';
  import { messageFiles } from '$lib/sent-files';
  import { ShownHosts } from '$lib/shown-hosts';
  import { keysInWork, workPlaces, type WorkPlaces } from '$lib/shown-places';
  import type { PcActive, PcHold } from '$lib/pc-reservations';
  import PcActiveCard from './PcActiveCard.svelte';
  import PcHoldCard from './PcHoldCard.svelte';
  import QuestionForm from './QuestionForm.svelte';
  import PlanApproval from './PlanApproval.svelte';
  import ProposedPlan from './ProposedPlan.svelte';
  import ImplementPlan from './ImplementPlan.svelte';
  import ElicitationForm from './ElicitationForm.svelte';
  import StartedChats, { type StartedCard } from './StartedChats.svelte';
  import { endedChats } from '$lib/started-chats';
  import { artifactKey, messageArtifacts, recordArtifact, type Artifact } from '$lib/artifacts';
  import type { ScreenCard } from '$lib/screens';
  import type { PublishedArtifact } from '$lib/published-artifacts';
  let {
    message,
    questionDrafts,
    agent,
    retry,
    rewind,
    undoEdits,
    historyDisabled = false,
    canRetry = false,
    retryDisabled = false,
    switchNotice = '',
    switchColor,
    timeTotal,
    limitUse,
    earlierUsage,
    ownCost,
    openTimeReport,
    chatChanges,
    folder,
    openArtifact,
    fork,
    forkDisabled = false,
    background = [],
    inherited,
    carried = false,
    openSubagent,
    openedSubagent,
    idle = false,
    onHold,
    underWay,
    holdChats,
    switchAccount,
    continuation,
    cutOff,
    openScreen,
    openPage,
    implementPlan,
    startedChats = [],
    startedBy,
    awaitsWork = false,
  }: {
    message: Message;
    /** The chat whose agent started this one. */
    startedBy?: string;
    /** It shows before the work it recorded arrived here, as right after its chat opened. */
    awaitsWork?: boolean;
    /** The chats this reply's agent started, while it runs (src/lib/started-chats.ts). */
    startedChats?: readonly StartedCard[];
    /** Questions Claude is still writing in this reply, which this window heard. */
    questionDrafts?: QuestionDraft[];
    agent: ChatSettings;
    retry: () => void;
    rewind?: () => void;
    undoEdits?: () => void;
    historyDisabled?: boolean;
    canRetry?: boolean;
    retryDisabled?: boolean;
    switchNotice?: string;
    /** The color of the account this reply switched to, which the notice names first. */
    switchColor?: string;
    timeTotal?: ReplyTimeTotal;
    /** How much of each usage limit this reply used, estimated (src/lib/limit-use.ts). */
    limitUse?: readonly LimitUse[];
    /** The usage a Codex reply's own tokens count from (src/lib/spend.ts). */
    earlierUsage?: TokenUsage;
    /** What a Claude reply cost by itself, where it saved more (src/lib/claude-costs.ts). */
    ownCost?: number;
    /** Opens the chat's time report on this reply. */
    openTimeReport?: () => void;
    chatChanges?: SeparatedChanges;
    folder?: string;
    openArtifact: (artifact: Artifact, mode?: 'modal' | 'panel') => void;
    fork?: () => void;
    forkDisabled?: boolean;
    /** Background work this reply, or a reply it took over, started that still runs. */
    background?: BackgroundRun[];
    /** Sub-agents of replies this one took over, which it waits for while they run. */
    inherited?: RunningSubagent[];
    /** A running reply took this one over and waits for its sub-agents and background work. */
    carried?: boolean;
    /** Opens a sub-agent in the side panel: one of this reply's, or of the reply named. */
    openSubagent?: (agentId: string, messageId?: string) => void;
    /** The sub-agent whose conversation the side panel shows, and the reply that holds it. */
    openedSubagent?: { messageId: string; agentId: string };
    /** It runs, but its turn ended and it only waits for background work. */
    idle?: boolean;
    /**
     * It waits on this computer: for the computer another chat reserved, its own measurement's
     * window, a build slot, room for a game or test run, or its turn (src/lib/pc-reservations.ts,
     * `pcHold`). A card in the warning colour says why and on whose work, in place of the row of
     * the call that waits (pc_wait), else at the end of its live work, where a reader following
     * the chat sees it; never above the work (requested 2026-11-28).
     */
    onHold?: PcHold;
    /**
     * What its chat has under way on this computer once such a wait ended: a build, tests or a
     * game, its branch on a merge train, its measurement or a turn it holds (requested 2026-12-16,
     * `pcActive`). A quiet card says so in the same place.
     */
    underWay?: PcActive[];
    /** Chats a card or a message from another chat names: their titles, and opening one. */
    holdChats?: {
      self: string;
      title: (conversationId: string) => string;
      opens: (conversationId: string) => boolean;
      open: (conversationId: string) => void;
      openReservations?: () => void;
    };
    /** Opens the Agent picker to choose another account for the next message. */
    switchAccount?: () => void;
    /**
     * The chat goes on by itself once the usage limit that stopped this reply resets: when, and
     * what cancels it. One `held` for the user, who put it away, waits for them from then
     * instead: `resume` continues it and `cancel` dismisses it.
     */
    continuation?: { at: string; held?: boolean; cancel?: () => void; resume?: () => void };
    /**
     * What stands at the end of a reply a stop of the computer or of Agent Studio cut off
     * (src/lib/after-stop.ts), and what has its chat go on from there, alone or with `all` that
     * wait so. A chat that still asks what it had asked goes on with the `answer`.
     */
    cutOff?: CutOffShown & {
      going?: boolean;
      goOn?: () => void;
      all?: { count: number; goOn: () => void };
      answer?: (answer: QuestionAnswer) => Promise<void>;
    };
    /** Opens a screen this reply saved, from the computer that keeps it. */
    openScreen?: (card: ScreenCard) => void;
    /** Opens a claude.ai artifact inside the window; without it, the browser opens it. */
    openPage?: (artifact: PublishedArtifact) => void;
    /** Implements the plan this Codex reply proposed, as Codex's own app does on its "Yes". */
    implementPlan?: () => void;
  } = $props();
  const responseChanges = $derived(separateMemory(summarizeFileChanges([message])));
  const allChanges = $derived(chatChanges ?? responseChanges);
  // A usage limit that stopped the reply: its Work history stays open, and a card of its own
  // follows it instead of the provider's line standing in for the answer.
  const limit = $derived(replyUsageLimit(message));
  // Replies saved before 2026-09-30 kept that line among their progress comments.
  const blocks = $derived(
    limit && !message.usageLimit
      ? message.blocks.filter((block) => !savedLimitComment(block))
      : message.blocks,
  );
  let linkError = $state('');
  // What the reader opened in the message, as its chat recalls it (`src/lib/chat-recall.ts`).
  const remembered = recall(() => message.id);
  const author = $derived(message.settings ?? agent);
  // The model that ran, as the picker shows it: its version on its family's tint.
  const mark = $derived(modelMark(author.provider, replyModelName(message)));
  const mismatch = $derived(message.role === 'assistant' ? replyModelMismatch(message) : undefined);
  // What the user sent while the reply ran, with where each arrived in its work.
  const steers = $derived(
    placedSteering(message.steering, message.steeringPlaces, message.images),
  );
  const text = $derived(
    messageText(message) ||
      (message.status !== 'running' &&
      !limit &&
      !message.proposedPlans?.length &&
      !message.settings?.outputSchema
        ? closingComment(message.blocks, steers, message.interim)
        : ''),
  );
  const tools = $derived(replyTools(message));
  const visuals = $derived(message.visualizations ?? []);
  const files = $derived(messageFiles(message));
  // Where the reply shows what its agent sent the user on the way (src/lib/shown-places.ts), taken
  // as text so that only a change of it, and not each event of the reply, draws anything anew.
  const placesNow = $derived(
    JSON.stringify(workPlaces(message, text, { limited: !!limit, awaited: awaitsWork })),
  );
  const places = $derived<WorkPlaces>(JSON.parse(placesNow));
  // Its branch on its way on a merge train, whose arrival pc_wait waits for too.
  const riding = $derived(
    message.status === 'running' ? underWay?.find((item) => item.kind === 'train') : undefined,
  );
  // The call of the reply's own agent that waits on this computer now (pc_wait), whose row the
  // card of what it waits for takes.
  const waitCall = $derived(
    (onHold || riding) && message.status === 'running'
      ? tools.findLast(
          (tool) =>
            tool.status === 'running' &&
            !tool.parentId &&
            (tool.operation === 'pcWait' || tool.name === 'Wait for the computer'),
        )?.id
      : undefined,
  );
  // A chat whose own measurement waits for its window waits only while it calls pc_wait; before
  // that it may still build what it measures.
  const hold = $derived(
    onHold && message.status === 'running' && (onHold.kind !== 'window' || waitCall)
      ? onHold
      : undefined,
  );
  const working = $derived(message.status === 'running' && !!underWay?.length);
  // It waits for nothing but its branch's arrival.
  const arriving = $derived(!hold && !!waitCall && !!riding);
  // A /compact reply is its compaction; any other reply's are entries of its work.
  const parts = $derived.by(() => {
    const { report, stands } = places;
    const parts = replyParts(
      blocks,
      tools,
      text,
      message.compact ? undefined : message.compactions,
      steers,
      report ? [...(message.interim ?? []), { id: report }] : message.interim,
      stands,
    );
    // A reply that ended with nothing after its last message to the user ends with that message.
    const last = parts.at(-1)!;
    return message.status !== 'running' && parts.at(-2)?.message && !last.steer && !last.entries.length
      ? parts.slice(0, -1)
      : parts;
  });
  // A steer, or a message of the agent's, nothing has followed yet: the reply is about to go on.
  const steered = $derived(parts.length > 1 && !parts.at(-1)!.entries.length);
  // A /compact reply is one row of its own (CompactionRow.svelte).
  const compaction = $derived(message.role === 'assistant' && !!message.compact);
  // The first part that shows, which opens the reply.
  const opening = $derived(
    parts.findIndex(
      (part, index) => index === parts.length - 1 || part.entries.length > 0 || !!part.message,
    ),
  );
  const clock = (time?: string) => {
    const date = time ? new Date(time) : undefined;
    return date && !Number.isNaN(date.getTime())
      ? date.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })
      : '';
  };
  const sent = $derived(clock(message.createdAt));
  // When a stop cut the reply off, with its day once that is another than today.
  const stopped = $derived.by(() => {
    const at = cutOff?.card?.at;
    const hour = clock(at);
    if (!at || !hour || new Date(at).toDateString() === new Date(ticks.now).toDateString())
      return hour;
    return `${new Date(at).toLocaleDateString([], { month: 'short', day: 'numeric' })}, ${hour}`;
  });
  // A time within the reply, with its day once that is another than the reply's own.
  const within = (time?: string) => {
    const hour = clock(time);
    if (!hour || new Date(time!).toDateString() === new Date(message.createdAt).toDateString())
      return hour;
    return `${new Date(time!).toLocaleDateString([], { month: 'short', day: 'numeric' })}, ${hour}`;
  };
  // The chat that sent a message from another chat, when it is here to open, and its name: the
  // chat's title, else the name its session went by.
  const from = $derived(message.fromChat ?? message.senders?.[0]);
  const senderChat = $derived.by(() => {
    const id = from?.chatId;
    return id && holdChats?.opens(id) ? id : undefined;
  });
  const sender = $derived(senderChat ? holdChats!.title(senderChat) : from?.name || 'Another chat');
  // Chats this chat's agent started that ended, whose replies it goes on with below: a quiet line
  // for each, since the chat itself shows what it wrote.
  const ended = $derived(endedChats(message, startedBy));
  const endings = {
    complete: 'finished',
    error: 'failed',
    cancelled: 'stopped',
    limited: 'stopped at a usage limit',
  };
  // What was written a moment ago fades in: a message just sent, the reply it starts, a steer
  // the reply just took. What a chat already holds when it opens shows at once, and so does a
  // message from a computer whose clock is far from this one's.
  const fresh = (time?: string) => {
    const age = time ? Date.now() - Date.parse(time) : NaN;
    return Math.abs(age) < 1500;
  };
  // A message a workflow wrote: an update's first event, without the chat ids written for the
  // orchestrator, and how many more it lists (one a line, before the agents' replies), or else
  // its first line of substance. Updates written before 2026-10-19 begin [Mission update].
  const update = $derived.by(() => {
    if (message.sentBy !== 'workflow') return '';
    const lines = text.split('\n');
    const heading = (line: string) => /^\[(Workflow|Mission) update\]$/.test(line.trim());
    const start = lines.findIndex(heading);
    const events: string[] = [];
    for (const line of start < 0 ? [] : lines.slice(start + 1)) {
      if (!line.startsWith('- ')) break;
      events.push(line);
    }
    const first = (
      events[0] ??
      lines.find((line) => line.trim() && !heading(line)) ??
      ''
    )
      .replace(/^[-#\s]+/, '')
      .replace(/\s*\([0-9a-f]{8}-[0-9a-f-]{27}\)/gi, '')
      .trim();
    return events.length > 1 ? `${first} · ${events.length - 1} more` : first;
  });
  // Its own sub-agents still running, then those of the replies it took over that it waits for.
  const subagents = $derived.by(() => {
    const own = runningSubagents(tools, message.status);
    return inherited?.length ? [...own, ...inherited] : own;
  });
  // This reply's sub-agent the side panel shows, which its rows mark.
  const opened = $derived(
    openedSubagent?.messageId === message.id ? openedSubagent.agentId : undefined,
  );
  // Shown where the question will be, so it appears as Claude writes it.
  const drafts = $derived(
    message.status === 'running' && questionDrafts?.length
      ? shownQuestionDrafts(questionDrafts, tools)
      : [],
  );
  // Their calls' live rows say the question is being written; this changes as a draft starts
  // or ends, not with each streamed word.
  const writingIds = $derived(drafts.map((draft) => `claude:${draft.id}`).join('\n'));
  const writing = $derived(new Set(writingIds ? writingIds.split('\n') : []));
  const structured = $derived(!!message.settings?.outputSchema && !message.compact);
  // What the agent told the user while the reply went on, each message with the visuals, files and
  // pages it places. A message never changes once sent, so the reply's further work renders none.
  const told = $derived(parts.map((part) => part.message?.id ?? '').join('\n'));
  const sentContents = $derived.by(() => {
    const contents = new Map<string, ReplyContent>();
    if (!told.trim()) return contents;
    for (const { message: sent } of untrack(() => parts))
      if (sent)
        contents.set(
          sent.id,
          sentContent(
            sent.text,
            visuals,
            files,
            message.artifacts,
            [...contents.values()],
            places.messages.find(([id]) => id === sent.id)?.[1],
          ),
        );
    return contents;
  });
  // What stands in the reply's work: each comment that places something, divided there, and what
  // calls showed below them, by the id of each. One that did not change stays the one it was.
  const divided = new Map<string, { of: string; parts: ReplyPart[] }>();
  const workParts = $derived.by(() => {
    const mode = message.status === 'running' ? 'writing' : 'cards';
    const parts = new Map<string, ReplyPart[]>();
    const divide = (id: string, keys: string[], comment = '') => {
      const own = visuals.filter((visual) => keys.includes(visualKey(visual)));
      const sent = files.filter((group) => keys.includes(filesKey(group)));
      const revisions = [...own, ...sent].map((item) => `${item.id}@${item.revision}`);
      const of = [mode, ...keys, ...revisions, comment].join('\n');
      let known = divided.get(id);
      if (known?.of !== of)
        divided.set(id, (known = { of, parts: workContent(comment, keys, own, sent, mode) }));
      parts.set(id, known.parts);
    };
    for (const [id, keys] of places.comments) divide(id, keys, commentOf(message, id));
    for (const { id, keys } of places.stands) divide(id, keys);
    return parts;
  });
  // A structured reply's text is its JSON, shown whole above; its visuals and files follow it.
  // The answer shows its artifacts as cards in place of their code, and one it is still writing
  // as the card it becomes.
  const content = $derived(
    replyContent(
      structured ? '' : text,
      visuals,
      files,
      message.status === 'running',
      message.artifacts,
      [...sentContents.values(), { placed: keysInWork(places) }],
    ),
  );
  // Each visual and group of files the reply shows, at whichever place.
  const shownParts = $derived.by(() => {
    const parts = [...sentContents.values(), content].map((content) => content.parts);
    const placed = [...workParts.values(), ...parts].flat();
    return new Map(
      placed
        .filter((part): part is PlacedPart => part.type === 'visual' || part.type === 'files')
        .map((part) => [part.key, part]),
    );
  });
  // A reply that ran while it was on screen keeps each of them drawn as it moves from place to
  // place (src/lib/shown-hosts.ts); one that had ended stays where it is.
  let ran = false;
  const moving = $derived((ran ||= message.status === 'running'));
  const contexts = getAllContexts();
  const hosts = new ShownHosts((key, target) => {
    let last = shownParts.get(key)!;
    return mount(ShownCard, {
      target,
      context: contexts,
      props: {
        get part() {
          return (last = shownParts.get(key) ?? last);
        },
        get messageId() {
          return message.id;
        },
        get connectionId() {
          return author.connectionId;
        },
        get openArtifact() {
          return openArtifact;
        },
      },
    });
  });
  // Read by a reply that ran alone: a message of the user's has no answer to divide.
  $effect(() => {
    if (moving) hosts.keep(shownParts);
  });
  onDestroy(() => hosts.keep());
  // The artifacts neither the answer nor a message before it shows: html and svg blocks it shows
  // as code, and those of the reply's earlier comments, which a short closing status can follow.
  const artifacts = $derived.by(() => {
    const shown = [content, ...sentContents.values()];
    return messageArtifacts(message).filter(
      (artifact) => !shown.some((content) => content.cards.has(artifactKey(artifact))),
    );
  });
  const jsonHighlight = $derived(structured ? highlightCode(text, 'json') : null);
  const waiting = $derived(heldForAnswer(message));
  // Its agent rests between two checks, until something is due or a message wakes it.
  const rest = $derived(restsNow(message));
  // Its latest compaction runs: it compacts its context now, a reply at work.
  const compacting = $derived(message.compactions?.at(-1)?.status === 'running');
  // It waits for nothing a card names and for no answer, so its heading says what it does.
  const free = $derived(!waiting && !hold && !arriving);
  function linkClick(event: MouseEvent) {
    const link = (event.target as Element).closest('a');
    if (link) {
      event.preventDefault();
      void openLink(link.href).catch(() => (linkError = 'Could not open this link.'));
    }
  }
</script>

{#snippet liveLabel()}
  <span
    class="live-label"
    class:waiting={waiting || (!!hold && !hold.ready)}
    class:idle={free && (idle || !!rest)}
    class:compacting={free && !idle && !rest && compacting}
    title={!free
      ? undefined
      : rest
        ? 'A message sent now wakes it.'
        : idle
          ? 'A message sent now goes at once.'
          : undefined}
    >{#if waiting}<MessageCircleQuestionMark size={13} aria-hidden="true" />Waiting for you{:else if hold}<Hourglass
        size={13}
        aria-hidden="true"
      />{hold.heading}{:else if arriving && riding}<Spinner
        size={13}
      />{riding.heading}{:else if rest}<!-- Its row below says until when. --><Moon
        size={13}
        aria-hidden="true"
      />Resting{:else if idle}<Hourglass
        size={13}
        aria-hidden="true"
      />Waiting for background work{:else}<Spinner size={13} />{compacting
        ? 'Compacting context'
        : 'Responding'}{/if}</span
  >
{/snippet}

{#snippet holdCard()}
  {#if hold}<PcHoldCard
      {hold}
      self={holdChats?.self}
      title={holdChats?.title ?? (() => 'Another chat')}
      opens={holdChats?.opens}
      open={holdChats?.open}
      openReservations={holdChats?.openReservations}
    />{/if}
{/snippet}

{#snippet workCard()}
  {#if underWay?.length}<PcActiveCard
      items={underWay}
      title={holdChats?.title ?? (() => 'Another chat')}
      opens={holdChats?.opens}
      open={holdChats?.open}
      openReservations={holdChats?.openReservations}
    />{/if}
{/snippet}

<!-- A visual or files at one of their places in the reply. -->
{#snippet shownPart(part: PlacedPart)}
  {#if moving}{@render hosts.place(part.key)}
  {:else}<ShownCard
      {part}
      messageId={message.id}
      connectionId={author.connectionId}
      {openArtifact}
    />{/if}
{/snippet}

<!-- What the agent wrote to the user, with the visuals, pages and files at their places in it. -->
{#snippet prose(content: ReplyContent)}
  {#each content.parts as part (part.key)}
    {#if part.type === 'visual' || part.type === 'files'}
      {@render shownPart(part)}
    {:else if part.type === 'artifact'}
      <!-- A page the reply showed with its show_artifact tool, as a card like a fence's. -->
      {@const artifact = recordArtifact(message.id, part.artifact)}
      <div class="artifact-card artifact-placed">
        <button class="secondary artifact-open" onclick={() => openArtifact(artifact, 'modal')}
          ><span>{artifact.title}</span><small>Open {artifact.language.toUpperCase()}</small></button
        ><button
          class="secondary artifact-side"
          aria-label={`Open ${artifact.title} in side panel`}
          title="Open in side panel"
          onclick={() => openArtifact(artifact, 'panel')}
        ></button>
      </div>
    {:else}
      <!-- Links are handled at this boundary; sanitized output is restricted to presentation tags. -->
      <!-- Nested anchors provide keyboard behavior; their click events bubble here. -->
      <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
      <div class="prose" onclick={linkClick}>{@html part.html}</div>
    {/if}
  {/each}
{/snippet}

<!-- What a reply shows after its work: its answer and everything that came with it. -->
{#snippet outcome()}
  {#if structured && text}
    <div class="prose" aria-label="Structured output">
      <pre><code class="hljs language-json">{#if jsonHighlight}{@html jsonHighlight.html}{:else}{text}{/if}</code></pre>
    </div>
  {/if}
  {@render prose(content)}
  {#each message.questions ?? [] as request (request.id)}
    {#if request.planApproval}
      <PlanApproval
        {request}
        runId={message.runId}
        connectionId={author.connectionId}
        running={message.status === 'running'}
      />
    {:else}
      <QuestionForm
        {request}
        runId={message.runId}
        connectionId={author.connectionId}
        running={message.status === 'running' || !!cutOff?.answer}
        send={cutOff?.answer}
      />
    {/if}
  {/each}
  {#each drafts as draft (draft.id)}
    <QuestionForm request={draftRequest(draft)} runId={message.runId} running writing />
  {/each}
  {#each message.proposedPlans ?? [] as proposal (proposal.id)}
    <ProposedPlan
      text={proposal.text}
      complete={proposal.complete}
      truncated={proposal.truncated}
      running={message.status === 'running'}
    />
  {/each}
  {#if implementPlan}<ImplementPlan implement={implementPlan} />{/if}
  {#each message.elicitations ?? [] as receipt (receipt.id)}
    <ElicitationForm
      {receipt}
      runId={message.runId}
      connectionId={author.connectionId}
      running={message.status === 'running'}
    />
  {/each}
  {#if !content.parts.length && !(structured && text) && message.status === 'running' && (!message.blocks.length || steered) && !drafts.length}<div
      class="reply-waiting"
    >
      <span></span><span></span><span></span>
    </div>{/if}
  {#if limit}<div class="usage-limit" role="status">
      <div class="usage-limit-line">
        <LimitMark wait={limitWait(message)} size={15} />
        <div class="usage-limit-text">
          <p>{limit.text}</p>
          {#if continuation?.held}{#if Date.parse(continuation.at) <= ticks.now}<p
                class="usage-limit-continue"
              >
                <span>Limit reset</span>{#if continuation.resume}<button
                    type="button"
                    class="text-button"
                    onclick={continuation.resume}>Continue</button
                  >{/if}{#if continuation.cancel}<button
                    type="button"
                    class="text-button"
                    onclick={continuation.cancel}>Dismiss</button
                  >{/if}
              </p>{/if}{:else if continuation}<p class="usage-limit-continue">
              <span>{continueLabel(continuation.at, ticks.now)}</span>{#if continuation.cancel}<button
                  type="button"
                  class="text-button"
                  aria-label="Cancel continuing"
                  onclick={continuation.cancel}>Cancel</button
                >{/if}
            </p>{/if}
        </div>
      </div>
      {#if switchAccount}<button type="button" class="secondary" onclick={switchAccount}
          ><ArrowRightLeft size={14} aria-hidden="true" />Switch account</button
        >{/if}
    </div>
  {:else if cutOff?.card && !cutOff.answer}<div class="usage-limit" role="status">
      <div class="usage-limit-line">
        <Unplug size={15} aria-hidden="true" />
        <div class="usage-limit-text">
          <p>{cutOff.title}</p>
          <p class="usage-limit-continue">
            <span>{[stopped, cutOff.card.doing].filter(Boolean).join(', ')}</span>
          </p>
        </div>
      </div>
      {#if cutOff.goOn}<div class="cut-off-acts">
          <button type="button" class="primary" disabled={cutOff.going} onclick={cutOff.goOn}
            >{#if cutOff.going}<Spinner size={14} />{/if}Continue</button
          >{#if cutOff.all}<button
              type="button"
              class="secondary"
              aria-label={`Continue all ${cutOff.all.count} chats`}
              onclick={cutOff.all.goOn}>All {cutOff.all.count}</button
            >{/if}
        </div>{/if}
    </div>
  {:else if cutOff}<p class="reply-switch reply-cut" role="status">
      <Unplug size={13} aria-hidden="true" />{cutOff.title}
    </p>
  {:else if message.error && !message.cutOff}<div class="message-error" role="status">
      <CircleAlert size={15} />{message.error}
    </div>{/if}
  {#if message.status === 'cancelled' && !message.error}<p class="muted small">
      Response stopped.
    </p>{/if}
  {#if artifacts.length || message.screens?.length || message.publishedArtifacts?.length || startedChats.length}<div
      class="response-extras"
    >
      {#if startedChats.length}<StartedChats chats={startedChats} />{/if}
      {#if message.publishedArtifacts?.length}<div
          class="response-screens"
          aria-label="Artifacts on claude.ai"
        >
          <!-- Claude Code published or opened these on claude.ai: they open beside the chat, in
               the window's own claude.ai session, or else in the browser. -->
          {#each message.publishedArtifacts as card (card.id)}{#if openPage}<div class="published-card">
                <button class="secondary screen-open" onclick={() => openPage(card)}
                  ><AppWindow size={16} aria-hidden="true" /><span>{card.title}</span><small
                    >claude.ai</small
                  ></button
                ><button
                  class="secondary published-browser"
                  aria-label={`Open ${card.title} in browser`}
                  title="Open in browser"
                  onclick={() =>
                    void openLink(card.url).catch(() => (linkError = 'Could not open this link.'))}
                  ><ExternalLink size={15} aria-hidden="true" /></button
                >
              </div>{:else}<button
                class="secondary screen-open"
                onclick={() =>
                  void openLink(card.url).catch(() => (linkError = 'Could not open this link.'))}
                ><AppWindow size={16} aria-hidden="true" /><span>{card.title}</span><small
                  >Open on claude.ai</small
                ></button
              >{/if}{/each}
        </div>{/if}
      {#if message.screens?.length}<div class="response-screens" aria-label="Saved screens">
          {#each message.screens as card (card.id)}<button
              class="secondary screen-open"
              disabled={!openScreen}
              title={openScreen ? `Open ${card.title}` : undefined}
              onclick={() => openScreen?.(card)}
              ><LayoutDashboard size={16} aria-hidden="true" /><span>{card.title}</span><small
                >Open screen</small
              ></button
            >{/each}
        </div>{/if}
      {#if artifacts.length}<div class="response-artifacts" aria-label="Response artifacts">
          <!-- The cards an answer shows in place of an artifact's code look the same (styles.css). -->
          {#each artifacts as artifact (artifact.id)}<div class="artifact-card">
              <button class="secondary artifact-open" onclick={() => openArtifact(artifact, 'modal')}
                ><span>{artifact.title}</span><small>Open {artifact.language.toUpperCase()}</small
                ></button
              ><button
                class="secondary artifact-side"
                aria-label={`Open ${artifact.title} in side panel`}
                title="Open in side panel"
                onclick={() => openArtifact(artifact, 'panel')}
              ></button>
            </div>{/each}
        </div>{/if}
    </div>{/if}
  <!-- Elapsed time, then plan, workflow, sub-agent and background work toggles in the same row. -->
  <ReplyFooter
    {message}
    {timeTotal}
    {limitUse}
    {earlierUsage}
    {ownCost}
    {openTimeReport}
    responseChanges={responseChanges.files}
    chatChanges={allChanges.files}
    responseMemory={responseChanges.memory}
    chatMemory={allChanges.memory}
    {folder}
    {background}
    {subagents}
    {openSubagent}
    {openedSubagent}
    scope={message.id}
  />
  {#if message.status !== 'running' && (fork || (canRetry && !message.workflowDefinition) || linkError || undoEdits || anyUndone(message))}<div
      class="message-actions"
    >
      {#if linkError}<span role="alert">{linkError}</span>{/if}
      {#if allUndone(message)}<span class="muted">File edits undone</span>
      {:else if anyUndone(message)}<span class="muted">Some file edits undone</span>{/if}
      {#if undoEdits && !allUndone(message)}<button class="text-button" disabled={historyDisabled} onclick={undoEdits}
          ><Undo2 size={13} />Undo edits</button
        >{/if}
      {#if fork}<button
          class="text-button"
          onclick={fork}
          disabled={forkDisabled}
          title="Start a separate chat through this reply"
          ><GitFork size={13} />Fork from here</button
        >{/if}
      {#if canRetry && !message.workflowDefinition}<button
          class="text-button"
          onclick={retry}
          disabled={retryDisabled}><RotateCcw size={13} />Retry</button
        >{/if}
    </div>{/if}
{/snippet}

<article
  class="message"
  class:user={message.role === 'user' &&
    message.sentBy !== 'limit' &&
    !message.afterStop &&
    !message.idleCompact &&
    !message.fromChat &&
    !message.senders &&
    !message.fromWork}
  class:continued={message.role === 'user' &&
    (message.sentBy === 'limit' ||
      !!message.afterStop ||
      !!message.fromWork ||
      ended.length > 0)}
  class:compaction
  class:absorbed={message.role === 'user' && !!message.idleCompact}
  class:entering={fresh(message.createdAt)}
  data-testid="message"
  data-message-id={message.id}
  data-status={message.status}
>
  {#if switchNotice && message.role === 'assistant'}
    <p class="reply-switch" role="status">
      <ArrowRightLeft
        size={13}
        aria-hidden="true"
      />{#if switchColor && switchNotice.startsWith(switchedTo)}<span
          >{switchedTo}<span
            class="account-dot"
            style:--account-color={switchColor}
            aria-hidden="true"
          ></span>{switchNotice.slice(switchedTo.length)}</span
        >{:else}{switchNotice}{/if}
    </p>
  {/if}
  {#if message.role === 'user' && message.sentBy === 'limit'}
    <!-- The message Agent Studio sent once the usage limit that stopped the chat reset. -->
    <p class="reply-switch">
      <TimerReset size={13} aria-hidden="true" />Continued after the usage limit reset
    </p>
  {:else if message.role === 'user' && message.afterStop}
    <!-- The message Agent Studio sent as its user had the chat go on after a stop. -->
    <p class="reply-switch">
      <RotateCw size={13} aria-hidden="true" />{wentOn(message.afterStop)}
    </p>
  {:else if message.role === 'user' && message.idleCompact}
    <!-- The /compact Agent Studio sent while the chat was idle (src/lib/idle-compact.ts), which
         the row of its reply tells of (CompactionRow.svelte). -->
  {:else if message.role === 'user' && message.fromWork}
    <!-- What began a turn the chat's CLI took by itself for its background work, which its agent
         answers below (src/lib/peer-replies.ts). -->
    {@const Icon =
      message.fromWork.kind === 'monitor'
        ? Activity
        : message.fromWork.kind === 'command'
          ? SquareTerminal
          : Layers}
    <p class="reply-switch work-report" data-testid="work-report">
      <Icon size={13} aria-hidden="true" /><span>{text}</span>
    </p>
  {:else if ended.length}
    <!-- Chats its agent started brought their replies, which its agent goes on with below
         (src/lib/started-chats.ts). -->
    <div class="reply-switch work-report ended-chats" data-testid="ended-chats">
      {#each ended as chat (chat.chatId)}<p>
          <Mail size={13} aria-hidden="true" /><span
            >{#if holdChats?.opens(chat.chatId)}<button
                type="button"
                class="text-button"
                onclick={() => holdChats?.open(chat.chatId)}>{holdChats.title(chat.chatId)}</button
              >{:else}{chat.name || 'A chat'}{/if}
            {endings[chat.result ?? 'complete']}</span
          >
        </p>{/each}
    </div>
  {:else if message.role === 'user' && (message.fromChat || message.senders)}
    <!-- A message another chat's agent sent this chat, which its agent answers below: one of its
         own accord (src/lib/peer-replies.ts), or the agent that started this chat
         (src/lib/started-chats.ts). -->
    <div class="message-avatar workflow-avatar"><Mail size={15} aria-hidden="true" /></div>
    <div class="message-content">
      <div class="message-heading">
        {#if senderChat}<button
            type="button"
            class="text-button sender-chat"
            onclick={() => senderChat && holdChats?.open(senderChat)}>{sender}</button
          >{:else}<strong>{sender}</strong>{/if}{#if sent}<span>{sent}</span>{/if}
      </div>
      <div class="user-text">{text}</div>
    </div>
  {:else if message.role === 'user' && message.sentBy === 'workflow'}
    <div class="message-avatar workflow-avatar"><Workflow size={15} aria-hidden="true" /></div>
    <div class="message-content">
      <div class="message-heading">
        <strong>Workflow</strong>{#if sent}<span>{sent}</span>{/if}
      </div>
      <details
        class="workflow-update"
        bind:open={
          () => remembered.get<boolean>('update') ?? false,
          (open) => remembered.set('update', open || undefined)
        }
      >
        <summary title={update}>{update || 'Update'}</summary>
        <div class="user-text">{text}</div>
      </details>
    </div>
  {:else if message.role === 'user'}
    <div class="message-avatar" style:--provider-color={providers[author.provider].color}>Y</div>
    <div class="message-content">
      <div class="message-heading">
        <strong>You</strong>{#if sent}<span>{sent}</span>{/if}
      </div>
      {#if message.images?.length}<ImageAttachments images={message.images} />{/if}
      {#if text}<div class="user-text">{text}</div>{/if}
    </div>
    {#if rewind}<div class="message-actions user-actions">
        <button class="text-button" disabled={historyDisabled} onclick={rewind}
          ><Rewind size={13} />Rewind here</button
        >
      </div>{/if}
  {:else if compaction}
    <CompactionRow
      {message}
      problem={limit?.text}
      retry={canRetry && !message.workflowDefinition ? retry : undefined}
      {retryDisabled}
    />
  {:else}
    <!-- The reply's work divides where the user steered it: each steer stands between two parts
         as a message of the user's own, and the reply goes on below it under its own heading. It
         divides as well after each message the agent sent the user while the reply went on, which
         ends its part below the work that led to it. -->
    {#each parts as part, index (part.key)}
      {@const last = index === parts.length - 1}
      {@const entering = fresh(part.since)}
      {#if part.steer}
        {@const confirmed = clock(part.steer.at)}
        <div class="steer-message" class:entering role="group" aria-label="Steering message">
          <span class="steer-sender">You{confirmed ? ` ${confirmed}` : ''}</span>
          <span class="steer-mark"><ShipWheel size={13} aria-hidden="true" />Steer</span>
          {#if part.steer.images}<ImageAttachments images={part.steer.images} />{/if}
          <div class="user-text">{part.steer.text}</div>
        </div>
      {/if}
      <!-- A part without work shows only as the steer that began it, unless the reply ends there. -->
      {#if last || part.entries.length || part.message}
        <!-- A message reads with the time it was sent, the rest with the time it began. -->
        {@const began = part.message?.at
          ? within(part.message.at)
          : part.key
            ? within(part.since)
            : sent}
        {@const follows = index > 0 && !part.steer}
        <div class="message-avatar model" class:entering class:follows>
          <ModelMark {mark} variant="tile" />
        </div>
        <div class="message-content" class:entering class:follows>
          <div class="message-heading">
            <strong>{replyModelName(message)}</strong>{#if began}<span>{began}</span
              >{/if}{#if last && message.status === 'running'}{@render liveLabel()}{/if}
          </div>
          {#if mismatch && index === opening}<p class="model-mismatch" title={mismatch.reason}>
              <CircleAlert size={13} aria-hidden="true" />Ran {mismatch.ran} instead of {mismatch.picked}
            </p>{/if}
          <ToolActivity
            {tools}
            replyStatus={message.status}
            work={part.entries}
            continued={!last}
            settled={!!part.message}
            limited={!!limit}
            cut={!!message.cutOff}
            runId={message.runId}
            connectionId={author.connectionId}
            {folder}
            fileChanges={message.fileChanges}
            {carried}
            {openSubagent}
            openedSubagent={opened}
            {writing}
            scope={`${message.id}/${part.key}`}
            hold={waitCall ? (hold ? holdCard : arriving ? workCard : undefined) : undefined}
            holdCall={waitCall}
            shown={{ parts: workParts, part: shownPart }}
          />
          {#if part.message}{@const content = sentContents.get(part.message.id)}{#if content}<div
                class="sent-message"
                data-passed={(last && (!!text || !!message.proposedPlans?.length)) || undefined}
                data-testid="sent-message"
              >
                {@render prose(content)}
              </div>{/if}{/if}
          <!-- What is under way ends the reply's live work, then what it waits for, with no call of
               its own agent waiting. -->
          {#if last && working && !arriving}{@render workCard()}{/if}
          {#if last && hold && !waitCall}{@render holdCard()}{/if}
          {#if last}{@render outcome()}{/if}
        </div>
      {/if}
    {/each}
  {/if}
</article>

<style>
  /* Opacity only: the chat measures what it holds to keep its place, and a send already
     glides the conversation to the new message. */
  .entering {
    animation: fade-in var(--duration) var(--ease-out);
  }
  /* Quiet below your bubble until hovered or focused; always shown on touch screens. */
  .user-actions {
    margin-top: 4px;
    opacity: 0;
    transition: opacity var(--duration-fast) ease;
  }
  .message.user:hover .user-actions,
  .message.user:focus-within .user-actions {
    opacity: 1;
  }
  @media (hover: none) {
    .user-actions {
      opacity: 1;
    }
  }
  /* A /compact reply is one quiet row between the messages around it. */
  .message.compaction {
    padding: 8px 0 14px;
  }
  /* The idle chat's /compact is told by the row of its reply. */
  .message.absorbed {
    display: none;
  }
  /* A steer is a message of the user's own between two parts of the reply: their bubble at the
     right edge of the conversation, marked as a steer above it. */
  .steer-message {
    position: relative;
    grid-column: 1 / -1;
    justify-self: end;
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 6px;
    max-width: min(86%, 680px * var(--chat-scale));
    /* The reply goes on as far below the bubble as a reply begins below any other message. */
    margin: 14px 0 48px;
  }
  /* The reply goes on below a message its agent sent as far as a reply begins below another. */
  .follows {
    margin-top: 30px;
  }
  /* Nothing of the reply shows above a steer that came before its work. */
  .steer-message:first-child,
  .reply-switch + .steer-message {
    margin-top: 0;
  }
  /* Steers the reply took one after the other stay together. */
  .steer-message + .steer-message {
    margin-top: -24px;
  }
  .steer-message .user-text {
    border-color: var(--accent-border);
  }
  .steer-mark {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--text-muted);
    font-size: var(--text-xs);
    font-weight: 500;
    line-height: 1;
  }
  .steer-mark > :global(svg) {
    color: var(--accent-strong);
  }
  /* Who sent it and when stay for assistive technology, as on the user's other messages. */
  .steer-sender {
    position: absolute;
    width: 1px;
    height: 1px;
    margin: -1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  @media (max-width: 650px) {
    .steer-message {
      max-width: 92%;
    }
  }
  /* The usage limit that stopped a reply follows its open Work history, in place of an error.
     Its words are centred with the button beside them, and its icon stays by their first line. */
  .usage-limit {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 12px;
    margin: 12px 0 4px;
    padding: 10px 13px;
    border: 1px solid var(--warning-border);
    border-radius: var(--radius-lg);
    background: var(--warning-soft);
    font-size: var(--text-sm);
    line-height: var(--leading-normal);
  }
  .usage-limit-line {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    flex: 1 1 calc(220px * var(--text-scale));
    min-width: 0;
  }
  /* A 12px line at this leading is 19.2px tall, so the 15px icon sits 2px down, and further once
     the text is larger, since the line grows faster than the icon. */
  .usage-limit-line > :global(svg) {
    flex-shrink: 0;
    margin-top: calc(9.5px * var(--text-scale) / var(--control-scale) - 7.5px);
    color: var(--warning);
  }
  .usage-limit-text {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .usage-limit-text p {
    margin: 0;
    color: var(--text);
    font-weight: 500;
  }
  .usage-limit-text .usage-limit-continue {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0 10px;
    color: var(--text-muted);
    font-weight: 400;
  }
  .usage-limit > button,
  .cut-off-acts {
    margin-left: auto;
  }
  .cut-off-acts {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  /* A stop the chat went on after, at the end of the reply it cut off. */
  .reply-cut {
    margin: 12px 0 0;
    padding-left: 0;
  }
  /* The message sent once a usage limit reset stands just above the reply it starts. */
  .message.continued {
    padding: 14px 0 0;
    margin-bottom: -6px;
  }
  .message.continued .reply-switch {
    margin: 0;
  }
  /* Each thing a report names takes a line of its own, its icon beside the first. */
  .work-report {
    align-items: flex-start;
  }
  .work-report > :global(svg) {
    flex: none;
    margin-top: calc((1lh - 13px) / 2);
  }
  .ended-chats {
    flex-direction: column;
    align-items: flex-start;
    gap: 4px;
  }
  .ended-chats p {
    display: flex;
    align-items: baseline;
    gap: 8px;
    margin: 0;
  }
  .ended-chats p > :global(svg) {
    flex-shrink: 0;
    align-self: center;
  }
  .ended-chats .text-button {
    padding: 0;
    font-size: inherit;
    white-space: normal;
    text-align: left;
  }
  .work-report span {
    min-width: 0;
    white-space: pre-line;
    overflow-wrap: anywhere;
  }
  .response-extras {
    display: flex;
    flex-wrap: wrap;
    align-items: stretch;
    gap: 8px;
    margin: 16px 0 4px;
  }
  .response-artifacts,
  .response-screens {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    flex: 1 1 auto;
  }
  .screen-open {
    flex: 1 1 auto;
    min-width: 0;
    max-width: 100%;
    justify-content: flex-start;
    text-align: left;
    border-radius: var(--radius-lg);
  }
  .screen-open > :global(svg) {
    flex-shrink: 0;
    color: var(--accent-strong);
  }
  .screen-open span {
    overflow-wrap: anywhere;
    min-width: 0;
  }
  /* A claude.ai artifact opens beside the chat, and from its end in the browser. */
  .published-card {
    display: flex;
    flex: 1 1 auto;
    min-width: 0;
    max-width: 100%;
  }
  .published-card > .screen-open {
    border-radius: var(--radius-lg) 0 0 var(--radius-lg);
  }
  .published-browser {
    flex-shrink: 0;
    margin-left: -1px;
    border-radius: 0 var(--radius-lg) var(--radius-lg) 0;
    padding-inline: 10px;
    color: var(--text-muted);
  }
  .response-artifacts .artifact-card {
    flex: 1 1 auto;
  }
  /* A page the reply showed sits between its paragraphs as a fence's card does. */
  .artifact-placed {
    margin: 14px 0;
  }
  .screen-open small {
    margin-left: auto;
    padding-left: 8px;
    color: var(--text-muted);
    font-size: var(--text-2xs);
    font-weight: 500;
    white-space: nowrap;
  }
  /* The chat that sent a message from another chat, which opens it. */
  .sender-chat {
    font-size: var(--text-base);
    font-weight: 600;
    color: var(--text);
  }
  .sender-chat:hover {
    text-decoration: underline;
  }
  .workflow-avatar {
    display: grid;
    place-items: center;
    color: var(--accent-text);
    background: var(--surface-2);
  }
  .workflow-update {
    max-width: 100%;
    color: var(--text-secondary);
  }
  .workflow-update summary {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    cursor: pointer;
    color: var(--text-muted);
    font-size: var(--text-sm);
  }
  .workflow-update[open] summary {
    margin-bottom: 6px;
  }
</style>
