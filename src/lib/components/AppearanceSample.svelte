<script module lang="ts">
  import { renderMarkdown } from '$lib/markdown';

  // Every kind of text a chat shows, in few words: prose, inline code, a link and highlighted code
  // with an arrow, which a font with ligatures joins.
  const reply = renderMarkdown(
    [
      '**Every row** was drawn again when one changed. `shown` now keeps them, as [the notes](#sample) ask:',
      '```ts',
      '// Drafts stay out',
      'const shown = (row: Row) =>',
      "  pick(row, 'sent', 40);",
      '```',
      '- Scrolling stays smooth',
      '- 1,200 rows take 8 ms',
    ].join('\n'),
  );
</script>

<!-- What the choices beside it look like in a chat, drawn with a chat's own styles. -->
<div class="sample" aria-hidden="true" inert>
  <div class="user-text">Why is the list so slow?</div>
  <div class="sample-reply">
    <div class="prose">{@html reply}</div>
    <div class="sample-footer">
      <span>4.6s</span><span>Files edited 2 <ins>+18</ins> <del>−7</del></span>
    </div>
  </div>
</div>

<style>
  .sample {
    display: grid;
    gap: 14px;
    min-width: 0;
    padding: 16px;
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--bg);
  }
  .user-text {
    justify-self: end;
  }
  .sample-reply {
    min-width: 0;
  }
  .sample-footer {
    display: flex;
    flex-wrap: wrap;
    gap: 2px 12px;
    margin-top: 10px;
    color: var(--text-muted);
    font-size: var(--text-xs);
    font-variant-numeric: tabular-nums;
  }
  ins,
  del {
    color: var(--success);
    text-decoration: none;
  }
  del {
    color: var(--danger);
  }
</style>
