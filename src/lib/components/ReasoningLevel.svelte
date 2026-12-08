<script lang="ts">
  import { Brain } from '@lucide/svelte';
  // The Reasoning picker's icon where a phone's composer has no room for the level's name: the
  // brain over a mark for each level the model has, lit up to the one chosen. The model's own
  // level, Default, is the brain alone. The marks hang below it, so it stays in line with the
  // icons beside it.
  let { level, levels }: { level: number; levels: number } = $props();
</script>

<span class="reasoning-level" aria-hidden="true"
  ><Brain size={16} />{#if level > 0}<span class="marks"
      >{#each { length: levels }, index}<i class:lit={index < level}></i>{/each}</span
    >{/if}</span
>

<style>
  .reasoning-level {
    position: relative;
    display: flex;
    justify-content: center;
  }
  .marks {
    position: absolute;
    top: calc(100% + 4px);
    display: flex;
    gap: 2px;
  }
  .marks i {
    width: 3px;
    height: 3px;
    border-radius: var(--radius-full);
    background: currentColor;
    opacity: 0.3;
  }
  .marks .lit {
    opacity: 1;
  }
</style>
