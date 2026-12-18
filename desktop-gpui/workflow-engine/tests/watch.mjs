// Compare the portable watch parser, stable identifiers and overlap policy with v1.
import { readFileSync } from 'node:fs';
import { registerHooks } from 'node:module';
registerHooks({
  resolve(specifier, context, next) {
    return next(
      /^\.\/workflow-(model|templates)$/.test(specifier) ? specifier + '.ts' : specifier,
      context,
    );
  },
});
const { watchItems, watchChanges, overlapVerdict, watchSignature, trackOf } =
  await import('../../../src/lib/workflow-watch.ts');
const { derivedId } = await import('../../../src/lib/workflow-model.ts');
const { inputs, signatures, overlap } = JSON.parse(readFileSync(0, 'utf8'));
const batches = inputs.map((args) => {
  const batch = watchItems(...args);
  const changes = [undefined, { a: '1', b: '1' }].flatMap((seen) =>
    [true, false].map((initial) =>
      watchChanges(seen, batch.items, initial).map(({ id, previous }) => [id, previous]),
    ),
  );
  return { batch, changes };
});
process.stdout.write(
  JSON.stringify({
    batches,
    overlap: overlap.map((args) => overlapVerdict(...args)),
    signatures: signatures.map(watchSignature),
    track: trackOf('def', 'node', 'repo:1'),
    run: await derivedId('agent-studio-workflow-event:def:node:watch:key:>1'),
  }),
);
