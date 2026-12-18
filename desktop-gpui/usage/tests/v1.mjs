// A test-only resolver for the extensionless imports that Vite handles in 1.x.
// Never wrap package files or execute production storage/transport entry points.
import { readFileSync } from 'node:fs';
import { registerHooks } from 'node:module';
import { extname } from 'node:path';
registerHooks({
  resolve(name, context, next) {
    if (context.parentURL?.endsWith('.ts') && name.startsWith('./') && !extname(name))
      return next(name + '.ts', context);
    return next(name, context);
  },
});
const lib = (name) => import('../../../src/lib/' + name + '.ts');
const usage = await lib('usage');
const { usageCache } = await lib('usage-cache');
const { AccountUpdateGate, accountUpdateSchema, mergeLiveUsage, canResetUsage } = await lib('live-usage');
const pace = await lib('pace');
const balance = await lib('account-balance');
const workflow = await lib('workflow-usage');
const auto = await lib('auto-continue');
const resets = await lib('limit-resets');
const spend = await lib('spend');
const replies = await lib('limit-replies');
const claude = await lib('claude-costs');
const limits = await lib('limit-use');

function read(chat) {
  const reader = replies.createReplyReader()([chat]);
  for (;;) {
    const next = reader.next();
    if (next.done) return next.value[0].records;
  }
}

const input = JSON.parse(readFileSync(0,'utf8'));
function oracle(test) {
  switch (test.kind) {
    case 'estimate': {
      const parts=[];
      const live=test.live.map((snapshot)=>({connectionId:snapshot.connectionId,provider:snapshot.provider,snapshot}));
      const e=limits.estimateLimitUse(test.records,limits.accountKeys(test.fleet),live,test.now/1000,parts);
      const rows = Array.from(e.byChat,([id,uses])=>[id,limits.limitRows(limits.limitTotals(uses))]);
      return {
        estimate:{
          byRun:Object.fromEntries(e.byRun),
          byChat:Object.fromEntries(e.byChat),
          weights:Object.fromEntries(Array.from(e.weights,([id,m])=>[id,Object.fromEntries(m)]))
        },
        rows:Object.fromEntries(rows),
        parts:parts.map(p=>({...p,record:p.record.run})),
        shares:Array.from(e.byChat,([id,uses])=>[id,limits.windowShare(uses,'claude:work',test.bar)]),
      };
    }
    case 'own':
      return claude.ownCosts(test.replies);
    case 'spend':
      return {
        spend:spend.chatSpend(test.chat),
        records:read(test.chat),
        costs:Object.fromEntries(claude.claudeCosts(test.chat.messages)),
      };
    case 'tokens':
      return {
        tokens:spend.replyTokens(test.provider,test.usage,test.previous),
        weight:replies.replyWeight(test.provider,test.usage,test.previous,test.fast,test.model),
        codex:replies.codexRates(test.model),
        gemini:replies.geminiRates(test.model),
      };
    case 'context': {
      const {chat,settings,draft,model,snapshot}=test;
      const reading=usage.contextFor(chat,settings,draft,model,snapshot);
      return {reading, pace:pace.contextPace(chat,settings,reading),warning:pace.forecastWarning(reading),total:usage.recordedUsage(chat)};
    }
    case 'reset':
      return resets.namedReset(test.text,test.provider,test.now);
    case 'continue': {
      const {chat,snapshot,now,read}=test;
      const last=chat.messages.at(-1);
      const wait=resets.limitWait(last,chat.settings.provider);
      return {
        step:auto.continueStep(chat,snapshot,now,read),
        active:auto.goesOnByItself(chat),
        waiting:auto.waitingPlan(chat)??null,
        held:auto.heldUntil(chat)??null,
        fruitless:auto.fruitlessContinues(chat.messages),
        limited:resets.atLimit(chat,now),
        wait:wait??null,
        percent:wait?resets.limitLeft(wait,now):null,
      };
    }
    case 'pace':
      return pace.quotaPace(test.window,test.snapshot,test.now,test.failed,test.renewing);
    case 'credits':
      return usage.creditReading(test.provider,test.snapshot);
    case 'balance':
      return balance.balancedAccount(test.accounts,test.settings,test.now,test.current);
    case 'pool':
      return balance.poolUsage(test.provider,test.readings,test.now);
    case 'windows': {
      const {snapshot, settings, checking, expected, now} = test;
      return {
        visible:usage.visibleLimits(snapshot, settings, checking, expected),
        account:usage.accountLimits(snapshot, settings.provider, checking),
        exhausted:workflow.exhaustedUntil(snapshot, settings, now),
        eligible:canResetUsage(snapshot),
      };
    }
    case 'live': {
      const gate = new AccountUpdateGate();
      let reading = test.reading;
      return test.events.map((event) => {
        const parsed = accountUpdateSchema.safeParse(event);
        if (!parsed.success) return 'invalid';
        const update=parsed.data;
        const previous=gate.get(update.connectionId);
        if (!gate.accept(update)) return false;
        const changed=update.accountChanged>0 && (previous?.epoch!==update.epoch||previous?.accountChanged!==update.accountChanged);
        reading=mergeLiveUsage(changed?undefined:reading,update);
        return reading;
      });
    }
    case 'cache': {
      let saved = test.saved;
      const cache = usageCache(() => ({
        getItem:() => saved,
        setItem:(_,v) => {saved=v;},
        removeItem:()=>{saved=undefined;},
      }));
      const known=new Set(test.known);
      const loaded=cache.load('desktop',known);
      cache.save('desktop',loaded,known);
      return {loaded, saved:saved?JSON.parse(saved):null};
    }
    default: throw Error('unsupported case ' + test.kind);
  }
}
process.stdout.write(JSON.stringify(input.map(oracle)));
