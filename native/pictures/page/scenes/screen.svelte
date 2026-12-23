<script module lang="ts">
  const button = (name: string) => `.screen-tools [aria-label="${name}"]`;
  export const measures = {
    'screen/bar': '.screen-toolbar',
    'screen/title': '.screen-heading h1',
    'screen/where': '.screen-heading p',
    'screen/jobs': button('Jobs'),
    'screen/reload': button('Reload this screen'),
    'screen/delete': button('Delete this screen'),
    'screen/frame': '.screen-frame',
  };

  /** The frame of a page says nothing of what it has drawn. */
  export const ready = () => new Promise<void>((next) => setTimeout(next, 800));
</script>

<script lang="ts">
  import ScreenView from '$lib/components/ScreenView.svelte';
  const nothing = () => {};
</script>

<div class="place">
  <ScreenView
    environmentId="here"
    id="builds"
    computerName="Desktop"
    online
    chat={nothing}
    deleted={nothing}
  />
</div>

<style>
  /* A screen stands on the window's own ground. */
  .place {
    position: absolute;
    inset: 0;
    display: flex;
    background: var(--bg-sidebar);
  }
</style>
