<script module lang="ts">
  import { lookOf, presets, type Theme, type ThemeLook } from '$lib/themes';

  // The built-in themes never change, so each is worked out once.
  const builtIn = new Map<string, ThemeLook['shown']>();
  const colorsOf = (theme: Theme) => {
    if (!presets.includes(theme)) return lookOf(theme).shown;
    const shown = builtIn.get(theme.id) ?? lookOf(theme).shown;
    builtIn.set(theme.id, shown);
    return shown;
  };
</script>

<script lang="ts">
  import { radioStep } from '$lib/radio-keys';

  // Themes to choose one from, each drawn as a small window in its own colors.
  let {
    themes,
    value,
    label,
    onchange,
  }: {
    themes: Theme[];
    value: string;
    label: string;
    onchange: (id: string) => void;
  } = $props();
  let group: HTMLDivElement;
  const chosen = $derived(themes.findIndex((theme) => theme.id === value));

  function move(event: KeyboardEvent) {
    const next = radioStep(event.key, chosen, themes.length);
    if (next === undefined) return;
    event.preventDefault();
    onchange(themes[next].id);
    group.querySelectorAll<HTMLElement>('[role="radio"]')[next]?.focus();
  }
</script>

<div class="themes" role="radiogroup" aria-label={label} bind:this={group}>
  {#each themes as theme, index (theme.id)}
    {@const shown = colorsOf(theme)}
    <button
      type="button"
      role="radio"
      class="theme"
      aria-checked={index === chosen}
      tabindex={index === Math.max(0, chosen) ? 0 : -1}
      onclick={() => onchange(theme.id)}
      onkeydown={move}
    >
      <span
        class="window"
        aria-hidden="true"
        style:--ground={shown.background}
        style:--side={shown.sidebar}
        style:--line={shown.muted}
        style:--ink={shown.text}
        style:--bubble={shown.bubble}
        style:--edge={shown.border}
        style:--mark={shown.accent}
        style:--one={shown.keyword}
        style:--two={shown.title}
        style:--three={shown.string}
      >
        <span class="side"><i></i><i></i><i></i></span>
        <span class="chat">
          <b></b>
          <i></i>
          <span class="code"><i></i><i></i><i></i></span>
          <span class="box"><i></i></span>
        </span>
      </span>
      <span class="theme-name" title={theme.name}>{theme.name}</span>
    </button>
  {/each}
</div>

<style>
  .themes {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(calc(98px * var(--text-scale)), 30%), 1fr));
    gap: 12px 10px;
  }
  .theme {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    align-content: start;
    gap: 6px;
    padding: 0;
    border-radius: var(--radius-md);
    color: var(--text-muted);
    font-size: var(--text-xs);
    font-weight: 500;
  }
  .theme[aria-checked='true'] {
    color: var(--text);
  }
  .window {
    display: grid;
    grid-template-columns: 27% minmax(0, 1fr);
    height: 58px;
    overflow: hidden;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-md);
    background: var(--ground);
    transition:
      border-color var(--duration-fast) ease,
      box-shadow var(--duration-fast) ease;
  }
  .theme:hover .window {
    border-color: var(--border-hover);
  }
  .theme[aria-checked='true'] .window {
    border-color: transparent;
    box-shadow:
      0 0 0 1px var(--surface-1),
      0 0 0 3px var(--accent-strong);
  }
  .theme:focus-visible {
    outline: none;
  }
  .theme:focus-visible .window {
    outline: 2px solid var(--focus-ring);
    outline-offset: 4px;
  }
  i,
  b {
    display: block;
    height: 3px;
    border-radius: 2px;
    background: var(--line);
  }
  .side {
    display: flex;
    flex-direction: column;
    gap: 5px;
    padding: 8px 6px;
    background: var(--side);
  }
  .side i {
    opacity: 0.6;
  }
  .side i:first-child {
    width: 70%;
    background: var(--mark);
    opacity: 1;
  }
  .side i:last-child {
    width: 60%;
  }
  .chat {
    display: flex;
    flex-direction: column;
    gap: 5px;
    min-width: 0;
    padding: 7px 8px 6px;
  }
  .chat > b {
    align-self: flex-end;
    width: 46%;
    height: 8px;
    border: 1px solid var(--edge);
    border-radius: 4px 4px 1px 4px;
    background: var(--bubble);
  }
  .chat > i {
    width: 84%;
    background: var(--ink);
    opacity: 0.85;
  }
  .code {
    display: flex;
    gap: 3px;
  }
  .code i {
    width: 22%;
    background: var(--one);
  }
  .code i:nth-child(2) {
    width: 30%;
    background: var(--two);
  }
  .code i:nth-child(3) {
    width: 16%;
    background: var(--three);
  }
  .box {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    height: 11px;
    margin-top: auto;
    padding: 0 2px;
    border: 1px solid var(--edge);
    border-radius: 3px;
  }
  .box i {
    width: 7px;
    height: 5px;
    background: var(--mark);
  }
  .theme-name {
    display: -webkit-box;
    overflow: hidden;
    padding: 0 1px;
    overflow-wrap: anywhere;
    text-align: center;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }
</style>
