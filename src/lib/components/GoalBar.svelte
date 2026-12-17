<script lang="ts">
  // A Codex chat's goal above its composer, as Codex's own app shows it there: where it stands,
  // its objective and the tokens it used, with Resume goal and Clear goal (src/lib/codex-goals.ts).
  import { Target } from '@lucide/svelte';
  import { goalLabel, goalTokens, resumable, type GoalSnapshot } from '$lib/codex-goals';
  let {
    goal,
    idle,
    resume,
    clear,
  }: {
    goal: GoalSnapshot;
    /** Nothing runs in the chat and it can send: the goal can go on or go. */
    idle: boolean;
    resume: () => void;
    clear: () => void;
  } = $props();
  const label = $derived(goalLabel(goal.status));
</script>

<div class="goal-bar" role="group" aria-label="Goal">
  <Target size={14} aria-hidden="true" />
  <span class="goal-state" class:active={goal.status === 'active'}>{label}</span>
  <span class="goal-objective" title={goal.objective}>{goal.objective}</span>
  <span class="goal-tokens">{goalTokens(goal)}</span>
  {#if idle && resumable(goal)}<button type="button" class="text-button" onclick={resume}
      >Resume goal</button
    >{/if}
  {#if idle}<button type="button" class="text-button" onclick={clear}>Clear goal</button>{/if}
</div>

<style>
  .goal-bar {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    padding: 6px 10px;
    margin-bottom: 6px;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--surface-1);
    color: var(--text-muted);
    font-size: var(--text-sm);
  }
  .goal-state {
    flex: none;
    color: var(--text);
    font-weight: 500;
  }
  .goal-state.active {
    color: var(--accent-text);
  }
  .goal-objective {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .goal-tokens {
    flex: none;
    font-variant-numeric: tabular-nums;
  }
  .goal-bar :global(.text-button) {
    flex: none;
  }
</style>
