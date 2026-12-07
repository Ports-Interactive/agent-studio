<script lang="ts">
  import { Bot, Brain, ChevronDown, FileCode2, Layers, ListChecks, Workflow } from '@lucide/svelte';
  import { SvelteSet } from 'svelte/reactivity';
  import { recall } from '$lib/chat-recall';
  import type { Message, TokenUsage } from '$lib/domain';
  import { formatReplyTime, type ReplyTimeTotal } from '$lib/replies';
  import { changeBase, type ChangeSummary } from '$lib/file-changes';
  import type { BackgroundRun } from '$lib/background-work';
  import type { RunningSubagent } from '$lib/subagents';
  import { planCountText, planProgress } from '$lib/plans';
  import { nativeWorkflowStatus } from '$lib/workflows';
  import { timeReport } from '$lib/time-report';
  import TimeReport from './TimeReport.svelte';
  import FileChanges from './FileChanges.svelte';
  import AccountChanges from './AccountChanges.svelte';
  import { limitRows, limitTotals, shareLabel, type LimitUse } from '$lib/limit-use';
  import PlanPanel from './PlanPanel.svelte';
  import NativeWorkflowPanel from './NativeWorkflowPanel.svelte';
  import BackgroundWork from './BackgroundWork.svelte';
  import RunningSubagents from './RunningSubagents.svelte';
  import RunningReplyTime from './RunningReplyTime.svelte';
  import { money, replyTokens } from '$lib/spend';
  let {
    message,
    timeTotal,
    limitUse,
    earlierUsage,
    ownCost,
    openTimeReport,
    responseChanges,
    chatChanges,
    responseMemory,
    chatMemory,
    folder,
    background = [],
    subagents = [],
    openSubagent,
    openedSubagent,
    scope,
  }: {
    message: Message;
    timeTotal?: ReplyTimeTotal;
    /** How much of each usage limit this reply used, estimated (src/lib/limit-use.ts). */
    limitUse?: readonly LimitUse[];
    /**
     * The usage of the chat's latest earlier reply that reported tokens, which a Codex reply's
     * own count from (src/lib/spend.ts).
     */
    earlierUsage?: TokenUsage;
    /** What a Claude reply cost by itself, where it saved more (src/lib/claude-costs.ts). */
    ownCost?: number;
    /** Opens the chat's time report on this reply. */
    openTimeReport?: () => void;
    /** File edits apart from the agent's memory, of this reply and of the whole chat. */
    responseChanges: ChangeSummary;
    chatChanges: ChangeSummary;
    /** Edits of the agent's memory files, of this reply and of the whole chat. */
    responseMemory: ChangeSummary;
    chatMemory: ChangeSummary;
    folder?: string;
    /** Background work this reply, or a reply it took over, started that still runs. */
    background?: BackgroundRun[];
    /** Sub-agents this reply still runs or waits for. */
    subagents?: RunningSubagent[];
    /** Opens a sub-agent's conversation in the side panel: this reply's, or the reply's named. */
    openSubagent?: (agentId: string, messageId?: string) => void;
    /** The sub-agent whose conversation the side panel shows, and the reply that holds it. */
    openedSubagent?: { messageId: string; agentId: string };
    /** Names the reply within its chat, which recalls the panel the reader left open. */
    scope?: string;
  } = $props();
  // A running reply's row starts with its live elapsed time; a finished reply's with its
  // timing, files and, when it edited them, memories. Plans, workflows, sub-agents and
  // background work follow as compact toggles.
  const running = $derived(message.status === 'running');
  const memories = $derived(responseMemory.files.length);
  // Both cards show paths within the same folder, read once one of them opens.
  const base = $derived(changeBase([...chatChanges.files, ...chatMemory.files], folder));
  const plan = $derived(planProgress(message));
  const workflows = $derived(message.nativeWorkflows?.runs ?? []);
  // One panel opens below the row at a time. Each renders when first opened and then stays,
  // keeping file scope, list expansion and nested disclosures across panel switches.
  const remembered = recall(() => scope);
  const left = remembered.get<string>('expanded') ?? null;
  let expanded = $state<string | null>(left);
  const opened = new SvelteSet<string>(left ? [left] : []);
  function show(section: string | null) {
    expanded = section;
    remembered.set('expanded', section ?? undefined);
  }
  function toggle(section: string) {
    show(expanded === section ? null : section);
    opened.add(section);
  }
  // Close a panel whose toggle is gone, such as background work that has finished.
  $effect(() => {
    const sections = [
      ...(running ? [] : ['usage', 'files', ...(memories ? ['memory'] : [])]),
      ...(plan ? ['plan'] : []),
      ...workflows.map((run) => `workflow:${run.id}`),
      ...(subagents.length ? ['subagents'] : []),
      ...(background.length ? ['background'] : []),
    ];
    if (expanded && !sections.includes(expanded)) show(null);
  });
  const usage = $derived(message.usage);
  // Codex reports its thread's running totals, from which the reply's own are counted.
  const tokens = $derived(replyTokens(message.settings?.provider, usage, earlierUsage));
  // How much of each limit the reply used, estimated: beside its time, and in its panel once
  // that opens.
  const used = $derived(limitTotals(limitUse).filter((limit) => limit.percent > 0));
  const limits = $derived(opened.has('usage') ? limitRows(used) : []);
  // Where this reply's time went, read once its panel opens. The report reads the reply without
  // making it reactive, so what changes it is named here.
  const responseTime = $derived.by(() => {
    void message.durationMs;
    void message.timeSpent?.revision;
    return timeReport([message], { folder });
  });
  const elapsed = $derived(
    message.durationMs == null ? 'Time not recorded' : formatReplyTime(message.durationMs),
  );
  const totalTime = $derived(
    timeTotal?.durationMs == null
      ? 'Not recorded'
      : `${timeTotal.missing ? '≥ ' : ''}${formatReplyTime(timeTotal.durationMs)}`,
  );
  const currency = new Intl.NumberFormat('en-US', {
    style: 'currency',
    currency: 'USD',
    minimumFractionDigits: 2,
    maximumFractionDigits: 6,
  });
  const costUsd = $derived(ownCost ?? usage?.costUsd);
  const cost = $derived(
    costUsd == null
      ? null
      : costUsd > 0 && costUsd < 0.000001
        ? '<$0.000001'
        : currency.format(costUsd),
  );
  // Claude replies saved before costs were reply-scoped hold the CLI's running total.
  const runningTotal = $derived(
    message.settings?.provider === 'claude' && cost != null && usage?.scope !== 'reply',
  );
</script>

<div class="reply-footer">
  <div class="footer-controls">
    {#if running}<RunningReplyTime createdAt={message.createdAt} />{:else}{@render finished()}{/if}
    {#if plan}<button
        type="button"
        class="footer-toggle progress-toggle"
        id={message.id + '-plan-toggle'}
        aria-expanded={expanded === 'plan'}
        aria-controls={message.id + '-plan'}
        title={`${planCountText(plan)}${plan.current ? `: ${plan.current}` : ''}`}
        onclick={() => toggle('plan')}
      >
        <ChevronDown size={13} class="disclosure" aria-hidden="true" />
        <ListChecks size={13} aria-hidden="true" />
        <span class="progress-label">{plan.title}</span><span class="count"
          >{plan.count}/{plan.total}</span
        >{#if plan.current}<span class="current">{plan.current}</span>{/if}
      </button>{/if}
    {#each workflows as run, i (run.id)}<button
        type="button"
        class="footer-toggle progress-toggle"
        id={`${message.id}-workflow-${i}-toggle`}
        aria-expanded={expanded === `workflow:${run.id}`}
        aria-controls={`${message.id}-workflow-${i}`}
        title="Native Claude workflow"
        onclick={() => toggle(`workflow:${run.id}`)}
      >
        <ChevronDown size={13} class="disclosure" aria-hidden="true" />
        <Workflow size={13} aria-hidden="true" />
        <span class="progress-label">{run.name || 'Claude workflow'}</span><span class="count"
          >{nativeWorkflowStatus(run.status, message.status)}</span
        >
      </button>{/each}
    {#if subagents.length}<button
        type="button"
        class="footer-toggle progress-toggle"
        id={message.id + '-subagents-toggle'}
        aria-expanded={expanded === 'subagents'}
        aria-controls={message.id + '-subagents'}
        title={subagents.length === 1
          ? '1 sub-agent running'
          : `${subagents.length} sub-agents running`}
        onclick={() => toggle('subagents')}
      >
        <ChevronDown size={13} class="disclosure" aria-hidden="true" />
        <Bot size={13} aria-hidden="true" />
        <span class="progress-label">Sub-agents</span><span class="count"
          >{subagents.length}</span
        >
      </button>{/if}
    {#if background.length}<button
        type="button"
        class="footer-toggle progress-toggle"
        id={message.id + '-background-toggle'}
        aria-expanded={expanded === 'background'}
        aria-controls={message.id + '-background'}
        title={`${background.length} running in the background`}
        onclick={() => toggle('background')}
      >
        <ChevronDown size={13} class="disclosure" aria-hidden="true" />
        <Layers size={13} aria-hidden="true" />
        <span class="progress-label">Background work</span><span class="count"
          >{background.length}</span
        >
      </button>{/if}
  </div>
  {#if !running}{@render finishedPanels()}{/if}
  {#if plan}<div
      class="progress-panel"
      id={message.id + '-plan'}
      role="region"
      aria-labelledby={message.id + '-plan-toggle'}
      hidden={expanded !== 'plan'}
    >
      {#if opened.has('plan')}<PlanPanel {message} />{/if}
    </div>{/if}
  {#each workflows as run, i (run.id)}<div
      class="progress-panel"
      id={`${message.id}-workflow-${i}`}
      role="region"
      aria-labelledby={`${message.id}-workflow-${i}-toggle`}
      hidden={expanded !== `workflow:${run.id}`}
    >
      {#if opened.has(`workflow:${run.id}`)}<NativeWorkflowPanel {message} {run} />{/if}
    </div>{/each}
  {#if subagents.length}<div
      class="progress-panel"
      id={message.id + '-subagents'}
      role="region"
      aria-labelledby={message.id + '-subagents-toggle'}
      hidden={expanded !== 'subagents'}
    >
      {#if opened.has('subagents')}<RunningSubagents
          agents={subagents}
          replyId={message.id}
          {folder}
          opened={openedSubagent}
          open={(agent) => openSubagent?.(agent.id, agent.messageId)}
        />{/if}
    </div>{/if}
  {#if background.length}<div
      class="progress-panel"
      id={message.id + '-background'}
      role="region"
      aria-labelledby={message.id + '-background-toggle'}
      hidden={expanded !== 'background'}
    >
      {#if opened.has('background')}<BackgroundWork
          runs={background}
          live={expanded === 'background'}
        />{/if}
    </div>{/if}
</div>

{#snippet finished()}
  <button
    type="button"
    class="footer-toggle usage-toggle"
    id={message.id + '-usage-toggle'}
    aria-label="Reply time, usage and cost"
    aria-expanded={expanded === 'usage'}
    aria-controls={message.id + '-usage'}
    onclick={() => toggle('usage')}
  >
    <ChevronDown size={13} class="disclosure" aria-hidden="true" />
    <span class="usage-summary">
      <span>{elapsed}</span>
      {#if timeTotal}<span title="Recorded AI time in this conversation through this reply"
          >{timeTotal.durationMs == null ? 'Total time not recorded' : `${totalTime} total`}</span
        >{/if}
      {#each used as limit (`${limit.account} ${limit.window}`)}<span
          class="limit-share"
          title={`${limit.label} limit used${limit.windows > 1 ? ` across ${limit.windows} windows` : ''}`}
          >{limit.label} {shareLabel(limit.percent)}</span
        >{/each}
    </span>
  </button>
  <button
    type="button"
    class="footer-toggle files-toggle"
    id={message.id + '-files-toggle'}
    aria-expanded={expanded === 'files'}
    aria-controls={message.id + '-files'}
    onclick={() => toggle('files')}
  >
    <ChevronDown size={13} class="disclosure" aria-hidden="true" />
    <FileCode2 size={13} aria-hidden="true" />
    <span>Files edited</span><span class="count"
      >{responseChanges.files.length || (responseChanges.recorded ? '0' : '—')}</span
    >
  </button>
  {#if memories}<button
      type="button"
      class="footer-toggle files-toggle"
      id={message.id + '-memory-toggle'}
      aria-expanded={expanded === 'memory'}
      aria-controls={message.id + '-memory'}
      onclick={() => toggle('memory')}
    >
      <ChevronDown size={13} class="disclosure" aria-hidden="true" />
      <Brain size={13} aria-hidden="true" />
      <span>Memories</span><span class="count">{memories}</span>
    </button>{/if}
{/snippet}

{#snippet finishedPanels()}
  <div
    class="reply-usage"
    id={message.id + '-usage'}
    role="region"
    aria-labelledby={message.id + '-usage-toggle'}
    hidden={expanded !== 'usage'}
  >
    {#if opened.has('usage')}<TimeReport report={responseTime} open={openTimeReport} />{/if}
    <div class="usage-breakdown">
      <dl>
        <div>
          <dt>{usage?.scope === 'session' ? 'Chat input tokens' : 'Input tokens'}</dt>
          <dd>{tokens.input?.toLocaleString() ?? 'Not reported'}</dd>
        </div>
        <div>
          <dt>{usage?.scope === 'session' ? 'Chat output tokens' : 'Output tokens'}</dt>
          <dd>{tokens.output?.toLocaleString() ?? 'Not reported'}</dd>
        </div>
        {#if tokens.cachedInput != null}
          <div>
            <dt>Cached input tokens</dt>
            <dd>{tokens.cachedInput.toLocaleString()}</dd>
          </div>
        {/if}
        {#if tokens.reasoningOutput != null}
          <div>
            <dt>Reasoning tokens</dt>
            <dd>{tokens.reasoningOutput.toLocaleString()}</dd>
          </div>
        {/if}
        {#if message.durationMs != null}
          <div>
            <dt>Elapsed time</dt>
            <dd>{elapsed}</dd>
          </div>
        {/if}
        {#if timeTotal}<div>
            <dt>Total AI time</dt>
            <dd>{totalTime}</dd>
          </div>{/if}
        <div>
          <dt>
            {usage?.scope === 'session'
              ? 'Estimated chat cost (USD)'
              : runningTotal
                ? 'Chat cost so far (USD)'
                : 'Estimated cost (USD)'}
          </dt>
          <dd>{cost ?? 'Not reported'}</dd>
        </div>
        {#if message.settings?.provider === 'codex'}<div>
            <dt>Estimated chat credits</dt>
            <dd>
              {usage?.sessionCredits?.toLocaleString(undefined, { maximumFractionDigits: 6 }) ??
                'Not reported'}
            </dd>
          </div>{/if}
        {#if usage?.sessionCostUsd != null}<div>
            <dt>Estimated native chat cost (USD)</dt>
            <dd>{money(usage.sessionCostUsd)}</dd>
          </div>{/if}
        {#each limits as row (row.key)}<div>
            <dt>{row.label}</dt>
            <dd title={row.title}>{row.value}</dd>
          </div>{/each}
      </dl>
      {#if timeTotal?.missing}<p>
          Timing is missing for {timeTotal.missing}
          {timeTotal.missing === 1 ? 'reply' : 'replies'}.
        </p>{/if}
      {#if usage?.scope === 'session' || runningTotal}<p>
          Chat total so far, not an additional charge.
        </p>{/if}
      <AccountChanges {message} />
    </div>
  </div>
  <div
    id={message.id + '-files'}
    role="region"
    aria-labelledby={message.id + '-files-toggle'}
    hidden={expanded !== 'files'}
  >
    {#if opened.has('files')}
      <FileChanges
        response={responseChanges}
        chat={chatChanges}
        id={message.id}
        {base}
        scope={scope && `${scope}/files`}
      />
    {/if}
  </div>
  {#if memories}<div
      id={message.id + '-memory'}
      role="region"
      aria-labelledby={message.id + '-memory-toggle'}
      hidden={expanded !== 'memory'}
    >
      {#if opened.has('memory')}
        <FileChanges
          memory
          response={responseMemory}
          chat={chatMemory}
          id={message.id + '-memory'}
          {base}
          scope={scope && `${scope}/memory`}
        />
      {/if}
    </div>{/if}
{/snippet}

<style>
  .reply-footer {
    margin-top: 12px;
    min-width: 0;
    color: var(--text-muted);
    font-size: var(--text-xs);
  }
  /* A panel fades in each time its toggle shows it, as a disclosure's content does. */
  .reply-footer > [role='region'] {
    animation: fade-in var(--duration-fast) ease;
  }
  .footer-controls {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 2px 6px;
    margin-left: -6px;
  }
  .footer-toggle {
    display: flex;
    gap: 6px;
    align-items: center;
    min-height: 26px;
    padding: 3px 8px 3px 6px;
    cursor: pointer;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    font: inherit;
    min-width: 0;
    text-align: left;
  }
  .footer-toggle:not(:disabled):hover,
  .footer-toggle[aria-expanded='true'] {
    background: var(--hover);
    color: var(--text);
  }
  .usage-toggle {
    font-variant-numeric: tabular-nums;
  }
  .files-toggle,
  .progress-toggle {
    white-space: nowrap;
  }
  .progress-toggle {
    max-width: 100%;
  }
  .count {
    font-variant-numeric: tabular-nums;
    color: var(--text-secondary);
  }
  .progress-label {
    max-width: 14em;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  /* A running plan names its current step, truncated to keep the row compact. */
  .current {
    min-width: 0;
    max-width: 22em;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--text-faint);
  }
  /* Every panel of the footer, Files edited's included, is as wide as the reply, so whichever
     opens lines up with the others. */
  .progress-panel {
    max-height: 300px;
    overflow: auto;
    margin-top: 6px;
    padding: 10px 14px;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface-1);
    color: var(--text-secondary);
    font-size: var(--text-sm);
  }
  @media (max-width: 600px) {
    .progress-panel {
      max-height: 220px;
    }
    .current {
      display: none;
    }
  }
  .footer-toggle :global(svg) {
    flex-shrink: 0;
  }
  .footer-toggle :global(.disclosure) {
    color: var(--text-faint);
  }
  .footer-toggle[aria-expanded='true'] :global(.disclosure) {
    transform: rotate(180deg);
  }
  .usage-summary {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 10px;
  }
  .usage-summary span {
    white-space: nowrap;
  }
  .usage-summary span + span {
    color: var(--text-faint);
  }
  .usage-breakdown {
    margin-top: 6px;
    padding: 10px 14px;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface-1);
    color: var(--text-muted);
    font-size: var(--text-sm);
    line-height: var(--leading-normal);
  }
  dl {
    margin: 0;
  }
  dl > div {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    gap: 4px 18px;
    padding: 3px 0;
  }
  dl > div + div {
    border-top: 1px solid var(--border);
  }
  dd {
    margin: 0;
    color: var(--text);
    font-variant-numeric: tabular-nums;
  }
  p {
    margin: 8px 0 0;
    font-size: var(--text-xs);
    color: var(--text-muted);
  }
</style>
