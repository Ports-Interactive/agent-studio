<script lang="ts">
  // A chat its usage limit holds back, at the end of its row in the sidebar and on the card of the
  // reply that stopped: paused until the limit resets or you go on with it (requested 2026-12-16,
  // in place of a battery run low). It is solid as the green dot of a chat that finished, whose
  // place it takes, where the outlined icons are of chats at work. The bars are cut out of the
  // disc, so any surface shows through them, and lie on whole pixels at the 14px a row draws it.
  let { size = 14, class: className = '' }: { size?: number; class?: string } = $props();
</script>

<svg class={className} width={size} height={size} viewBox="0 0 14 14" aria-hidden="true"
  ><path
    fill="currentColor"
    fill-rule="evenodd"
    d="M7 .8a6.2 6.2 0 1 0 0 12.4A6.2 6.2 0 0 0 7 .8ZM4 4h2v6H4ZM8 4h2v6H8Z"
  /></svg
>

<style>
  svg {
    flex: none;
    /* It grows with the controls it stands in, as the app's icons do (`.lucide`). */
    zoom: var(--control-scale);
  }
</style>
