<script lang="ts">
  import { tick, untrack, type Snippet } from 'svelte';
  import { Check, ChevronDown, CircleAlert, Search } from '@lucide/svelte';
  import { anchorPopover } from '$lib/anchorPopover';
  import { appearance } from '$lib/appearance.svelte';
  import { keepFocus } from '$lib/keep-focus';
  import AccountMark from './AccountMark.svelte';
  import ChoiceSlider, { sliderWidth } from './ChoiceSlider.svelte';
  type Option = {
    id: string;
    name: string;
    detail?: string;
    title?: string;
    mark?: string;
    color?: string;
    /** A color of the option's own, an account's, which fills its mark in place of the tint. */
    fill?: string;
    /** The option needs the user's attention, as its detail says (an account to sign in to). */
    attention?: boolean;
    /** In a slider, the option lies past the scale's end (`ChoiceSlider.svelte`). */
    apart?: boolean;
    /** The heading it stands under in the list, with those of its group before and after it. */
    group?: string;
  };
  // How much of a long list is drawn at first, and at a time as it is scrolled.
  const PART = 200;

  let {
    options,
    value,
    label,
    title,
    placeholder,
    icon,
    optionIcon,
    optionMark,
    optionAside,
    asideWidth = 248,
    width,
    alignEnd = false,
    disabled = false,
    field = false,
    fallbackToFirst = true,
    slider = false,
    searchable = false,
    typed,
    optionFont,
    anchor,
    open = $bindable(false),
    heading,
    emptyMessage = 'No matches',
    iconOnly = false,
    accent = false,
    footer,
    onchange,
  }: {
    options: Option[];
    value: string;
    label: string;
    title?: string;
    placeholder?: string;
    icon?: Snippet;
    /** Draws a quiet icon before each option's name, as `icon` does on the trigger. */
    optionIcon?: Snippet<[Option]>;
    /** Draws each option's mark in place of its text `mark`. */
    optionMark?: Snippet<[Option]>;
    /** Draws more about each option beside its name, or below it in a narrow list (its second
     * argument), and describes the option with it. */
    optionAside?: Snippet<[Option, boolean]>;
    /** The width what `optionAside` draws needs beside a name; a list narrower than that and a
     * name puts it below the names. */
    asideWidth?: number;
    /** The list's width when that is wider than the trigger, within the viewport. */
    width?: number;
    /** The popover ends where the trigger ends, for a trigger at the end of its row, which keeps
     * that side in place as the choice's name changes. */
    alignEnd?: boolean;
    disabled?: boolean;
    field?: boolean;
    fallbackToFirst?: boolean;
    /** Opens a slider over the options, in their order, instead of a list. Each step is a
     * choice, and the slider stays open until it is closed. */
    slider?: boolean;
    /** Puts a field over the list that filters it by name. */
    searchable?: boolean;
    /** The choice that what the field holds stands for, when no option has that name. */
    typed?: (text: string) => Option | undefined;
    /** The `font-family` each option's name is drawn in, read once the option is in view. */
    optionFont?: (option: Option) => string | undefined;
    anchor?: HTMLTextAreaElement;
    open?: boolean;
    heading?: string;
    emptyMessage?: string;
    /** The trigger shows its icon alone, in a square, and `title` names what it holds; the choice
     * stays in it for assistive technology. */
    iconOnly?: boolean;
    /** The trigger wears the accent, as a toggle that is on does. */
    accent?: boolean;
    /** Controls below the list, such as a checkbox that goes with the choice; Tab reaches them
     * from the list. */
    footer?: Snippet;
    onchange: (value: string) => void;
  } = $props();
  const id = $props.id();
  let root: HTMLDivElement;
  let trigger = $state<HTMLButtonElement>();
  let panel = $state<ChoiceSlider>();
  let highlighted = $state(0);
  let search = '';
  let searchedAt = 0;
  let filter = $state('');
  let filterInput = $state<HTMLInputElement>();
  let footerBox = $state<HTMLDivElement>();
  const FOOTER_CONTROLS = 'input:not(:disabled), button:not(:disabled)';
  // The options the list holds: those named by what its field has, when it has one, the names that
  // start with it first, unless they stand in groups.
  const listed = $derived.by(() => {
    const text = searchable ? filter.trim() : '';
    if (!text) return options;
    const words = text.toLocaleLowerCase();
    const named = options.filter((option) => option.name.toLocaleLowerCase().includes(words));
    if (options.some((option) => option.group)) return named;
    const starts = (option: Option) => option.name.toLocaleLowerCase().startsWith(words);
    const found = [...named.filter(starts), ...named.filter((option) => !starts(option))];
    const own = found.some((option) => option.name.toLocaleLowerCase() === words)
      ? undefined
      : typed?.(text);
    return own && !options.some((option) => option.id === own.id) ? [...found, own] : found;
  });
  let drawn = $state(PART);
  const selected = $derived(
    options.find((option) => option.id === value) ?? (fallbackToFirst ? options[0] : undefined),
  );
  // An option's aside sits beside its name while the list holds both, the option's mark, check
  // and gaps and a name of some length taking 211px; below the name otherwise.
  let listWidth = $state(0);
  const stacked = $derived(
    !!optionAside && listWidth > 0 && listWidth < asideWidth + 211 * appearance.textScale,
  );

  async function highlight(index: number) {
    highlighted = Math.max(0, Math.min(index, listed.length - 1));
    if (highlighted >= drawn) drawn = highlighted + PART;
    await tick();
    const option = document.getElementById(`${id}-option-${highlighted}`);
    const list = document.getElementById(`${id}-list`);
    if (option && list) {
      const item = option.getBoundingClientRect();
      const bounds = list.getBoundingClientRect();
      if (item.top < bounds.top) list.scrollTop -= bounds.top - item.top;
      else if (item.bottom > bounds.bottom) list.scrollTop += item.bottom - bounds.bottom;
    }
  }

  $effect(() => {
    if (disabled) open = false;
  });

  function show() {
    if (disabled) return;
    open = true;
    search = '';
    filter = '';
    drawn = PART;
    // The slider takes focus, so its keys work at once.
    if (slider) {
      void tick().then(() => panel?.focus());
      return;
    }
    // Safari does not focus buttons on a pointer click. Keep combobox keyboard
    // navigation and focus ownership consistent after opening with touch/mouse.
    trigger?.focus({ preventScroll: true });
    // Typing filters the list at once; touch keyboards stay closed.
    if (searchable && !matchMedia('(pointer: coarse)').matches)
      void tick().then(() => filterInput?.focus({ preventScroll: true }));
    void highlight(options.findIndex((option) => option.id === value));
  }
  export function showPicker() {
    show();
  }
  // Closing the slider, or a list with a field, from its trigger or its keys gives focus back to
  // the trigger.
  function closePanel() {
    trigger?.focus({ preventScroll: true });
    open = false;
  }
  // The slider closes once focus leaves the picker, and a list with a field once something else
  // takes focus: a touch keyboard that closes only takes it from the field.
  function left(event: FocusEvent) {
    const next = event.relatedTarget as Node | null;
    if (next ? !root.contains(next) : slider) open = false;
  }
  // Tab goes on from the list into the controls below it, while it has some.
  function intoFooter(event: KeyboardEvent) {
    const control = footerBox?.querySelector<HTMLElement>(FOOTER_CONTROLS);
    if (!open || event.shiftKey || !control) return false;
    event.preventDefault();
    event.stopPropagation();
    control.focus({ preventScroll: true });
    return true;
  }
  // The keys of the controls below the list: Escape closes it, Shift+Tab from the first goes back
  // up to the list, and Tab from the last closes it, focus going on from the trigger.
  function footerKeys(event: KeyboardEvent) {
    if (event.isComposing) return;
    const controls = [...(footerBox?.querySelectorAll<HTMLElement>(FOOTER_CONTROLS) ?? [])];
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      closePanel();
    } else if (event.key === 'Tab' && event.shiftKey && event.target === controls[0]) {
      event.preventDefault();
      (searchable ? filterInput : trigger)?.focus({ preventScroll: true });
    } else if (event.key === 'Tab' && !event.shiftKey && event.target === controls.at(-1)) {
      closePanel();
    }
  }

  function choose(index: number) {
    if (!listed[index]) return;
    onchange(listed[index].id);
    open = false;
    (anchor ?? trigger)?.focus({ preventScroll: true });
  }

  // The composer uses the same options and focus behavior with its text field
  // as the anchor, without replacing the user's typing with typeahead search.
  export function handleKeydown(event: KeyboardEvent) {
    if (!open || event.isComposing) return false;
    if (event.key === 'Escape') {
      open = false;
    } else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      void highlight(
        (highlighted + (event.key === 'ArrowDown' ? 1 : -1) + listed.length) %
          Math.max(1, listed.length),
      );
    } else if (
      (event.key === 'Enter' || event.key === 'Tab') &&
      !event.shiftKey &&
      !event.ctrlKey &&
      !event.metaKey &&
      listed[highlighted]
    ) {
      choose(highlighted);
    } else return false;
    event.preventDefault();
    event.stopPropagation();
    return true;
  }

  $effect(() => {
    if (anchor) {
      options;
      highlighted = 0;
    }
  });
  $effect(() => {
    if (!anchor) return;
    anchor.setAttribute('aria-autocomplete', 'list');
    anchor.setAttribute('aria-controls', `${id}-list`);
    if (open && options[highlighted])
      anchor.setAttribute('aria-activedescendant', `${id}-option-${highlighted}`);
    else anchor.removeAttribute('aria-activedescendant');
    // Removing a focused composer during sign-out fires blur inside Svelte's
    // render effect. Close the bound picker outside that tracking context.
    const blur = () =>
      untrack(() => {
        open = false;
      });
    anchor.addEventListener('blur', blur);
    return () => {
      anchor?.removeEventListener('blur', blur);
      for (const key of ['aria-autocomplete', 'aria-controls', 'aria-activedescendant'])
        anchor?.removeAttribute(key);
    };
  });

  function keyboard(event: KeyboardEvent) {
    // The slider has keys of its own; the trigger opens it, or moves focus back into it.
    if (slider) {
      if (event.key === 'Escape' && open) {
        event.preventDefault();
        event.stopPropagation();
        open = false;
      } else if (event.key === 'Tab') {
        open = false;
      } else if (['Enter', ' ', 'ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) {
        event.preventDefault();
        if (!open) show();
        else if (event.key === 'Enter' || event.key === ' ') open = false;
        else panel?.focus();
      }
      return;
    }
    if (event.key === 'Escape' && open) {
      event.preventDefault();
      event.stopPropagation();
      open = false;
    } else if (event.key === 'Tab') {
      if (!intoFooter(event)) open = false;
    } else if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      if (open) choose(highlighted);
      else show();
    } else if (['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) {
      event.preventDefault();
      const wasOpen = open;
      if (!open) show();
      if (event.key === 'Home') void highlight(0);
      else if (event.key === 'End') void highlight(listed.length - 1);
      else if (wasOpen) void highlight(highlighted + (event.key === 'ArrowDown' ? 1 : -1));
    } else if (event.key.length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey) {
      event.preventDefault();
      if (!open) show();
      if (searchable) {
        filter += event.key;
        filterInput?.focus({ preventScroll: true });
        void highlight(0);
        return;
      }
      search = (Date.now() - searchedAt < 700 ? search : '') + event.key.toLocaleLowerCase();
      searchedAt = Date.now();
      const index = options.findIndex((option) =>
        option.name.toLocaleLowerCase().startsWith(search),
      );
      if (index >= 0) void highlight(index);
    }
  }

  // The keys of a list's field. Anything else is typed in it.
  function searching(event: KeyboardEvent) {
    if (event.isComposing) return;
    // Focus goes on into the controls below the list, or from the trigger.
    if (event.key === 'Tab') {
      if (!intoFooter(event)) closePanel();
      return;
    }
    if (event.key === 'Escape') closePanel();
    else if (event.key === 'Enter') choose(highlighted);
    else if (event.key === 'ArrowDown' || event.key === 'ArrowUp')
      void highlight(highlighted + (event.key === 'ArrowDown' ? 1 : -1));
    else if (event.key === 'PageDown' || event.key === 'PageUp')
      void highlight(highlighted + (event.key === 'PageDown' ? 8 : -8));
    else return;
    event.preventDefault();
    event.stopPropagation();
  }
</script>

<svelte:document
  onpointerdown={(event) => {
    if (open && event.target !== anchor && !root.contains(event.target as Node)) open = false;
  }}
/>

<div class="agent-picker" class:field bind:this={root}>
  {#if !anchor}
    <button
      class="picker-trigger"
      class:expanded={open}
      class:icon-only={iconOnly}
      class:accent
      type="button"
      role="combobox"
      aria-label={label}
      title={title ?? (field ? undefined : label)}
      {disabled}
      aria-haspopup={slider ? 'dialog' : 'listbox'}
      aria-expanded={open}
      aria-controls={`${id}-list`}
      aria-activedescendant={!slider && open && listed[highlighted]
        ? `${id}-option-${highlighted}`
        : undefined}
      bind:this={trigger}
      onmousedown={(event) => {
        // Focus stays in the open slider, the list's field or what is below the list, or on this
        // button, which Safari takes it from, until the click closes it.
        if (open) keepFocus(event);
      }}
      onclick={() =>
        open ? (slider || searchable || footer ? closePanel() : (open = false)) : show()}
      onkeydown={keyboard}
      onblur={(event) => (slider || searchable || footer ? left(event) : (open = false))}
    >
      {#if icon}<span class="picker-icon" aria-hidden="true">{@render icon()}</span>{/if}
      <span class="selected-name" class:placeholder={!selected && !!placeholder}>
        {selected?.name ?? placeholder ?? value}
      </span>
      {#if !iconOnly}<ChevronDown size={15} aria-hidden="true" />{/if}
    </button>
  {/if}

  {#if open}
    <div
      class="picker-popover"
      id={slider ? `${id}-list` : undefined}
      role={slider ? 'dialog' : undefined}
      aria-labelledby={slider ? `${id}-label` : undefined}
      popover="manual"
      use:anchorPopover={{
        trigger: anchor ?? trigger!,
        width: slider ? sliderWidth(options.length) : (width ?? 288 * appearance.textScale),
        end: alignEnd,
      }}
    >
      {#if searchable}<div class="picker-search">
          <Search size={14} aria-hidden="true" />
          <input
            type="text"
            role="searchbox"
            aria-label={heading ?? `Choose ${label.toLowerCase()}`}
            aria-autocomplete="list"
            aria-controls={`${id}-list`}
            aria-activedescendant={listed[highlighted]
              ? `${id}-option-${highlighted}`
              : undefined}
            placeholder={heading ?? `Choose ${label.toLowerCase()}`}
            autocomplete="off"
            autocapitalize="off"
            spellcheck="false"
            bind:this={filterInput}
            bind:value={filter}
            oninput={() => void highlight(0)}
            onkeydown={searching}
            onblur={left}
          />
        </div>{:else}<div class="picker-heading" id={`${id}-label`}>
          {heading ?? `Choose ${label.toLowerCase()}`}
        </div>{/if}
      {#if slider}<ChoiceSlider
          bind:this={panel}
          {options}
          {value}
          {label}
          {onchange}
          onclose={closePanel}
          onblur={left}
        />{:else}<div
          id={`${id}-list`}
          role="listbox"
          aria-labelledby={searchable ? undefined : `${id}-label`}
          aria-label={searchable ? label : undefined}
          class="picker-options"
          class:with-aside={!!optionAside}
          class:with-fonts={!!optionFont}
          class:stacked
          bind:clientWidth={listWidth}
          onscroll={({ currentTarget: list }) => {
            if (
              drawn < listed.length &&
              list.scrollTop + list.clientHeight * 2 > list.scrollHeight
            )
              drawn += PART;
          }}
        >
          {#if !listed.length}<p class="picker-empty" role="status">{emptyMessage}</p>{/if}
          {#each listed.length > drawn ? listed.slice(0, drawn) : listed as option, index (option.id)}
            {#if option.group && option.group !== listed[index - 1]?.group}<div
                class="option-group"
                aria-hidden="true"
              >
                {option.group}
              </div>{/if}
            <button
              id={`${id}-option-${index}`}
              class="picker-option"
              class:highlighted={index === highlighted}
              type="button"
              role="option"
              aria-selected={option.id === value}
              aria-label={(option.attention || option.group) && option.detail
                ? `${option.name}, ${option.detail}`
                : option.name}
              aria-describedby={optionAside ? `${id}-option-${index}-aside` : undefined}
              title={option.title}
              tabindex="-1"
              onpointermove={() => (highlighted = index)}
              onmousedown={keepFocus}
              onclick={() => choose(index)}
            >
              {#if optionIcon}<span class="option-icon" aria-hidden="true"
                  >{@render optionIcon(option)}</span
                >{:else if optionMark}{@render optionMark(
                  option,
                )}{:else if option.mark && option.fill}<AccountMark
                  glyph={option.mark}
                  color={option.fill}
                />{:else if option.mark}<span
                  class="option-mark"
                  style:--provider-color={option.color}
                  aria-hidden="true">{option.mark}</span
                >{/if}
              <span class="option-copy">
                <span class="option-name" style:font-family={optionFont?.(option)}
                  >{option.name}</span
                >
                {#if option.detail}<span class="option-detail" class:attention={option.attention}
                    >{#if option.attention}<CircleAlert
                        size={12}
                        aria-hidden="true"
                      />{/if}{option.detail}</span
                  >{/if}
              </span>
              {#if optionAside}<span class="option-aside" id={`${id}-option-${index}-aside`}
                  >{@render optionAside(option, stacked)}</span
                >{/if}
              <span class="option-check" aria-hidden="true">
                {#if option.id === value}<Check size={15} strokeWidth={2} />{/if}
              </span>
            </button>
          {/each}
        </div>{/if}
      {#if footer}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div
          class="picker-footer"
          bind:this={footerBox}
          onkeydown={footerKeys}
          onfocusout={left}
          onmousedown={keepFocus}
        >
          {@render footer()}
        </div>
      {/if}
    </div>
  {/if}
</div>

<style>
  .agent-picker {
    position: relative;
    min-width: 0;
  }
  .picker-trigger {
    max-width: calc(220px * var(--text-scale));
    min-height: var(--control-md);
    padding: 0 7px 0 9px;
    gap: 7px;
    border: 1px solid transparent;
    border-radius: var(--radius-md);
    color: var(--text-secondary);
    font-size: var(--text-base);
    font-weight: 500;
  }
  /* An icon alone, in a square like the composer's other tools, quiet until hovered or open; the
     choice stays in it for assistive technology. */
  .picker-trigger.icon-only {
    width: var(--control-md);
    padding: 0;
    justify-content: center;
    color: var(--text-muted);
  }
  .picker-trigger > :global(svg:last-child) {
    color: var(--text-faint);
    transition: transform var(--duration) var(--ease-out);
  }
  .picker-trigger.expanded > :global(svg:last-child) {
    transform: rotate(180deg);
  }
  .picker-trigger:not(:disabled):hover {
    background: var(--hover);
    color: var(--text);
  }
  .picker-trigger.expanded,
  .picker-trigger.expanded:not(:disabled):hover {
    background: var(--active);
    color: var(--text);
  }
  .picker-trigger:disabled {
    opacity: 0.62;
  }
  .field .picker-trigger {
    width: 100%;
    max-width: none;
    min-height: var(--control-lg);
    justify-content: space-between;
    padding: 0 10px 0 12px;
    background: var(--input-bg);
    border-color: var(--border-strong);
    color: var(--text);
    font-weight: 400;
  }
  .field .picker-trigger:not(:disabled):hover {
    background: var(--input-bg);
    border-color: var(--border-hover);
  }
  .field .picker-trigger.expanded,
  .field .picker-trigger.expanded:not(:disabled):hover {
    background: var(--input-bg);
    border-color: var(--accent-border);
    box-shadow: 0 0 0 3px var(--focus-glow);
  }
  .selected-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .selected-name.placeholder {
    color: var(--text-muted);
  }
  .picker-icon {
    display: flex;
    flex-shrink: 0;
    color: var(--text-muted);
  }
  .picker-trigger:not(:disabled):hover .picker-icon,
  .picker-trigger.expanded .picker-icon {
    color: var(--text-secondary);
  }
  .picker-icon + .selected-name {
    flex: 1;
    text-align: left;
  }
  .icon-only .selected-name {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
  }
  .picker-trigger:is(.icon-only, .accent) .picker-icon,
  .picker-trigger:is(.icon-only, .accent):not(:disabled):hover .picker-icon {
    color: inherit;
  }
  /* A choice other than the usual one, as a toggle that is on shows it. */
  .picker-trigger.accent {
    color: var(--accent-text);
    background: var(--accent-soft);
  }
  .picker-trigger.accent:not(:disabled):hover,
  .picker-trigger.accent.expanded,
  .picker-trigger.accent.expanded:not(:disabled):hover {
    color: var(--accent-text-hover);
    background: var(--accent-soft-hover);
  }
  .picker-popover {
    position: fixed;
    z-index: 30;
    inset: auto;
    margin: 0;
    color: var(--text);
    overflow: hidden;
    padding: 6px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-xl);
    background: var(--surface-overlay);
    box-shadow: var(--shadow-lg);
  }
  .picker-popover:popover-open {
    display: flex;
    flex-direction: column;
    animation: picker-in var(--duration-fast) ease;
  }
  .picker-heading {
    flex-shrink: 0;
    padding: 6px 8px 7px;
    color: var(--text-muted);
    font-size: var(--text-xs);
    font-weight: 500;
  }
  /* The field a searchable list is filtered with, across the top of its popover. */
  .picker-search {
    display: flex;
    flex-shrink: 0;
    align-items: center;
    gap: 8px;
    margin: -6px -6px 6px;
    padding: 0 14px;
    border-bottom: 1px solid var(--border);
    color: var(--text-faint);
  }
  .picker-search input {
    flex: 1;
    min-width: 0;
    min-height: calc(38px * var(--control-scale));
    padding: 0;
    border: 0;
    background: transparent;
    box-shadow: none;
    color: var(--text);
    font-size: var(--text-base);
  }
  .picker-search input:focus-visible {
    outline: none;
    box-shadow: none;
  }
  /* Controls below a list, across the bottom of its popover as its field is across the top. */
  .picker-footer {
    display: flex;
    flex-shrink: 0;
    align-items: center;
    gap: 12px;
    min-height: calc(40px * var(--control-scale));
    margin: 6px -6px -6px;
    padding: 0 14px;
    border-top: 1px solid var(--border);
  }
  .picker-empty {
    padding: 8px;
    color: var(--text-muted);
    font-size: var(--text-sm);
  }
  .picker-options {
    min-height: 0;
    max-height: 360px;
    overflow-y: auto;
    overscroll-behavior: contain;
  }
  .picker-option {
    width: 100%;
    min-height: 34px;
    padding: 6px 8px;
    gap: 10px;
    border-radius: var(--radius-md);
    color: var(--text-secondary);
    text-align: left;
    justify-content: flex-start;
  }
  /* A font is read from disk once its option is drawn, so only those in view are. Every font
     takes the same line, whatever height it asks for. */
  .with-fonts .picker-option {
    content-visibility: auto;
    contain-intrinsic-size: auto max(34px, calc(1.3 * var(--text-base) + 12px));
  }
  .with-fonts .option-name {
    line-height: 1.3;
  }
  .option-group {
    padding: 8px 8px 4px;
    color: var(--text-muted);
    font-size: var(--text-xs);
    font-weight: 500;
  }
  .option-group:first-child {
    padding-top: 2px;
  }
  .picker-option[aria-selected='true'] {
    color: var(--text);
  }
  .picker-option.highlighted {
    background: var(--active);
    color: var(--text);
  }
  .option-mark {
    display: grid;
    place-items: center;
    flex-shrink: 0;
    width: 28px;
    height: 28px;
    border-radius: var(--radius-md);
    color: color-mix(in srgb, var(--provider-color) var(--provider-ink-mix), var(--text));
    background: color-mix(in srgb, var(--provider-color) 11%, transparent);
    border: 1px solid color-mix(in srgb, var(--provider-color) 20%, transparent);
    font-family: var(--font-brand);
    font-size: 16px;
    line-height: 1;
  }
  .option-icon {
    display: flex;
    flex-shrink: 0;
    color: var(--text-muted);
  }
  .picker-option.highlighted .option-icon,
  .picker-option[aria-selected='true'] .option-icon {
    color: var(--text-secondary);
  }
  .option-copy {
    display: grid;
    gap: 2px;
    min-width: 0;
    flex: 1;
  }
  .option-name {
    font-size: var(--text-base);
    font-weight: 500;
    overflow-wrap: anywhere;
  }
  .option-detail {
    color: var(--text-muted);
    font-size: var(--text-xs);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .option-detail.attention {
    color: var(--warning);
  }
  .option-detail.attention > :global(svg) {
    margin-right: 4px;
    vertical-align: -2px;
  }
  /* What an option shows beside its name sits before the check mark, or below the name, across
     the rest of the option, when the list is too narrow for both (`stacked`). */
  .with-aside .picker-option {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto auto;
    row-gap: 6px;
  }
  .with-aside .option-copy {
    grid-column: 2;
  }
  .option-aside {
    grid-column: 3;
    min-width: 0;
  }
  .option-aside:empty {
    display: none;
  }
  .with-aside .option-check {
    grid-column: 4;
  }
  .stacked .picker-option {
    grid-template-columns: auto minmax(0, 1fr) auto;
  }
  .stacked .option-aside {
    grid-column: 2 / -1;
    grid-row: 2;
  }
  .stacked .option-check {
    grid-column: 3;
    grid-row: 1;
  }
  .option-check {
    display: flex;
    width: calc(15px * var(--control-scale));
    flex-shrink: 0;
    color: var(--accent-strong);
  }
  @keyframes picker-in {
    from {
      opacity: 0;
    }
  }
  @media (max-width: 650px) {
    .picker-option {
      min-height: 48px;
    }
    .option-name {
      font-size: var(--text-md);
    }
  }
  /* iOS zooms the page into a field with smaller text. */
  @media (max-width: 760px), (pointer: coarse) {
    .picker-search input {
      min-height: 44px;
      font-size: max(16px, var(--text-base));
    }
  }
  @media (max-width: 760px), (pointer: coarse) {
    .picker-footer {
      min-height: 48px;
    }
  }
</style>
