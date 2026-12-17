<script lang="ts">
  // Codex's own app asks this after a plan; its answer goes as the next message, in Build mode.
  let { implement }: { implement: () => void } = $props();
</script>

<section class="implement-plan" aria-label="Implement this plan">
  <p>Implement this plan?</p>
  <div class="actions">
    <button type="button" class="primary" onclick={implement}>Yes, implement this plan</button>
  </div>
</section>

<style>
  .implement-plan {
    margin: 14px 0;
    padding: 14px 16px;
    border: 1px solid var(--accent-border);
    border-radius: var(--radius-xl);
    background: var(--accent-soft);
  }
  p {
    margin: 0;
    color: var(--text);
    font-weight: 500;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 12px;
  }
</style>
