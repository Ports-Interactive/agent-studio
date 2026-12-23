<script lang="ts">
  import text from '../../texts/tones.md?raw';
  import Prose from '../Prose.svelte';
</script>

<Prose id="answer" {text} width={360} />
<Prose id="comment" {text} left={408} width={360} tone="progress-message" />
<Prose id="reasoning" {text} left={792} width={360} tone="reasoning-text" />
