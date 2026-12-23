<script module lang="ts">
  export const measures = {
    'finished/footer/files/response:C:\\Users\\me\\Projects\\studio\\docs\\SIZE.md:C:\\Users\\me\\Projects\\studio\\docs\\WINDOW.md/row': `#finished .file-changes:has([aria-label="File change scope"] > [data-mode="response"][aria-selected="true"]) .changed-file:nth-child(1) > summary`,
    'finished/footer/files/response::C:\\Users\\me\\Projects\\studio\\src\\old-size.ts/row': `#finished .file-changes:has([aria-label="File change scope"] > [data-mode="response"][aria-selected="true"]) .changed-file:nth-child(2) > summary`,
    'finished/footer/files/response::C:\\Users\\me\\Projects\\studio\\src\\saved.ts/row': `#finished .file-changes:has([aria-label="File change scope"] > [data-mode="response"][aria-selected="true"]) .changed-file:nth-child(3) > summary`,
    'finished/footer/files/response::C:\\Users\\me\\Projects\\studio\\src\\window.ts/row': `#finished .file-changes:has([aria-label="File change scope"] > [data-mode="response"][aria-selected="true"]) .changed-file:nth-child(4) > summary`,
    'finished/footer/files/response::C:\\Users\\me\\Projects\\studio\\tests\\a.test.ts/row': `#finished .file-changes:has([aria-label="File change scope"] > [data-mode="response"][aria-selected="true"]) .changed-file:nth-child(5) > summary`,
    'finished/footer/files/response::C:\\Users\\me\\Projects\\studio\\src\\window.ts/diff': `#finished .file-changes:has([aria-label="File change scope"] > [data-mode="response"][aria-selected="true"]) .changed-file:nth-child(4) .diff-scroll`,
    'finished/footer/usage-toggle': `#finished .footer-controls > :nth-child(1)`,
    'finished/footer/files-toggle': `#finished .footer-controls > :nth-child(2)`,
    'finished/footer/memory-toggle': `#finished .footer-controls > :nth-child(3)`,
    'finished/footer/plan-toggle': `#finished .footer-controls > :nth-child(4)`,
    'finished/actions/undo': `#finished .message-actions > :nth-child(1)`,
    'finished/actions/fork': `#finished .message-actions > :nth-child(2)`,
    'finished/footer/usage-panel': `#finished .reply-usage:not([hidden]) .usage-breakdown`,
    'finished/footer/plan-panel': `#finished .progress-panel:not([hidden])`,
    'finished/footer/files/tabs/response': `#finished [aria-label="File change scope"] > :nth-child(1)`,
    'finished/footer/files/tabs/chat': `#finished [aria-label="File change scope"] > :nth-child(2)`,
    'finished/footer/memory/tabs/response': `#finished [aria-label="Memory change scope"] > :nth-child(1)`,
    'finished/footer/memory/tabs/chat': `#finished [aria-label="Memory change scope"] > :nth-child(2)`,
    'finished/footer/files/all': `#finished .show-files`,
    'older/footer/usage-toggle': `#older .footer-controls > :nth-child(1)`,
    'older/footer/files-toggle': `#older .footer-controls > :nth-child(2)`,
    'older/actions/fork': `#older .message-actions > :nth-child(1)`,
    'older/actions/retry': `#older .message-actions > :nth-child(2)`,
  };
</script>

<script lang="ts">
  import Footers from '../Footers.svelte';
</script>

<Footers replies={['older', 'finished']} />
