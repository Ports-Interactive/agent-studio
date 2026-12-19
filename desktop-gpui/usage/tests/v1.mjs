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
const { AccountUpdateGate, accountUpdateSchema, mergeLiveUsage, canResetUsage } =
  await lib('live-usage');
const pace = await lib('pace');
const balance = await lib('account-balance');
const workflow = await lib('workflow-usage');
const auto = await lib('auto-continue');
const resets = await lib('limit-resets');
const spend = await lib('spend');
const replies = await lib('limit-replies');
const claude = await lib('claude-costs');
const limits = await lib('limit-use');
const costs = await lib('cost-report');
const tools = await lib('tool-presentation');
const files = await lib('file-changes');
const time = await lib('time-report');
const { formatReplyTime } = await lib('replies');

function read(chat) {
  const reader = replies.createReplyReader()([chat]);
  for (;;) {
    const next = reader.next();
    if (next.done) return next.value[0].records;
  }
}

const input = JSON.parse(readFileSync(0, 'utf8'));
const balanceTrace = input.some((t) => t.kind === 'balanceScratch')
  ? (await import('./balance-page.mjs')).default
  : null;
function oracle(test) {
  switch (test.kind) {
    case 'locale': {
      const { ms, locale } = test;
      const when = new Date(ms);
      const fields = [
        { hour: 'numeric' },
        { hour: 'numeric', minute: '2-digit' },
        { hour: '2-digit', minute: '2-digit' },
        { hour: '2-digit', minute: '2-digit', hourCycle: 'h23' },
        { hour: 'numeric', minute: '2-digit', second: '2-digit' },
        { weekday: 'short' },
        { weekday: 'long' },
        { month: 'short', day: 'numeric' },
        { weekday: 'long', month: 'short', day: 'numeric' },
        { weekday: 'short', month: 'short', day: 'numeric' },
        { weekday: 'short', month: 'short', day: 'numeric', year: 'numeric' },
        { month: 'short' },
        { month: 'long', year: 'numeric' },
        { month: 'short', day: 'numeric', year: 'numeric' },
        { month: 'numeric', day: 'numeric', year: 'numeric' },
      ];
      return fields.map((options) =>
        new Intl.DateTimeFormat(locale, { ...options, timeZone: 'UTC' })
          .format(when)
          .replace(/[\u00a0\u202f]/g, ' '),
      );
    }
    case 'usageDate': {
      const { zone, now, ms } = test;
      process.env.TZ = zone;
      const labels = [
        usage.checkedLabel(ms / 1000, now),
        usage.resetLabel(ms / 1000, now),
        auto.continueLabel(new Date(ms).toISOString(), now),
      ];
      process.env.TZ = 'UTC';
      return labels;
    }
    case 'timeLabel':
      return [
        formatReplyTime(test.ms),
        time.timeMark(test.ms),
        time.timeTicks(test.ms, test.most),
        time.timeShare(test.ms / 100000),
      ];
    case 'timeKinds':
      return [
        time.timeKinds.map((key) => [
          key,
          time.timeKindNames[key],
          time.timeKindHints[key],
          time.kindFamily[key],
        ]),
        time.timeFamilies.map((key) => [key, time.timeFamilyNames[key]]),
      ];
    case 'time': {
      const report = time.timeReport(test.messages, { folder: test.folder });
      return [
        report,
        time.hasTimeDetails(report),
        time.measurementsText(report.measurements),
        time.requestsText(report),
        time.makeupText(report.families),
        report.agents.map(time.agentOutcome),
        report.ran.map(time.timedCallCount),
        time.timeReportMarkdown(report, { title: test.title, scope: test.scope, rows: test.rows }),
      ];
    }
    case 'command':
      return [tools.primaryCommand(test.command), tools.commandKind(test.command)];
    case 'file':
      return [
        tools.fileLanguage(test.path),
        tools.fileTypeIcon(test.path),
        files.relativeFilePath(test.path, test.base ?? undefined),
      ];
    case 'base':
      return files.fileChangeBase(test.paths, test.folder ?? undefined);
    case 'tool':
      return [
        tools.toolVisual(test.tool, test.options),
        tools.connectedTool(test.tool),
        tools.claudeAiArtifactTitle(test.tool),
        tools.publishesClaudeAiArtifact(test.tool),
      ];
    case 'costLabels': {
      const { n } = test;
      return [
        costs.costText(n, 'cost'),
        costs.costText(n, 0),
        costs.costMark(n, 'cost'),
        costs.costMark(n, 0),
        costs.costChange(n, 123.05),
        costs.normalText(n),
        costs.normalMark(n),
        costs.hoursText(n),
        costs.axisTicks(n),
        costs.normalTicks([n]),
      ];
    }
    case 'costFacts': {
      const { records, fleet, live, now, zone, colors } = test;
      process.env.TZ = zone;
      const facts = costs.costFacts(
        { records, keys: limits.accountKeys(fleet), readings: live },
        now,
      );
      const accountColors = costs.costAccountColors(
        facts,
        fleet,
        new Map(Object.entries(colors).map(([id, color]) => [id, { color }])),
      );
      const modelColors = costs.costModelColors(facts);
      process.env.TZ = 'UTC';
      return {
        ...facts,
        accounts: Object.fromEntries(
          Array.from(facts.accounts, ([key, value]) => [
            key,
            { ...value, connections: Object.fromEntries(value.connections) },
          ]),
        ),
        models: Object.fromEntries(facts.models),
        accountColors: Object.fromEntries(
          Array.from(accountColors, ([key, item]) => [key, item.color]),
        ),
        modelColors: Object.fromEntries(modelColors),
      };
    }
    case 'report': {
      const { facts, filter, range, zone, now, room, split, measure, rate } = test;
      process.env.TZ = zone;
      const n = facts.limits.length;
      const period = costs.costPeriod(range, facts, now);
      const shown = costs.inPeriod(facts.facts, period, filter);
      const before = period.before;
      const was = before && costs.inPeriod(facts.facts, before, filter);
      const tally = costs.tallyOf(shown, n);
      const beforeTally = before && costs.tallyOf(was, n, before.to);
      const groups = costs.tallyBy(shown, n, split);
      const rows = costs.costRows(
        groups,
        before && costs.tallyBy(was, n, split, before.to),
        n,
        measure,
        rate,
        ['empty'],
      );
      const cut = costs.costBuckets(shown, period, room);
      const ranked = costs.topSeries(groups, measure, 4);
      const series = ranked.rest ? [...ranked.top, ''] : ranked.top;
      const buckets = cut.buckets.map((b) => [
        b.start,
        b.end,
        costs.seriesParts(
          b.facts,
          n,
          measure,
          split,
          series.map((key) => ({ key })),
        ),
        costs.bucketNames(b, cut.unit, cut.buckets.length),
      ]);
      const hours = costs.costHours(shown, n);
      const norm = costs.hoursAgainstNormal(shown, 0);
      const value = (t) => costs.costValue(t, measure, rate);
      process.env.TZ = 'UTC';
      return {
        period,
        tally,
        beforeTally,
        rows,
        unit: cut.unit,
        series,
        buckets,
        missing: costs.uncountedReplies(facts, period, filter),
        timed: costs.timedSince(facts, shown),
        hours: hours.hours.map(value),
        cells: hours.cells.map((row) => row.map(value)),
        weekdays: hours.weekdays.map(value),
        norm,
        value: value(tally),
        full: costs.fullLimit(tally, measure),
        note: costs.rateNote(tally, measure),
      };
    }
    case 'estimate': {
      const parts = [];
      const live = test.live.map((snapshot) => ({
        connectionId: snapshot.connectionId,
        provider: snapshot.provider,
        snapshot,
      }));
      const e = limits.estimateLimitUse(
        test.records,
        limits.accountKeys(test.fleet),
        live,
        test.now / 1000,
        parts,
      );
      const rows = Array.from(e.byChat, ([id, uses]) => [
        id,
        limits.limitRows(limits.limitTotals(uses)),
      ]);
      return {
        estimate: {
          byRun: Object.fromEntries(e.byRun),
          byChat: Object.fromEntries(e.byChat),
          weights: Object.fromEntries(
            Array.from(e.weights, ([id, m]) => [id, Object.fromEntries(m)]),
          ),
        },
        rows: Object.fromEntries(rows),
        parts: parts.map((p) => ({ ...p, record: p.record.run })),
        shares: Array.from(e.byChat, ([id, uses]) => [
          id,
          limits.windowShare(uses, 'claude:work', test.bar),
        ]),
      };
    }
    case 'own':
      return claude.ownCosts(test.replies);
    case 'accountChanges':
      return spend.accountChanges(test.message);
    case 'spend':
      return {
        spend: spend.chatSpend(test.chat),
        records: read(test.chat),
        costs: Object.fromEntries(claude.claudeCosts(test.chat.messages)),
      };
    case 'tokens':
      return {
        tokens: spend.replyTokens(test.provider, test.usage, test.previous),
        weight: replies.replyWeight(
          test.provider,
          test.usage,
          test.previous,
          test.fast,
          test.model,
        ),
        codex: replies.codexRates(test.model),
        gemini: replies.geminiRates(test.model),
      };
    case 'context': {
      const { chat, settings, draft, model, snapshot } = test;
      const reading = usage.contextFor(chat, settings, draft, model, snapshot);
      return {
        reading,
        pace: pace.contextPace(chat, settings, reading),
        warning: pace.forecastWarning(reading),
        total: usage.recordedUsage(chat),
      };
    }
    case 'reset':
      return resets.namedReset(test.text, test.provider, test.now);
    case 'continue': {
      const { chat, snapshot, now, read } = test;
      const last = chat.messages.at(-1);
      const wait = resets.limitWait(last, chat.settings.provider);
      return {
        step: auto.continueStep(chat, snapshot, now, read),
        active: auto.goesOnByItself(chat),
        waiting: auto.waitingPlan(chat) ?? null,
        held: auto.heldUntil(chat) ?? null,
        fruitless: auto.fruitlessContinues(chat.messages),
        limited: resets.atLimit(chat, now),
        wait: wait ?? null,
        percent: wait ? resets.limitLeft(wait, now) : null,
      };
    }
    case 'pace':
      return pace.quotaPace(test.window, test.snapshot, test.now, test.failed, test.renewing);
    case 'credits':
      return usage.creditReading(test.provider, test.snapshot);
    case 'balanceScratch':
      return balanceTrace(test, balance);
    case 'balance':
      return balance.balancedAccount(test.accounts, test.settings, test.now, test.current);
    case 'pool':
      return balance.poolUsage(test.provider, test.readings, test.now);
    case 'windows': {
      const { snapshot, settings, checking, expected, now } = test;
      return {
        visible: usage.visibleLimits(snapshot, settings, checking, expected),
        account: usage.accountLimits(snapshot, settings.provider, checking),
        exhausted: workflow.exhaustedUntil(snapshot, settings, now),
        eligible: canResetUsage(snapshot),
      };
    }
    case 'live': {
      const gate = new AccountUpdateGate();
      let reading = test.reading;
      return test.events.map((event) => {
        const parsed = accountUpdateSchema.safeParse(event);
        if (!parsed.success) return 'invalid';
        const update = parsed.data;
        const previous = gate.get(update.connectionId);
        if (!gate.accept(update)) return false;
        const changed =
          update.accountChanged > 0 &&
          (previous?.epoch !== update.epoch || previous?.accountChanged !== update.accountChanged);
        reading = mergeLiveUsage(changed ? undefined : reading, update);
        return reading;
      });
    }
    case 'cache': {
      let saved = test.saved;
      const cache = usageCache(() => ({
        getItem: () => saved,
        setItem: (_, v) => {
          saved = v;
        },
        removeItem: () => {
          saved = undefined;
        },
      }));
      const known = new Set(test.known);
      const loaded = cache.load('desktop', known);
      cache.save('desktop', loaded, known);
      return { loaded, saved: saved ? JSON.parse(saved) : null };
    }
    default:
      throw Error('unsupported case ' + test.kind);
  }
}
process.stdout.write(JSON.stringify(input.map(oracle)));
