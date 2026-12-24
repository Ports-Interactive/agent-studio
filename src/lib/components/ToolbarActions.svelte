<script lang="ts">
  import type { Snippet } from 'svelte';
  import { Ellipsis } from '@lucide/svelte';
  // `badge`: an action warns of something (an instruction file under Model context, red while one
  // is cut), which the button that folds the actions shows too.
  let {
    children,
    badge = null,
  }: { children: Snippet; badge?: 'warning' | 'danger' | null } = $props();
  let open = $state(false);
  let root: HTMLDivElement;
  let toggle: HTMLButtonElement;
  // The button shows only where the actions are folded into its menu.
  let toggleWidth = $state(0);
  // What an action of the menu opens gives focus back to the button, which stays in sight, but for
  // what opens in the menu itself.
  function chosen(event: MouseEvent) {
    const within = (event.target as Element).closest('[aria-haspopup], .picker-popover');
    if (open && toggleWidth && !within) toggle.focus();
  }
</script>

<svelte:document
  onpointerdown={(event) => {
    if (!root?.contains(event.target as Node)) open = false;
  }}
  onkeydown={(event) => {
    if (event.key === 'Escape') open = false;
  }}
/>
<div class="toolbar-actions" bind:this={root}>
  <button
    class="icon-button mobile-actions-toggle"
    aria-label="Conversation actions"
    aria-expanded={open}
    bind:this={toggle}
    bind:offsetWidth={toggleWidth}
    onclick={() => (open = !open)}
    ><Ellipsis size={21} />{#if badge}<span
        class="actions-badge"
        class:cut={badge === 'danger'}
        aria-hidden="true"
      ></span>{/if}</button
  >
  <div class="action-items" class:open={open && toggleWidth > 0} onclickcapture={chosen}>
    {@render children()}
  </div>
</div>

<style>
  .toolbar-actions {
    position: relative;
    flex-shrink: 0;
  }
  .action-items {
    display: flex;
    gap: 2px;
  }
  .mobile-actions-toggle {
    display: none;
    position: relative;
  }
  .actions-badge {
    position: absolute;
    top: 6px;
    right: 5px;
    width: 7px;
    height: 7px;
    border-radius: var(--radius-full);
    background: var(--warning);
    pointer-events: none;
  }
  .actions-badge.cut {
    background: var(--danger);
  }
  .action-items.open {
    display: grid;
    grid-template-columns: repeat(3, auto);
    position: absolute;
    right: 0;
    top: calc(100% + 6px);
    z-index: 31;
    padding: 6px;
    background: var(--surface-overlay);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-xl);
    box-shadow: var(--shadow-lg);
    animation: fade-in var(--duration-fast) ease;
  }
  @media (max-width: 1100px) {
    .action-items:not(.open) {
      gap: 0;
    }
  }
  /* A narrow chat area keeps the actions in the same menu, at its own size. */
  @container chat-area (max-width: 40em) {
    .mobile-actions-toggle {
      display: flex;
    }
    .action-items:not(.open) {
      display: none;
    }
  }
  /* Larger text takes their room for the settings' names while the chat is wider still. */
  @container chat-area (max-width: 55em) {
    :global(.larger-text) .mobile-actions-toggle {
      display: flex;
    }
    :global(.larger-text) .action-items:not(.open) {
      display: none;
    }
  }
  @media (max-width: 650px) {
    .mobile-actions-toggle {
      display: flex;
      width: 44px;
      height: 44px;
    }
    .action-items:not(.open) {
      display: none;
    }
    .action-items.open {
      grid-template-columns: repeat(3, 44px);
      gap: 4px;
      top: 48px;
    }
    .action-items :global(:is(.icon-button, .picker-trigger)) {
      width: 44px;
      height: 44px;
    }
  }
</style>
