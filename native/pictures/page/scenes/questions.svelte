<script module lang="ts">
  /** An answer is held to naming its request by an id as the app makes one. */
  const ids: Record<string, string> = {
    one: '00000000-0000-4000-8000-0000000000a1',
    many: '00000000-0000-4000-8000-0000000000a2',
  };
  const card = (name: string, id = ids[name] ?? name) => ({
    [`question/${id}`]: `.${name} .question-card`,
    [`question/${id}/legend`]: `.${name} legend`,
    [`question/${id}/text`]: `.${name} textarea`,
    [`question/${id}/send`]: `.${name} .primary`,
    [`question/${id}/skip`]: `.${name} .text-button`,
    [`question/${id}/back`]: `.${name} .question-actions .secondary`,
    [`question/${id}/error`]: `.${name} .question-error`,
    ...Object.fromEntries(
      [0, 1, 2].flatMap((at) => [
        [`question/${id}/step-${at + 1}`, `.${name} .question-steps button:nth-child(${at + 1})`],
        [
          `question/${id}/option-${at}/row`,
          `.${name} .question-option:nth-of-type(${at + 1})`,
        ],
        [
          `question/${id}/option-${at}`,
          `.${name} .question-option:nth-of-type(${at + 1}) input`,
        ],
      ]),
    ),
  });
  export const measures = {
    ...card('one'),
    ...card('many'),
    ...card('writing'),
    ...card('empty'),
    'question/closed': '.closed .question-card',
  };
</script>

<script lang="ts">
  import QuestionForm from '$lib/components/QuestionForm.svelte';
  import { draftRequest } from '$lib/question-drafts';
  import type { QuestionRequest } from '$lib/questions';

  const run = '00000000-0000-4000-8000-000000000001';
  const request = (id: string, questions: QuestionRequest['questions']): QuestionRequest => ({
    id,
    revision: 1,
    status: 'pending',
    questions,
  });
  const one = request(ids.one, [
    {
      id: 'format',
      header: 'Format',
      question: 'How should the report read?',
      multiSelect: false,
      options: [
        { label: 'Brief', description: 'A short summary of what changed, for a release note.' },
        {
          label: 'Detailed',
          description:
            'Every step with its reasons, the files it touched and what was checked, so that somebody who was not there can follow it.',
        },
        { label: 'As the last one', description: '' },
      ],
    },
  ]);
  const many = request(ids.many, [
    {
      id: 'format',
      header: 'Format',
      question: 'Choose a format',
      multiSelect: false,
      options: [{ label: 'Brief', description: 'A short summary' }],
    },
    {
      id: 'sections',
      header: 'Sections',
      question: 'Which sections?',
      multiSelect: true,
      options: [
        { label: 'Intro', description: 'Opening context' },
        { label: 'Examples', description: 'Concrete examples' },
      ],
    },
    { id: 'notes', header: 'Notes', question: 'Any extra notes?', multiSelect: false, options: [] },
  ]);
  const draft = draftRequest({
    id: 'writing',
    revision: 3,
    questions: [
      {
        header: 'Theme',
        question: 'Which theme do you prefer?',
        multiSelect: false,
        options: [{ label: 'Dark', description: 'Easy on the eyes' }],
      },
    ],
  });
  const empty = draftRequest({ id: 'empty', revision: 1, questions: [] });
</script>

<!-- As they stand in a reply. -->
<div class="column one" style:left="24px" style:top="0">
  <div class="message-content"><QuestionForm request={one} runId={run} running /></div>
</div>
<div class="column many" style:left="612px" style:top="0">
  <div class="message-content"><QuestionForm request={many} runId={run} running /></div>
</div>
<div class="column writing" style:left="24px" style:top="500px">
  <div class="message-content"><QuestionForm request={draft} runId={run} running writing /></div>
</div>
<div class="column empty" style:left="612px" style:top="560px">
  <div class="message-content"><QuestionForm request={empty} runId={run} running writing /></div>
</div>
<div class="column closed" style:left="24px" style:top="830px">
  <div class="message-content"><QuestionForm request={many} runId={run} running={false} /></div>
</div>

<style>
  .column {
    position: absolute;
    width: 560px;
  }
</style>
