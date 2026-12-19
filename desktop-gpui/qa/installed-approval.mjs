// Only this test driver can translate a phone action to 'first' or 'second'.
// Never forward even a validated request to the installed provider. Rust
// constructs a new one from its own prompts, profile, model and location.
import { isDeepStrictEqual } from 'node:util';

export function nativeSelection(argv) {
  const [provider, flag, ...options] = argv;
  const haiku = provider === 'claude' && options.includes('--haiku');
  const structured = provider !== 'gemini' && options.includes('--structured');
  const compact = provider !== 'gemini' && options.includes('--compact');
  const plan = provider === 'codex' && options.includes('--plan');
  if (
    !['codex', 'claude', 'gemini'].includes(provider) ||
    flag !== '--use-installed-login' ||
    new Set(options).size !== options.length ||
    [plan, structured, compact].filter(Boolean).length > 1 ||
    options.some(
      (option) =>
        !(option === '--haiku' && haiku) &&
        !(option === '--structured' && structured) &&
        !(option === '--compact' && compact) &&
        !(option === '--plan' && plan),
    )
  )
    throw Error('Specify a provider and --use-installed-login only with authorization to use its quota.');
  return { provider, haiku, structured, compact, plan };
}

export function checkProposal(proposal, step) {
  const plans = proposal.proposedPlans ?? [];
  return {
    provider: proposal.role === 'assistant' && proposal.settings?.provider === 'codex',
    plan: proposal.settings?.planMode === true,
    complete: proposal.status === 'complete',
    proposed: Array.isArray(plans) && plans.length === 1 && plans[0]?.complete === true,
    matched: typeof plans[0]?.text === 'string' && plans[0].text.trim() === step,
    usage: !!proposal.usage,
  };
}

export function selection(argv) {
  const [provider, flag, ...options] = argv;
  if (
    !['codex', 'claude', 'gemini'].includes(provider) ||
    flag !== '--use-installed-login' ||
    new Set(options).size !== options.length ||
    options.some((value) => value !== '--webkit' && !(provider === 'claude' && value === '--haiku'))
  )
    throw Error('Expected a provider and explicit authorization to use its installed login.');
  return {
    provider,
    webkit: options.includes('--webkit'),
    ...(options.includes('--haiku') ? { haiku: true } : {}),
  };
}

export function approve(job, context, previous) {
  const { provider, chat, fleet, prompts, word } = context;
  const [connection] = fleet.connections;
  const request = job.args?.request;
  const { agent, messages } = request ?? {};
  if (
    job.method !== 'run' ||
    job.target !== connection.environmentId ||
    job.args.connectionId !== connection.id ||
    request?.conversationId !== chat ||
    agent?.provider !== provider ||
    agent.connectionId !== connection.id
  )
    throw Error('route');
  if (
    request.location != null ||
    request.nativeSession != null ||
    request.accountSwitch ||
    request.workflowAssistant ||
    request.takeOver != null ||
    request.goal != null ||
    request.mission != null ||
    request.review != null ||
    request.forked ||
    request.forkedFrom?.length ||
    request.compact ||
    agent.instructions ||
    (agent.model ?? '') !== (context.model ?? '') ||
    !!agent.planMode !== (provider === 'gemini') ||
    agent.reasoning ||
    agent.fastMode ||
    agent.outputSchema
  )
    throw Error('settings');
  if (
    previous.length > 1 ||
    previous.includes(job.id) ||
    request.runId !== job.id ||
    request.lastReply?.runId !== previous.at(-1)
  )
    throw Error('sequence');
  const expected = [{ role: 'user', text: prompts[0] }];
  if (previous.length)
    expected.push({ role: 'assistant', text: word }, { role: 'user', text: prompts[1] });
  if (!isDeepStrictEqual(messages, expected)) throw Error('content');
  return previous.length ? 'second' : 'first';
}
