<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import {
    X,
    RefreshCw,
    Search,
    FileText,
    Sparkles,
    Brain,
    Plug,
    Webhook,
    Copy,
    Check,
    TriangleAlert,
  } from '@lucide/svelte';
  import Spinner from './Spinner.svelte';
  import { providers, type ChatSettings, type ChatLocation } from '$lib/domain';
  import { contextCache, managePlugins } from '$lib/transport';
  import PluginManagement from './PluginManagement.svelte';
  import NativeInstructions from './NativeInstructions.svelte';
  import McpManagement from './McpManagement.svelte';
  import {
    contextKey,
    contextStatuses,
    type ContextSnapshot,
    type ContextKind,
  } from '$lib/context';
  import {
    cutText,
    instructionPlace,
    instructionTokens,
    instructionWarnings,
  } from '$lib/instruction-size';
  import {
    dismissInstructionWarnings,
    undismissed,
  } from '$lib/instruction-dismissals.svelte';
  import { formatBytes } from '$lib/tool-output';
  import { compactTokens } from '$lib/usage';

  let {
    conversationId,
    forked = false,
    settings,
    location,
    modelName,
    accountName,
    computerName,
    close,
    useSkill,
    running = false,
    inspected,
    contextWindow,
  }: {
    conversationId?: string;
    forked?: boolean;
    settings: ChatSettings;
    location?: ChatLocation;
    modelName: string;
    accountName: string;
    computerName: string;
    close: () => void;
    useSkill: (name: string, path: string) => void;
    running?: boolean;
    /** Each snapshot this window reads, by its selection's key, for the toolbar's warning badge. */
    inspected?: (key: string, snapshot: ContextSnapshot) => void;
    /** The selected model's context window, which sets what Claude reads of a scoped rule. */
    contextWindow?: number;
  } = $props();
  let snapshot = $state<ContextSnapshot>();
  let error = $state('');
  let loading = $state(false);
  let category = $state<ContextKind | 'native' | 'plugins'>('instructions');
  let changingSkill = $state('');
  let search = $state('');
  let refresh = $state(0);
  let copied = $state('');
  let closeButton: HTMLButtonElement;
  const selectionKey = $derived(contextKey({ ...settings, conversationId, forked }, location));
  const categories = [
    { id: 'instructions', name: 'Instructions', icon: FileText },
    { id: 'native', name: 'Native prompt', icon: FileText },
    { id: 'skills', name: 'Skills', icon: Sparkles },
    { id: 'plugins', name: 'Plugins', icon: Plug },
    { id: 'memories', name: 'Memories', icon: Brain },
    { id: 'mcps', name: 'MCPs', icon: Plug },
    { id: 'hooks', name: 'Hooks', icon: Webhook },
  ] as const;
  const entries = $derived((snapshot?.entries ?? []).filter((e) => e.kind === category));
  // Large instruction files, until the reader dismisses them (src/lib/instruction-size.ts).
  const warnings = $derived(
    undismissed(
      instructionWarnings(
        snapshot,
        instructionPlace(settings.connectionId, location),
        contextWindow,
      ),
    ),
  );
  const cut = $derived(warnings.some((w) => w.cut));
  const filtered = $derived(
    entries.filter((e) =>
      `${e.name} ${e.path} ${e.scope} ${contextStatuses[e.status]} ${e.detail}`
        .toLowerCase()
        .includes(search.toLowerCase()),
    ),
  );
  onMount(() => {
    const previous = document.activeElement as HTMLElement | null;
    closeButton.focus();
    const changed = () => refresh++;
    window.addEventListener('studio-skills-changed', changed);
    return () => {
      window.removeEventListener('studio-skills-changed', changed);
      if (previous?.isConnected) previous.focus();
    };
  });
  $effect(() => {
    selectionKey;
    refresh;
    let cancelled = false;
    untrack(() => {
      const selected = {
        provider: settings.provider,
        model: settings.model,
        connectionId: settings.connectionId,
        conversationId,
        forked,
      };
      const folder = location;
      const key = selectionKey;
      snapshot = contextCache.peek(selected, folder);
      error = '';
      loading = true;
      contextCache
        .refresh(selected, folder)
        .then((value) => {
          if (!cancelled) snapshot = value;
          inspected?.(key, value);
        })
        .catch((e) => {
          if (!cancelled) error = String(e);
        })
        .finally(() => {
          if (!cancelled) loading = false;
        });
    });
    return () => {
      cancelled = true;
    };
  });
  async function copyPath(path: string) {
    try {
      await navigator.clipboard.writeText(path);
      copied = path;
    } catch {
      error = 'Could not copy the path. Select the path text to copy it manually.';
    }
  }
  async function toggleSkill(path: string, enabled: boolean) {
    changingSkill = path;
    error = '';
    const selected = selectionKey;
    try {
      await managePlugins(settings, conversationId, location, { kind: 'skill', path, enabled });
    } catch (e) {
      if (selectionKey === selected) error = String(e);
    } finally {
      if (selectionKey === selected) changingSkill = '';
    }
  }
</script>

<div class="modal-backdrop" role="presentation">
  <div
    class="modal context-modal"
    role="dialog"
    aria-modal="true"
    aria-labelledby="context-title"
    tabindex="-1"
  >
    <header>
      <div>
        <span class="eyebrow">{providers[settings.provider].name} · {modelName}</span>
        <h2 id="context-title">Model context</h2>
      </div>
      <button
        bind:this={closeButton}
        class="icon-button"
        onclick={close}
        aria-label="Close model context"><X size={20} /></button
      >
    </header>
    <div class="context-body">
      <div class="context-location">
        <strong>{computerName} · {accountName}</strong>
        <span>{snapshot?.execution ?? providers[settings.provider].name}</span>
        <code>{snapshot?.folder ?? location?.path ?? 'Isolated conversation folder'}</code>
        {#if snapshot}<span class="context-profile">Profile: <code>{snapshot.profile}</code></span
          >{/if}
      </div>
      {#if warnings.length}
        <section
          class="instruction-warning"
          class:cut
          aria-labelledby="instruction-warning-title"
        >
          <div class="instruction-warning-head">
            <TriangleAlert size={16} aria-hidden="true" /><strong id="instruction-warning-title"
              >{cut ? 'Instruction files cut' : 'Large instruction files'}</strong
            >{#if warnings.some((w) => !w.cut)}<button
                class="text-button"
                onclick={() => dismissInstructionWarnings(warnings)}>Dismiss</button
              >{/if}
          </div>
          <ul>
            {#each warnings as warning (warning.key)}
              <li title={warning.path}>
                <code>{warning.name}</code><span
                  >{formatBytes(warning.bytes)} · ≈{compactTokens(instructionTokens(warning.chars))}
                  tokens</span
                >{#if warning.cut}<span class="cut-note">{cutText(warning.cut)}</span>{/if}
              </li>
            {/each}
          </ul>
          <p>
            {cut
              ? 'What is past a limit never reaches the model.'
              : "Sent with every request, they fill the model's context."}
          </p>
        </section>
      {/if}
      {#if settings.instructions.trim()}
        <details class="context-custom">
          <summary>Conversation instructions</summary>
          <pre>{settings.instructions}</pre>
        </details>
      {/if}
      <div class="context-categories" aria-label="Context categories">
        {#each categories as tab}
          <button
            class:active={category === tab.id}
            aria-pressed={category === tab.id}
            onclick={() => {
              category = tab.id;
              search = '';
            }}
          >
            <tab.icon size={15} />{tab.name}{#if tab.id !== 'native' && tab.id !== 'plugins'}<span
                >{snapshot ? snapshot.entries.filter((e) => e.kind === tab.id).length : '—'}</span
              >{/if}
          </button>
        {/each}
      </div>
      {#if category !== 'native'}<div class="context-search">
          <Search size={15} aria-hidden="true" /><input
            aria-label="Filter context sources"
            placeholder="Filter by name, path, or scope…"
            bind:value={search}
          />
          <button
            class="icon-button"
            disabled={loading}
            onclick={() => refresh++}
            aria-label="Refresh model context"
            title="Refresh model context"
            ><Spinner icon={RefreshCw} size={15} spinning={loading} /></button
          >
        </div>{/if}
      {#if error && category !== 'native'}<p class="error-banner" role="alert">{error}</p>{/if}
      <div class="context-entries" aria-busy={category !== 'native' && loading}>
        {#if category === 'native'}
          <NativeInstructions {conversationId} {settings} />
        {:else if category === 'plugins'}
          {#key selectionKey}<PluginManagement
              {settings}
              {conversationId}
              {location}
              {running}
              {search}
              changed={() => refresh++}
            />{/key}
        {:else if category === 'mcps'}
          <McpManagement
            {settings}
            {conversationId}
            {location}
            {entries}
            {search}
            {running}
            changed={() => refresh++}
          />
        {:else}
          {#if loading && !snapshot}<p class="context-empty" role="status">
              Inspecting the selected CLI profile…
            </p>
          {:else if snapshot && !filtered.length}<p class="context-empty">
              {search
                ? 'No sources match this filter.'
                : category === 'hooks' && settings.provider === 'gemini'
                  ? 'Unavailable for this agent.'
                  : `No ${category} found.`}
            </p>
          {:else}
            {#each filtered as entry (entry.kind + entry.path + entry.name)}
              <article class="context-entry">
                <div class="context-entry-title">
                  <strong>{entry.name}</strong><span class="context-scope">{entry.scope}</span
                  >{#if entry.kind === 'instructions' && entry.bytes !== undefined}<span
                      class="context-size">{formatBytes(entry.bytes)}</span
                    >{/if}<span
                    class="context-status"
                    class:reported={entry.status === 'reported'}
                    >{contextStatuses[entry.status]}</span
                  >
                </div>
                {#if entry.kind !== 'mcps'}<div class="context-path">
                    <code>{entry.path}</code><button
                      class="icon-button"
                      aria-label={`Copy path for ${entry.name}`}
                      title="Copy path"
                      onclick={() => copyPath(entry.path)}
                      >{#if copied === entry.path}<Check size={14} />{:else}<Copy
                          size={14}
                        />{/if}</button
                    >
                  </div>{/if}
                {#if entry.detail}<p>{entry.detail}</p>{/if}
                {#if entry.kind === 'skills' && settings.provider !== 'gemini'}
                  {#if settings.provider === 'codex' && ['reported', 'disabled'].includes(entry.status)}
                    <button
                      class="text-button"
                      disabled={running || loading || !!changingSkill}
                      aria-label={`${entry.status === 'disabled' ? 'Enable' : 'Disable'} skill ${entry.name}`}
                      onclick={() => toggleSkill(entry.path, entry.status === 'disabled')}
                    >
                      {changingSkill === entry.path
                        ? 'Saving…'
                        : entry.status === 'disabled'
                          ? 'Enable'
                          : 'Disable'}
                    </button>
                  {/if}
                  <button
                    class="text-button"
                    disabled={entry.status === 'disabled'}
                    aria-label={`Use skill ${entry.name}`}
                    title={entry.status === 'disabled'
                      ? 'Disabled in the selected CLI profile'
                      : 'Add this skill to your next message'}
                    onclick={() => useSkill(entry.name, entry.path)}
                    ><Sparkles size={13} />Use in next message</button
                  >
                {/if}
              </article>
            {/each}
          {/if}
        {/if}
      </div>
      {#if snapshot && category !== 'native'}
        <div class="context-notes">
          {#if snapshot.truncated}<p role="status">List truncated; more sources may exist.</p>{/if}
          {#each snapshot.notes as note}<p>{note}</p>{/each}
        </div>
      {/if}
    </div>
    {#if snapshot || category === 'native'}
      <footer>
        {#if category !== 'native' && snapshot}
          <span
            >Checked {new Date(snapshot.checkedAt).toLocaleTimeString([], {
              hour: '2-digit',
              minute: '2-digit',
            })}
            <span role="status"
              >{loading ? '· Updating…' : error ? '· Showing last saved result' : ''}</span
            ></span
          >{/if}<button class="secondary" onclick={close}>Done</button>
      </footer>
    {/if}
  </div>
</div>

<style>
  .context-modal {
    width: min(840px * var(--page-scale), 100%);
    height: min(800px * var(--page-scale), 100%);
    max-height: 100%;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    padding: 22px 24px 20px;
  }
  .context-modal > header,
  .context-modal > footer {
    flex-shrink: 0;
  }
  .context-body {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
    overflow: hidden;
  }
  .context-body > * {
    flex-shrink: 0;
  }
  .context-modal header {
    margin-bottom: 12px;
  }
  .context-location {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 12px;
    font-size: var(--text-sm);
    padding: 10px 12px;
    background: var(--hover);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
  }
  .context-location > strong {
    color: var(--text);
    font-weight: 600;
  }
  .context-location > span {
    color: var(--text-muted);
  }
  .context-location > code,
  .context-profile {
    flex-basis: 100%;
  }
  code {
    overflow-wrap: anywhere;
    white-space: pre-wrap;
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }
  .context-custom {
    margin-top: 14px;
    font-size: var(--text-sm);
  }
  .instruction-warning {
    margin-top: 12px;
    padding: 10px 12px;
    font-size: var(--text-sm);
    background: var(--warning-soft);
    border: 1px solid var(--warning-border);
    border-radius: var(--radius-lg);
  }
  .instruction-warning.cut {
    background: var(--danger-soft);
    border-color: var(--danger-border);
  }
  .instruction-warning-head {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--warning);
  }
  .instruction-warning.cut .instruction-warning-head,
  .cut-note {
    color: var(--danger);
  }
  .instruction-warning-head strong {
    color: var(--text);
    font-weight: 600;
  }
  .instruction-warning-head button {
    margin-left: auto;
  }
  .instruction-warning ul {
    margin: 6px 0 0;
    padding: 0 0 0 24px;
    list-style: none;
  }
  .instruction-warning li {
    display: flex;
    flex-wrap: wrap;
    gap: 2px 8px;
    color: var(--text-secondary);
  }
  .instruction-warning li code {
    font-size: var(--text-sm);
    color: var(--text);
  }
  .instruction-warning p {
    margin: 4px 0 0 24px;
    color: var(--text-muted);
    font-size: var(--text-xs);
  }
  .context-size {
    font-size: var(--text-xs);
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }
  summary {
    cursor: pointer;
    color: var(--text-secondary);
    font-weight: 500;
  }
  pre {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    font: inherit;
    line-height: var(--leading-normal);
    padding: 12px;
    margin: 8px 0 0;
    background: var(--code-bg);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    max-height: 180px;
    overflow: auto;
  }
  .context-categories {
    display: flex;
    flex-wrap: wrap;
    margin-top: 16px;
    gap: 2px;
    border-bottom: 1px solid var(--border);
  }
  .context-categories button {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-bottom: -1px;
    padding: 9px 10px 10px;
    font-size: var(--text-sm);
    font-weight: 500;
    color: var(--text-muted);
    border-bottom: 2px solid transparent;
    border-radius: 0;
  }
  .context-categories button:not(:disabled):hover {
    color: var(--text);
  }
  .context-categories button.active {
    color: var(--text);
    border-bottom-color: var(--accent-strong);
  }
  .context-categories button span {
    min-width: calc(18px * var(--text-scale));
    padding: 0 5px;
    border-radius: var(--radius-full);
    background: var(--hover);
    color: var(--text-muted);
    font-size: var(--text-2xs);
    line-height: calc(16px * var(--text-scale));
    text-align: center;
    font-variant-numeric: tabular-nums;
  }
  .context-search {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 14px 0 4px;
    color: var(--text-muted);
  }
  .context-search input {
    width: 100%;
  }
  .context-body > .context-entries {
    flex: 1;
    min-height: 0;
    overflow: auto;
    scrollbar-gutter: stable;
  }
  .context-entry {
    border-bottom: 1px solid var(--border);
    padding: 12px 2px;
  }
  .context-entry-title {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    font-size: var(--text-base);
  }
  .context-entry-title strong {
    color: var(--text);
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .context-scope {
    padding: 0 7px;
    border-radius: var(--radius-full);
    background: var(--hover);
    font-size: var(--text-2xs);
    font-weight: 500;
    line-height: calc(17px * var(--text-scale));
    color: var(--text-muted);
  }
  .context-status {
    margin-left: auto;
    font-size: var(--text-xs);
    font-weight: 500;
    color: var(--text-muted);
  }
  .context-status.reported {
    color: var(--success);
  }
  .context-path {
    display: flex;
    gap: 8px;
    align-items: center;
    margin-top: 4px;
  }
  .context-path code {
    flex: 1;
  }
  .context-path button {
    flex-shrink: 0;
    width: var(--control-sm);
    height: var(--control-sm);
  }
  .context-entry p {
    margin: 2px 25px 0 0;
    color: var(--text-muted);
    font-size: var(--text-xs);
    line-height: var(--leading-normal);
  }
  .context-empty {
    padding: 28px 4px;
    color: var(--text-muted);
    font-size: var(--text-base);
    line-height: var(--leading-normal);
  }
  .context-notes {
    margin-top: 12px;
  }
  .context-notes p {
    color: var(--text-muted);
    font-size: var(--text-xs);
    line-height: var(--leading-normal);
    margin: 4px 0;
  }
  .context-modal footer {
    align-items: center;
    padding-top: 14px;
    margin-top: 14px;
  }
  footer span {
    margin-right: auto;
    font-size: var(--text-xs);
    color: var(--text-muted);
  }
  @media (max-width: 700px), (max-height: 700px) {
    .context-body {
      overflow: auto;
      scrollbar-gutter: stable;
    }
    .context-body > .context-entries {
      flex: none;
      overflow: visible;
    }
  }
  @media (max-width: 700px) {
    .context-modal {
      padding: 18px;
    }
    .context-categories {
      gap: 0;
    }
    .context-categories button {
      padding: 9px 8px 10px;
    }
  }
  @media (max-width: 360px) {
    .context-categories button {
      flex: 1;
      gap: 4px;
      padding: 9px 4px 10px;
      font-size: var(--text-xs);
    }
  }
</style>
