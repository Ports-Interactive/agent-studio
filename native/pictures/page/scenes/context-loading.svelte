<script module lang="ts">
  export { measures, ready } from '../context';
</script>

<script lang="ts">
  import ModelContext from '$lib/components/ModelContext.svelte';
  import { props } from '../context';
</script>

<ModelContext {...props('context-loading')} />
