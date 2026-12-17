<script lang="ts">
  // The wait of a chat its usage limit holds back, at the end of its row in the sidebar and on the
  // card of the reply that stopped (requested 2026-12-16; the user chose it from six, after a battery
  // run low and a pause): a slice of the disc as large as the share of the wait that is left, gone as
  // the chat goes on or its limit resets. The disc stays whole where nothing says when that is. It is
  // solid as the green dot of a chat that finished, whose place it takes, where the outlined icons
  // are of chats at work.
  import { clock } from '$lib/clock';
  import { limitLeft, type LimitWait } from '$lib/limit-resets';
  let {
    wait,
    size = 14,
    class: className = '',
  }: { wait?: LimitWait; size?: number; class?: string } = $props();
  // In whole percent, so it is drawn again only as it shows. The shared clock ticks for this only
  // while the wait goes on.
  const left = $derived(
    wait ? limitLeft(wait, wait.until > Date.now() ? clock.now : Date.now()) : 100,
  );
</script>

<svg class={className} width={size} height={size} viewBox="0 0 14 14" aria-hidden="true"
  >{#if left === 100}<circle cx="7" cy="7" r="6.2" fill="currentColor" />{:else}<circle
      cx="7"
      cy="7"
      r="6.2"
      fill="currentColor"
      opacity="0.3"
    /><!-- A line as wide as the disc's radius, drawn round half of it from the top, fills a slice.
    --><circle
      class="left"
      cx="7"
      cy="7"
      r="3.1"
      fill="none"
      stroke="currentColor"
      stroke-width="6.2"
      pathLength="100"
      stroke-dasharray={`${left} 100`}
      transform="rotate(-90 7 7)"
    />{/if}</svg
>

<style>
  svg {
    flex: none;
    /* It grows with the controls it stands in, as the app's icons do (`.lucide`). */
    zoom: var(--control-scale);
  }
</style>
