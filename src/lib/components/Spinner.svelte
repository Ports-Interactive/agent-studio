<script lang="ts">
  // An icon that turns while something is under way. The box around it turns, never the icon
  // itself: browsers animate an SVG element on the window's own thread, which for that draws the
  // whole window again at every frame of the display, and an HTML element beside it, at no cost to
  // the window (found 2026-12-07, docs/standards/performance.md).
  import { LoaderCircle } from '@lucide/svelte';

  let {
    icon: Icon = LoaderCircle,
    size,
    spinning = true,
    label,
    class: className,
  }: {
    icon?: typeof LoaderCircle;
    size: number;
    spinning?: boolean;
    /** What it says to assistive technology, which otherwise passes it over. */
    label?: string;
    class?: string;
  } = $props();
</script>

<i
  class={['spinner', { spinning }, className]}
  role={label ? 'img' : undefined}
  aria-label={label}
  aria-hidden={label ? undefined : 'true'}><Icon {size} aria-hidden="true" /></i
>
