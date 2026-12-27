<script module lang="ts">
  import type { InstalledFont } from '$lib/fonts';

  // This device's fonts as this window last read them; opening Settings reads them again.
  let installed = $state.raw<InstalledFont[]>([]);
</script>

<script lang="ts">
  import { onMount, tick } from 'svelte';
  import {
    Check,
    ChevronRight,
    Copy,
    CopyPlus,
    Import,
    Monitor,
    Moon,
    Palette,
    Sun,
    Trash2,
  } from '@lucide/svelte';
  import AppearanceSample from './AppearanceSample.svelte';
  import ChoicePicker from './ChoicePicker.svelte';
  import ColorPicker from './ColorPicker.svelte';
  import NumberStepper from './NumberStepper.svelte';
  import SegmentedChoice from './SegmentedChoice.svelte';
  import ThemePicker from './ThemePicker.svelte';
  import ValueSlider from './ValueSlider.svelte';
  import {
    appearance,
    changeAppearance,
    setThemePreference,
    type ThemePreference,
  } from '$lib/appearance.svelte';
  import {
    addTheme,
    changedAppearance,
    copyTheme,
    defaultAppearance,
    editTheme,
    isOwn,
    removeTheme,
    textRoles,
    textSizes,
    themeFor,
    zoomSteps,
    type AppearanceSettings,
    type ResourceMeters,
    type AtWork,
    type SubchatsShown,
  } from '$lib/appearance-settings';
  import {
    fontChoices,
    fontName,
    fontStack,
    hasFont,
    measuredFonts,
    measureText,
    type TextRole,
  } from '$lib/fonts';
  import {
    accents,
    otherColors,
    presets,
    presetTheme,
    readThemeText,
    themeText,
    type ColorKey,
    type OtherColor,
    type ThemeMode,
  } from '$lib/themes';
  import { desktop, installedFonts } from '$lib/transport';

  const preferences: { id: ThemePreference; name: string; icon: typeof Moon }[] = [
    { id: 'dark', name: 'Dark', icon: Moon },
    { id: 'light', name: 'Light', icon: Sun },
    { id: 'system', name: 'System', icon: Monitor },
  ];
  const mainColors: [ColorKey, string][] = [
    ['accent', 'Accent'],
    ['background', 'Background'],
    ['sidebar', 'Sidebar'],
    ['text', 'Text'],
  ];
  const moreColors: { name: string; colors: [OtherColor, string][] }[] = [
    {
      name: 'Surfaces',
      colors: [
        ['surface', 'Cards'],
        ['border', 'Lines'],
        ['bubble', 'Your messages'],
        ['code', 'Code'],
      ],
    },
    {
      name: 'Text',
      colors: [
        ['secondary', 'Secondary'],
        ['muted', 'Muted'],
      ],
    },
    {
      name: 'Status',
      colors: [
        ['success', 'Success'],
        ['warning', 'Warning'],
        ['danger', 'Error'],
        ['info', 'Info'],
      ],
    },
    {
      name: 'Code',
      colors: [
        ['keyword', 'Keywords'],
        ['string', 'Strings'],
        ['number', 'Numbers'],
        ['title', 'Functions'],
        ['type', 'Types'],
        ['comment', 'Comments'],
      ],
    },
  ];
  const roleNames: Record<TextRole, string> = {
    interface: 'Interface',
    chat: 'Chat',
    code: 'Code',
  };
  const chatWidths = [
    { id: 680, name: 'Narrow' },
    { id: defaultAppearance.chatWidth, name: 'Default' },
    { id: 1080, name: 'Wide' },
    { id: 0, name: 'Full' },
  ];
  const meterStyles: { id: ResourceMeters; name: string }[] = [
    { id: 'bars', name: 'Full' },
    { id: 'compact', name: 'Compact' },
    { id: 'button', name: 'Button' },
    { id: 'off', name: 'Off' },
  ];
  const subchatsShown: { id: SubchatsShown; name: string }[] = [
    { id: 'all', name: 'All' },
    { id: 'workflows', name: 'Chats' },
    { id: 'off', name: 'Off' },
  ];
  const greys: { id: AtWork; name: string }[] = [
    { id: 'off', name: 'Off' },
    { id: 'little', name: 'A little' },
    { id: 'medium', name: 'Medium' },
    { id: 'lot', name: 'A lot' },
  ];
  const cornerSizes = [
    { id: 0, name: 'Square' },
    { id: 0.5, name: 'Subtle' },
    { id: 1, name: 'Default' },
    { id: 1.5, name: 'Round' },
  ];

  const settings = $derived(appearance.settings);
  const mode = $derived(appearance.mode);
  /** The theme that shows now, which Colors edits. */
  const theme = $derived(themeFor(settings, mode));
  const mine = $derived(isOwn(settings, theme.id));
  const changed = $derived(changedAppearance(settings));
  const textKeys = ['fonts', 'sizes', 'lineSpacing', 'ligatures'] as const;
  const layoutKeys = [
    'chatWidth',
    'corners',
    'zoom',
    'sidebarMotion',
    'resourceMeters',
    'subchats',
    'atWork',
    'fadedIcons',
    'colouredRows',
  ] as const;
  const differs = (keys: readonly (keyof AppearanceSettings)[]) =>
    keys.some((key) => key in changed);
  const modes = $derived<ThemeMode[]>(
    appearance.preference === 'system' ? ['dark', 'light'] : [appearance.preference],
  );
  const themesOf = (of: ThemeMode) => [
    ...presets.filter((each) => each.mode === of),
    ...settings.own.filter((each) => each.mode === of),
  ];

  const change = (values: Partial<AppearanceSettings>) =>
    changeAppearance((current) => ({ ...current, ...values }));
  const edit = (values: Parameters<typeof editTheme>[2]) =>
    changeAppearance((current) => editTheme(current, appearance.mode, values, crypto.randomUUID()));
  function reset(keys: readonly (keyof AppearanceSettings)[]) {
    change(Object.fromEntries(keys.map((key) => [key, defaultAppearance[key]])));
  }

  /** The color one of the user's own themes began with, where it was changed since. */
  function changedFrom(key: ColorKey): { color: string | undefined } | undefined {
    if (!mine) return;
    const first = presetTheme(theme.from)?.colors[key];
    const optional = (otherColors as readonly string[]).includes(key);
    return theme.colors[key] !== first && (first || optional) ? { color: first } : undefined;
  }

  // Names are typed freely and applied once the field is left.
  function rename(input: HTMLInputElement) {
    const name = input.value.trim();
    if (name && name !== theme.name) edit({ name });
    input.value = name || theme.name;
  }

  let copied = $state<'done' | 'failed'>();
  let copiedTimer: ReturnType<typeof setTimeout> | undefined;
  async function copyText() {
    clearTimeout(copiedTimer);
    try {
      await navigator.clipboard.writeText(themeText(theme));
      copied = 'done';
    } catch {
      copied = 'failed';
    }
    copiedTimer = setTimeout(() => (copied = undefined), 1600);
  }

  let deleting = $state<string>();
  // Another theme on screen ends the question, however it came to show.
  $effect.pre(() => {
    if (deleting !== theme.id) deleting = undefined;
  });
  let deleteButton = $state<HTMLButtonElement>();
  let nameInput = $state<HTMLInputElement>();
  let themesBox: HTMLDivElement;
  function remove() {
    const id = deleting;
    deleting = undefined;
    if (!id) return;
    changeAppearance((current) => removeTheme(current, id), { fade: true });
    focusTheme(mode);
  }
  /** Focus goes to the theme chosen for an appearance once what held it is gone. */
  function focusTheme(of: ThemeMode) {
    void tick().then(() =>
      themesBox.querySelector<HTMLElement>(`[data-mode="${of}"] [aria-checked="true"]`)?.focus(),
    );
  }

  let importing = $state(false);
  let importText = $state('');
  let importError = $state(false);
  let importButton = $state<HTMLButtonElement>();
  function cancelImport() {
    importing = false;
    void tick().then(() => importButton?.focus());
  }
  function importTheme() {
    const pasted = readThemeText(importText);
    importError = !pasted;
    if (!pasted) return;
    importing = false;
    importText = '';
    changeAppearance((current) => addTheme(current, pasted, crypto.randomUUID()), { fade: true });
    // The theme shows at once, in its own appearance.
    if (appearance.preference !== 'system') setThemePreference(pasted.mode);
    focusTheme(pasted.mode);
  }

  const fontOptions = (role: TextRole) => {
    const choices = fontChoices(role, installed).map(({ family, name }) => ({ id: family, name }));
    const family = settings.fonts[role];
    // One typed by hand, or of another device, stays a choice.
    return choices.some((option) => option.id === family)
      ? choices
      : [...choices, { id: family, name: fontName(family, role) }];
  };
  const typedFont = (text: string) => ({
    id: text,
    name: text,
    ...(hasFont(text, measureText()) ? {} : { detail: 'Not installed' }),
  });
  const setFont = (role: TextRole, family: string) =>
    change({ fonts: { ...settings.fonts, [role]: family } });
  const setSize = (role: TextRole, size: number) =>
    change({ sizes: { ...settings.sizes, [role]: size } });

  onMount(() => {
    let disposed = false;
    // Where the app cannot list them, as in a browser, the ones worth looking for are measured.
    const read = desktop() ? installedFonts() : Promise.reject();
    read
      .catch(() => measuredFonts(measureText()))
      .then((fonts) => {
        if (!disposed) installed = fonts;
      });
    return () => {
      disposed = true;
      clearTimeout(copiedTimer);
    };
  });

  // The sample stands beside the controls while both have room, and above them otherwise.
  let width = $state(0);
  const beside = $derived(width >= 640 * appearance.textScale);
</script>

<section aria-labelledby="appearance-heading">
  <h2 id="appearance-heading"><Palette size={18} />Appearance</h2>

  <div class="preference">
    <SegmentedChoice
      label="Theme"
      options={preferences}
      value={appearance.preference}
      onchange={setThemePreference}
    />
  </div>

  <div class="theme-lists" bind:this={themesBox}>
    {#each modes as each (each)}
      <div data-mode={each}>
        {#if modes.length > 1}<h3>{each === 'dark' ? 'Dark' : 'Light'}</h3>{/if}
        <ThemePicker
          label={each === 'dark' ? 'Dark theme' : 'Light theme'}
          themes={themesOf(each)}
          value={themeFor(settings, each).id}
          onchange={(id) =>
            changeAppearance(
              (current) => ({ ...current, themes: { ...current.themes, [each]: id } }),
              { fade: each === mode },
            )}
        />
      </div>
    {/each}
  </div>
  {#if importing}
    <form
      class="import"
      onsubmit={(event) => {
        event.preventDefault();
        importTheme();
      }}
    >
      <!-- svelte-ignore a11y_autofocus -->
      <textarea
        autofocus
        rows="5"
        spellcheck="false"
        aria-label="Theme to import"
        placeholder="Paste a copied theme"
        aria-invalid={importError}
        bind:value={importText}
        oninput={() => (importError = false)}
        onkeydown={(event) => {
          if (event.key !== 'Escape') return;
          event.stopPropagation();
          cancelImport();
        }}></textarea>
      {#if importError}<p role="alert">This is not a theme.</p>{/if}
      <div class="import-actions">
        <button type="submit" class="primary" disabled={!importText.trim()}>Import</button>
        <button type="button" class="secondary" onclick={cancelImport}>Cancel</button>
      </div>
    </form>
  {:else}
    <button
      bind:this={importButton}
      type="button"
      class="text-button import-open"
      onclick={() => {
        importing = true;
        importError = false;
      }}><Import size={14} />Import theme</button
    >
  {/if}

  <div class="detail" class:beside bind:clientWidth={width}>
    <div class="controls">
      <div class="group" role="group" aria-labelledby="appearance-colors">
        <div class="group-heading">
          <h3 id="appearance-colors">Colors</h3>
          {#if mine}<input
              bind:this={nameInput}
              class="theme-title"
              type="text"
              aria-label="Theme name"
              autocomplete="off"
              spellcheck="false"
              value={theme.name}
              onchange={(event) => rename(event.currentTarget)}
              onkeydown={(event) => {
                if (event.key === 'Enter' && !event.isComposing) event.currentTarget.blur();
              }}
            />{:else}<span class="theme-title">{theme.name}</span>{/if}
          <button
            type="button"
            class="icon-button"
            aria-label="Duplicate theme"
            title="Duplicate"
            onclick={async () => {
              changeAppearance((current) =>
                copyTheme(current, appearance.mode, crypto.randomUUID()),
              );
              await tick();
              nameInput?.focus();
              nameInput?.select();
            }}><CopyPlus size={15} /></button
          >
          <button
            type="button"
            class="icon-button"
            class:copied={copied === 'done'}
            aria-label="Copy theme as text"
            title={copied === 'done'
              ? 'Copied'
              : copied === 'failed'
                ? 'Could not copy'
                : 'Copy as text'}
            onclick={copyText}
            >{#if copied === 'done'}<Check size={15} />{:else}<Copy size={15} />{/if}</button
          >
          {#if mine}<button
              bind:this={deleteButton}
              type="button"
              class="icon-button"
              aria-label="Delete theme"
              title="Delete"
              onclick={() => (deleting = theme.id)}><Trash2 size={15} /></button
            >{/if}
        </div>
        <span class="visually-hidden" role="status"
          >{copied === 'done' ? 'Copied' : copied === 'failed' ? 'Could not copy' : ''}</span
        >
        {#if mine && deleting}
          <div class="confirm" role="group" aria-label="Confirm theme deletion">
            <p>Delete “{theme.name}”?</p>
            <button
              type="button"
              class="secondary"
              onclick={() => {
                deleting = undefined;
                deleteButton?.focus();
              }}>Cancel</button
            >
            <button type="button" class="danger" onclick={remove}>Delete</button>
          </div>
        {/if}
        <div class="wells">
          {#each mainColors as [key, name] (key)}{@render well(key, name, false)}{/each}
        </div>
        <div class="row contrast">
          <span class="row-name">Contrast</span>
          <ValueSlider
            label="Contrast"
            value={theme.contrast ?? 0}
            least={-1}
            most={1}
            step={0.1}
            valueText={theme.contrast
              ? `${theme.contrast > 0 ? '+' : '−'}${Math.round(Math.abs(theme.contrast) * 100)}%`
              : 'Default'}
            onchange={(contrast) => edit({ contrast: Math.round(contrast * 10) / 10 })}
          />
        </div>
        <details class="more">
          <summary><ChevronRight size={14} aria-hidden="true" />More colors</summary>
          {#each moreColors as group (group.name)}
            <div role="group" aria-label={group.name}>
              <h4>{group.name}</h4>
              <div class="wells">
                {#each group.colors as [key, name] (key)}{@render well(key, name, true)}{/each}
              </div>
            </div>
          {/each}
        </details>
      </div>

      <div class="group" role="group" aria-labelledby="appearance-text">
        <div class="group-heading">
          <h3 id="appearance-text">Text</h3>
          {#if differs(textKeys)}<button
              type="button"
              class="text-button"
              aria-label="Reset text"
              onclick={() => reset(textKeys)}>Reset</button
            >{/if}
        </div>
        {#each textRoles as role (role)}
          {@const name = roleNames[role]}
          <div class="font-row">
            <span class="row-name">{name}</span>
            <ChoicePicker
              label={`${name} font`}
              options={fontOptions(role)}
              value={settings.fonts[role]}
              field
              searchable
              heading="Find a font"
              typed={typedFont}
              optionFont={(option) => fontStack(option.id, role)}
              onchange={(family) => setFont(role, family)}
            />
            <NumberStepper
              label={`${name} text size`}
              value={settings.sizes[role]}
              least={textSizes[role].least}
              most={textSizes[role].most}
              precision={0.5}
              onchange={(size) => setSize(role, size)}
            />
          </div>
        {/each}
        <div class="row">
          <span class="row-name">Line spacing</span>
          <NumberStepper
            label="Line spacing"
            value={settings.lineSpacing}
            least={1.2}
            most={2.4}
            precision={0.05}
            step={(from, direction) => Math.round((from + direction / 10) * 100) / 100}
            onchange={(lineSpacing) => change({ lineSpacing })}
          />
        </div>
        <!-- Geist Mono has none to turn off. -->
        {#if settings.fonts.code}<label class="checkbox"
            ><input
              type="checkbox"
              checked={settings.ligatures}
              onchange={(event) => change({ ligatures: event.currentTarget.checked })}
            /><span>Ligatures in code</span></label
          >{/if}
      </div>

      <div class="group" role="group" aria-labelledby="appearance-layout">
        <div class="group-heading">
          <h3 id="appearance-layout">Layout</h3>
          {#if differs(layoutKeys)}<button
              type="button"
              class="text-button"
              aria-label="Reset layout"
              onclick={() => reset(layoutKeys)}>Reset</button
            >{/if}
        </div>
        <div class="row">
          <span class="row-name">Chat width</span>
          <SegmentedChoice
            label="Chat width"
            options={chatWidths}
            value={settings.chatWidth}
            onchange={(chatWidth) => change({ chatWidth })}
          />
        </div>
        <div class="row">
          <span class="row-name">Corners</span>
          <SegmentedChoice
            label="Corners"
            options={cornerSizes}
            value={settings.corners}
            onchange={(corners) => change({ corners })}
          />
        </div>
        {#if desktop()}<div class="row">
            <span class="row-name">Zoom</span>
            <NumberStepper
              label="Zoom"
              unit="%"
              value={Math.round(settings.zoom * 100)}
              least={zoomSteps[0] * 100}
              most={zoomSteps.at(-1)! * 100}
              step={(from, direction) =>
                100 *
                ((direction > 0
                  ? zoomSteps.find((step) => step * 100 > from + 0.5)
                  : zoomSteps.findLast((step) => step * 100 < from - 0.5)) ?? from / 100)}
              onchange={(zoom) => change({ zoom: zoom / 100 })}
            />
          </div>{/if}
        {#if desktop()}<div class="row">
            <span class="row-name">Resources</span>
            <SegmentedChoice
              label="Resources"
              options={meterStyles}
              value={settings.resourceMeters}
              onchange={(resourceMeters) => change({ resourceMeters })}
            />
          </div>{/if}
        <div class="row">
          <span class="row-name">Sub-chats</span>
          <SegmentedChoice
            label="Sub-chats"
            options={subchatsShown}
            value={settings.subchats}
            onchange={(subchats) => change({ subchats })}
          />
        </div>
        <div class="row">
          <span class="row-name">Grey at work</span>
          <SegmentedChoice
            label="Grey at work"
            options={greys}
            value={settings.atWork}
            onchange={(atWork) => change({ atWork })}
          />
        </div>
        <label class="checkbox"
          ><input
            type="checkbox"
            checked={settings.fadedIcons}
            onchange={(event) => change({ fadedIcons: event.currentTarget.checked })}
          /><span>Faded icons at work</span></label
        >
        <label class="checkbox"
          ><input
            type="checkbox"
            checked={settings.colouredRows}
            onchange={(event) => change({ colouredRows: event.currentTarget.checked })}
          /><span>Colored rows</span></label
        >
        <label class="checkbox"
          ><input
            type="checkbox"
            checked={settings.sidebarMotion}
            onchange={(event) => change({ sidebarMotion: event.currentTarget.checked })}
          /><span>Sidebar animations</span></label
        >
      </div>
    </div>
    <div class="sample-place"><AppearanceSample /></div>
  </div>
</section>

{#snippet well(key: ColorKey, name: string, compact: boolean)}
  {@const own = theme.colors[key]}
  {@const before = changedFrom(key)}
  <ColorPicker
    label={name}
    {compact}
    value={own ?? appearance.look.shown[key]}
    shown={own ? appearance.look.shown[key] : undefined}
    suggestions={key === 'accent' ? accents[appearance.look.base] : undefined}
    onchange={(value) => edit({ color: [key, value] })}
    onreset={before && (() => edit({ color: [key, before.color] }))}
  />
{/snippet}

<style>
  h3 {
    font-size: var(--text-base);
    font-weight: 600;
  }
  h4 {
    margin: 10px 8px 2px;
    color: var(--text-muted);
    font-size: var(--text-xs);
    font-weight: 500;
    letter-spacing: normal;
  }
  .preference {
    margin: 14px 0 16px;
  }
  .theme-lists {
    display: grid;
    gap: 18px;
  }
  .theme-lists h3 {
    margin-bottom: 8px;
    color: var(--text-secondary);
    font-size: var(--text-sm);
    font-weight: 500;
  }
  .import-open {
    margin-top: 14px;
  }
  .import {
    display: grid;
    gap: 10px;
    margin-top: 14px;
  }
  .import textarea {
    font-family: var(--font-mono);
    font-size: var(--text-sm);
  }
  .import p {
    margin: 0;
  }
  .import-actions {
    display: flex;
    gap: 8px;
  }
  .detail {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 20px;
    margin-top: 20px;
    padding-top: 20px;
    border-top: 1px solid var(--border);
  }
  .sample-place {
    order: -1;
    min-width: 0;
  }
  .detail.beside {
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 24px;
  }
  .beside .sample-place {
    position: sticky;
    top: 16px;
    order: 0;
    align-self: start;
  }
  .controls {
    display: grid;
    align-content: start;
    gap: 26px;
    min-width: 0;
  }
  .group {
    display: grid;
    gap: 10px;
    min-width: 0;
  }
  .group-heading {
    display: flex;
    align-items: center;
    gap: 2px;
    min-height: var(--control-md);
  }
  .group-heading > .text-button {
    margin-left: auto;
  }
  .group-heading > .icon-button {
    width: var(--control-sm);
    height: var(--control-sm);
  }
  .icon-button.copied,
  .icon-button.copied:not(:disabled):hover {
    color: var(--success);
  }
  /* The theme's name reads as text until it is pointed at or edited. */
  .theme-title {
    flex: 1;
    min-width: 0;
    margin-left: 4px;
    padding: 4px 8px;
    border: 1px solid transparent;
    overflow: hidden;
    color: var(--text-muted);
    font-size: var(--text-sm);
    line-height: 1.4;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  input.theme-title:not(:hover, :focus-visible) {
    border-color: transparent;
    background: transparent;
  }
  input.theme-title:focus-visible {
    color: var(--text);
  }
  .confirm {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    padding: 10px 12px;
    border: 1px solid var(--danger-border);
    border-radius: var(--radius-md);
    background: var(--danger-soft);
  }
  .confirm p {
    flex: 1 1 calc(120px * var(--text-scale));
    margin: 0;
    color: var(--text);
    font-size: var(--text-sm);
    overflow-wrap: anywhere;
  }
  .wells {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 2px 8px;
    /* The colors line up with the text above and below them, their hover reaching past it. */
    margin: 0 -8px;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 6px 14px;
    min-height: var(--control-lg);
  }
  .contrast {
    flex-wrap: nowrap;
    min-height: 0;
  }
  .row-name {
    color: var(--text-secondary);
    font-size: var(--text-sm);
  }
  .font-row {
    display: grid;
    grid-template-columns: calc(58px * var(--text-scale)) minmax(0, 1fr) auto;
    align-items: center;
    gap: 8px;
  }
  .more summary {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--text-muted);
    font-size: var(--text-sm);
    font-weight: 500;
    cursor: pointer;
    list-style: none;
  }
  .more summary::-webkit-details-marker {
    display: none;
  }
  .more summary:hover {
    color: var(--text);
  }
  .more summary :global(svg) {
    transition: rotate var(--duration-fast) var(--ease-out);
  }
  .more[open] summary :global(svg) {
    rotate: 90deg;
  }
  .more h4 {
    margin-left: 0;
  }
  .checkbox {
    justify-self: start;
    font-size: var(--text-sm);
  }
  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    margin: -1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  @media (max-width: 420px) {
    .font-row {
      grid-template-columns: minmax(0, 1fr) auto;
    }
    .font-row .row-name {
      grid-column: 1 / -1;
      margin-bottom: -2px;
    }
  }
</style>
