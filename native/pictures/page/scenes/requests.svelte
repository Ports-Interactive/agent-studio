<script module lang="ts">
  import type { ElicitationField, ElicitationReceipt } from '$lib/elicitations';
  import { standForms } from '../transport';

  const run = '00000000-0000-4000-8000-000000000001';
  /** A request's id, as an answer is held to name it. */
  const of = (id: number) => `00000000-0000-4000-8000-0000000000b${id}`;
  const receipt = (id: number, mode: 'form' | 'url'): ElicitationReceipt => ({
    ...{ id: of(id), runId: run, revision: 1, status: 'pending', mode },
    serverName: 'Booking server',
  });
  const field = (
    key: string,
    kind: ElicitationField['kind'],
    more: Partial<ElicitationField> = {},
  ): ElicitationField => ({
    ...{ key, title: key, description: '', kind, required: true, options: [] },
    ...{ minLength: null, maxLength: null, minimum: null, maximum: null },
    ...{ minItems: null, maxItems: null, format: null, pattern: null, default: null },
    ...more,
  });
  const message = 'Confirm your booking details.';
  const fields = [
    field('Name', 'string', { minLength: 2 }),
    field('Guests', 'integer', { minimum: 1, maximum: 6, default: 2 }),
    field('Window seat', 'boolean'),
    field('Meal', 'string', {
      description: 'Served an hour after the start.',
      default: 'veg',
      options: [
        { value: 'veg', label: 'Vegetarian' },
        { value: 'standard', label: 'Standard' },
      ],
    }),
    field('Extras', 'array', {
      required: false,
      default: ['tea'],
      options: [
        { value: 'tea', label: 'Tea' },
        { value: 'water', label: 'Water' },
      ],
    }),
    field('Code', 'string', { required: false, pattern: '^[A-Z]{3}$' }),
  ];
  const page = 'https://example.com/booking?nonce=8f14e45fceea167a5a36dedd4bea2543';
  standForms({
    [of(1)]: { ...receipt(1, 'form'), message, fields, url: null },
    [of(2)]: { ...receipt(2, 'url'), message, fields: [], url: page },
  });
  const card = (name: string, id: number) => {
    const card = `elicitation/${of(id)}`;
    return {
      [card]: `.${name} .elicitation`,
      [`${card}/send`]: `.${name} form > .primary`,
      [`${card}/open`]: `.${name} .destination + .secondary`,
      [`${card}/decline`]: `.${name} .actions .secondary:nth-last-child(2)`,
      [`${card}/cancel`]: `.${name} .actions .secondary:last-child`,
      [`${card}/continue`]: `.${name} .actions .primary`,
      [`${card}/error`]: `.${name} [role='alert']`,
    };
  };
  const form = `elicitation/${of(1)}`;
  export const measures = {
    ...card('form', 1),
    ...card('url', 2),
    ...card('lost', 3),
    [`${form}/Name`]: '.form fieldset:nth-of-type(1) input',
    [`${form}/Guests`]: '.form fieldset:nth-of-type(2) input',
    [`${form}/Window seat`]: '.form fieldset:nth-of-type(3) .picker-trigger',
    [`${form}/Meal`]: '.form fieldset:nth-of-type(4) .picker-trigger',
    [`${form}/Extras/Tea`]: '.form fieldset:nth-of-type(5) .choice:nth-of-type(1) input',
    [`${form}/Extras/Water`]: '.form fieldset:nth-of-type(5) .choice:nth-of-type(2) input',
    [`${form}/Extras/clear`]: '.form fieldset:nth-of-type(5) .text-button',
    [`${form}/Code`]: '.form fieldset:nth-of-type(6) input',
    [`elicitation/${of(4)}`]: '.accepted .elicitation-receipt',
    [`elicitation/${of(5)}`]: '.closed .elicitation-receipt',
  };
</script>

<script lang="ts">
  import ElicitationForm from '$lib/components/ElicitationForm.svelte';
</script>

<div class="column form" style:left="24px" style:top="0">
  <ElicitationForm receipt={receipt(1, 'form')} runId={run} running />
</div>
<div class="column url" style:left="612px" style:top="0">
  <ElicitationForm receipt={receipt(2, 'url')} runId={run} running />
</div>
<div class="column lost" style:left="612px" style:top="300px">
  <ElicitationForm receipt={receipt(3, 'form')} runId={run} running />
</div>
<div class="column accepted" style:left="612px" style:top="480px">
  <ElicitationForm
    receipt={{ ...receipt(4, 'form'), status: 'accepted', revision: 2 }}
    runId={run}
    running
  />
</div>
<div class="column closed" style:left="612px" style:top="520px">
  <ElicitationForm receipt={receipt(5, 'form')} runId={run} running={false} />
</div>

<style>
  .column {
    position: absolute;
    width: 560px;
  }
</style>
