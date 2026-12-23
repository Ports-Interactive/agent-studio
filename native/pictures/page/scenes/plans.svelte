<script module lang="ts">
  const approval = (name: string) => ({
    [`plan/${name}`]: `.${name} .plan-approval`,
    [`plan/${name}/approve`]: `.${name} .actions .primary`,
    [`plan/${name}/decline`]: `.${name} .actions .secondary`,
    [`plan/${name}/proposal`]: `.${name} .proposed-plan`,
  });
  export const measures = {
    ...approval('enter'),
    ...approval('exit'),
    ...approval('approved'),
    ...approval('declined'),
    ...approval('gone'),
    'proposal/drafting/p': '.drafting .proposed-plan',
    'proposal/finished/p': '.finished .proposed-plan',
    'proposal/stopped/p': '.stopped .proposed-plan',
    'implement/finished': '.finished .implement-plan',
    'implement/finished/yes': '.finished .implement-plan .primary',
  };
</script>

<script lang="ts">
  import ImplementPlan from '$lib/components/ImplementPlan.svelte';
  import PlanApproval from '$lib/components/PlanApproval.svelte';
  import ProposedPlan from '$lib/components/ProposedPlan.svelte';
  import type { QuestionRequest } from '$lib/questions';

  const run = '00000000-0000-4000-8000-000000000001';
  const text = 'Add a greeting to the start page, and check it in both themes.';
  const request = (
    id: string,
    planApproval: QuestionRequest['planApproval'],
    more: Partial<QuestionRequest> = {},
  ): QuestionRequest => ({
    ...{ id, revision: 1, status: 'pending', planApproval },
    questions: [
      { id: 'approval', header: 'Plan mode', question: 'Approve?', multiSelect: false, options: [] },
    ],
    ...more,
  });
  const decided = (id: string, value: string): Partial<QuestionRequest> => ({
    status: 'answered',
    response: { requestId: id, skipped: false, answers: [{ id: 'approval', values: [value] }] },
  });
</script>

<div class="column enter" style:left="24px" style:top="0">
  <PlanApproval request={request('enter', { action: 'enter' })} runId={run} running />
</div>
<div class="column exit" style:left="24px" style:top="150px">
  <PlanApproval request={request('exit', { action: 'exit', text })} runId={run} running />
</div>
<div class="column approved" style:left="24px" style:top="400px">
  <PlanApproval
    request={request('approved', { action: 'exit', text }, decided('approved', 'Approve'))}
    runId={run}
    running
  />
</div>
<div class="column declined" style:left="24px" style:top="580px">
  <PlanApproval
    request={request('declined', { action: 'enter' }, decided('declined', 'Decline'))}
    runId={run}
    running={false}
  />
</div>
<div class="column gone" style:left="612px" style:top="580px">
  <PlanApproval request={request('gone', { action: 'enter' })} runId={run} running={false} />
</div>
<div class="column drafting" style:left="612px" style:top="0">
  <ProposedPlan {text} complete={false} running />
</div>
<div class="column finished" style:left="612px" style:top="150px">
  <ProposedPlan {text} />
  <ImplementPlan implement={() => {}} />
</div>
<div class="column stopped" style:left="612px" style:top="400px">
  <ProposedPlan {text} complete={false} truncated />
</div>

<style>
  .column {
    position: absolute;
    width: 560px;
  }
</style>
