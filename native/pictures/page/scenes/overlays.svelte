<script module lang="ts">
  export const measures = {
    dialog: 'dialog[open]',
    menu: '.conversation-context-menu:popover-open',
    'menu/pin': '.conversation-context-menu button:nth-of-type(2)',
  };
</script>

<script lang="ts">
  import ConnectionDialog from '$lib/components/ConnectionDialog.svelte';
  import ConversationContextMenu from '$lib/components/ConversationContextMenu.svelte';
  let open = $state(false);
  let menu = $state<{ x: number; y: number; trigger: HTMLElement }>();
</script>

<p class="under">
  Behind the dialog lies the window, blurred and dimmed: text, <b>bold text</b> and a
  <mark>marked</mark> word.
</p>
<button
  class="secondary"
  data-measure="open"
  style:left="24px"
  style:top="120px"
  onclick={() => (open = true)}>Rename account</button
>
<button
  class="secondary"
  data-measure="more"
  style:left="200px"
  style:top="120px"
  onclick={(event) => (menu = { x: 200, y: 160, trigger: event.currentTarget })}>More</button
>
{#if open}<ConnectionDialog title="Rename account" close={() => (open = false)}>
    <p>The name shows wherever this account does.</p>
    <div class="dialog-actions" style:margin-top="18px">
      <button class="secondary" type="button" onclick={() => (open = false)}>Cancel</button>
      <button class="primary" type="button" data-measure="save">Save</button>
    </div>
  </ConnectionDialog>{/if}
{#if menu}<ConversationContextMenu
    x={menu.x}
    y={menu.y}
    trigger={menu.trigger}
    name="A chat"
    close={() => (menu = undefined)}
    snooze={() => {}}
    pin={() => {}}
    remove={() => {}}
    removeLabel="Move to history"
  />{/if}

<style>
  .under {
    position: absolute;
    left: 24px;
    top: 24px;
    width: 640px;
    font-size: 20px;
    color: var(--text);
  }
  mark {
    background: var(--accent);
    color: var(--accent-fg);
  }
  button.secondary[data-measure] {
    position: absolute;
  }
</style>
