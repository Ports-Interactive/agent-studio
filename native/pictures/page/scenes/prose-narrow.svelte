<script lang="ts">
  import text from '../../texts/prose.md?raw';
  import Prose from '../Prose.svelte';
</script>

<Prose id="prose" {text} narrow />
