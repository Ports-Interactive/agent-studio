<script lang="ts">
  const rows = Array.from({ length: 24 }, (_, at) => `Conversation ${at + 1}`);
  const text =
    'The first line of an instruction.\nA second one, a little longer than its field is.';
</script>

<div class="down" data-measure="down">
  {#each rows as row}<p>{row}</p>{/each}
</div>
<div class="across" data-measure="across">
  <p>A line of code that goes on for much longer than what holds it has room for, to its end</p>
</div>
<textarea data-measure="text" rows="3" value={text}></textarea>
<textarea data-measure="empty" rows="3" placeholder="Instructions"></textarea>
<!-- So much that its thumb is as short as one gets. -->
<div class="long" data-measure="long"><p></p></div>
<!-- Where the first box's thumb is. -->
<div class="thumb" data-measure="thumb"></div>

<style>
  div,
  textarea {
    position: absolute;
    top: 24px;
  }
  .down {
    left: 24px;
    width: 200px;
    height: 180px;
    overflow-y: auto;
  }
  .across {
    left: 248px;
    width: 260px;
    height: 60px;
    overflow-x: auto;
    white-space: nowrap;
  }
  .long {
    left: 532px;
    top: 120px;
    width: 120px;
    height: 100px;
    overflow-y: auto;
  }
  .long p {
    height: 40000px;
  }
  .thumb {
    left: 216px;
    top: 40px;
    width: 6px;
    height: 12px;
    pointer-events: none;
  }
  p {
    color: var(--text-secondary);
    font-size: var(--text-base);
    line-height: 28px;
  }
  textarea {
    left: 248px;
    top: 100px;
    width: 260px;
  }
  textarea + textarea {
    left: 532px;
    top: 24px;
  }
</style>
