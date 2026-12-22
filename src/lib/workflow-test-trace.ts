import { appendFileSync } from 'node:fs';
import type { Conversation } from './domain';
import type { RunDriver, RunWriter, WorkflowHost } from './workflow-engine';

/**
 * Opt-in: writes what the drivers of the unit tests do to the file `WORKFLOW_CASES` names, an
 * operation a line, for the app's port of the engine to be compared with
 * (src-tauri/core/src/workflows/differential_tests.rs, scripts/workflow-cases.mjs): the run
 * before and after, what the page showed the driver, what the driver did to the page and to the
 * store in order, and the ids it made.
 */
type Entry = { name: string; args: unknown[]; result?: unknown; error?: string; chat?: unknown };
type Operation = {
  driver: RunDriver;
  /** Another driver's operation ran meanwhile, so whose each thing is cannot be told. */
  mixed?: true;
  chats: Conversation[];
  reads: Entry[];
  writes: Entry[];
  puts: Entry[];
  ids: string[];
};

const reads = new Set([
  'now',
  'self',
  'fleet',
  'online',
  'readiness',
  'usage',
  'leastUsed',
  'knownRun',
  'definition',
  'computers',
  'accounts',
]);
// What the page answers from the chats themselves, which each operation records as they were.
const chatReads = new Set(['conversation', 'conversations']);
const copy = <T>(value: T): T =>
  value === undefined ? value : (JSON.parse(JSON.stringify(value)) as T);
const message = (error: unknown) => String(error).replace(/^Error: /, '');
let traces = 0;

export function workflowTrace(
  file: string,
  page: WorkflowHost,
  conversations: Map<string, Conversation>,
) {
  // Each test file runs in a process of its own.
  const trace = `${process.pid}-${traces++}`;
  let current: Operation | undefined;
  let inPage = 0;
  const makeId = crypto.randomUUID.bind(crypto);
  crypto.randomUUID = () => {
    const id = makeId();
    if (current && !inPage) current.ids.push(id);
    return id;
  };
  /** Calls the page, recording what it was asked and answered. */
  function call(list: 'reads' | 'writes', name: string, work: (...args: never[]) => unknown) {
    return (...args: unknown[]) => {
      const operation = current;
      const entry: Entry = { name, args: copy(args) };
      const settle = (done: Partial<Entry>) => {
        Object.assign(entry, done);
        const chat = conversations.get(
          typeof args[0] === 'string' ? args[0] : ((args[0] as { id?: string })?.id ?? ''),
        );
        if (list === 'writes' && chat) entry.chat = copy(chat);
      };
      operation?.[list].push(entry);
      inPage++;
      let result: unknown;
      try {
        result = work(...(args as never[]));
      } catch (error) {
        settle({ error: message(error) });
        throw error;
      } finally {
        inPage--;
      }
      if (!(result instanceof Promise)) {
        settle({ result: copy(result) });
        return result;
      }
      return result.then(
        (value) => {
          settle({ result: copy(value) });
          return value;
        },
        (error) => {
          settle({ error: message(error) });
          throw error;
        },
      );
    };
  }
  /** The page as a driver sees it, whatever a test replaced of it since. */
  const watched = <T extends object>(page: T, prefix = ''): T =>
    new Proxy(page, {
      get(target, name: string) {
        const value = target[name as keyof T] as unknown;
        if (chatReads.has(name)) return value;
        if (name === 'screens' || name === 'commands') return watched(value as object, `${name}.`);
        return call(
          reads.has(name) && !prefix ? 'reads' : 'writes',
          prefix + name,
          value as (...args: never[]) => unknown,
        );
      },
    });
  /** Records one operation of a driver. */
  async function operation<T>(
    driver: RunDriver,
    op: string,
    args: unknown[],
    work: () => Promise<T> | T,
  ): Promise<T> {
    if (current) {
      if (current.driver !== driver) current.mixed = true;
      return work();
    }
    const before = copy(driver.run);
    const { revision, suspended } = driver;
    const chats = copy([...conversations.values()]);
    // What a driver may ask at any time, whether the window's asked it or not.
    const always = (['now', 'self', 'fleet', 'computers', 'accounts'] as const).map((name) => ({
      name,
      args: [],
      result: copy(page[name]()),
    }));
    const seen = { chats, reads: always, writes: [], puts: [], ids: [] };
    const recorded: Operation = { ...seen, driver };
    current = recorded;
    const ended = (done: object) => {
      current = undefined;
      const { run, removed } = driver;
      const after = { run, revision: driver.revision, removed };
      if (recorded.mixed) return;
      const line = { trace, id: driver.id, op, args, before, revision, suspended, after };
      appendFileSync(file, `${JSON.stringify({ ...line, ...seen, ...done })}\n`);
    };
    try {
      const result = await work();
      ended({ result: result ?? null });
      return result;
    } catch (error) {
      ended({ error: message(error) });
      throw error;
    }
  }
  return {
    host: (host: WorkflowHost) => watched(host),
    writer: (writer: RunWriter): RunWriter => ({
      async put(id, expected, body, events) {
        const entry: Entry = { name: 'put', args: copy([id, expected, body, events]) };
        current?.puts.push(entry);
        const result = await writer.put(id, expected, body, events);
        entry.result = copy(result);
        return result;
      },
    }),
    follow(driver: RunDriver) {
      const { tick, stop, absorb } = driver;
      driver.tick = (mission) =>
        operation(driver, mission || driver.run.mode === 'static' ? 'tick' : 'commands', [], () =>
          tick.call(driver, mission),
        );
      driver.stop = (text, status) =>
        operation(driver, 'stop', [text, status ?? 'stopped'], () =>
          stop.call(driver, text, status),
        );
      driver.absorb = (theirs, revision) => {
        // It answers at once, so its line is written by the operation that follows.
        void operation(driver, 'absorb', [copy(theirs), revision], () =>
          absorb.call(driver, theirs, revision),
        );
      };
      traced.set(driver, (op, args, work) => operation(driver, op, args, work));
      return driver;
    },
  };
}

type Recorder = <T>(op: string, args: unknown[], work: () => Promise<T>) => Promise<T>;
const traced = new WeakMap<RunDriver, Recorder>();
/** Records a call of a driver's orchestrator, where the driver is followed. */
export const tracedCall = <T>(
  driver: RunDriver,
  args: unknown[],
  work: () => Promise<T>,
): Promise<T> => traced.get(driver)?.('call', args, work) ?? work();
