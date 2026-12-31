/**
 * Whether two values serialize to the same JSON, as `JSON.stringify(a) === JSON.stringify(b)`
 * tells, without writing either text. Copies of a conversation share the messages and calls that
 * did not change between them (src/lib/chat-snapshots.ts), and a part both copies share is equal
 * at once, so comparing two copies of a long conversation costs what differs between them. Two
 * such comparisons a poll, each writing megabytes of text twice, held the page for 180 ms of the
 * 430 ms a poll took in a 9.8 MB chat (docs/standards/performance.md).
 *
 * Like the texts it stands for, it tells objects with their keys in another order apart, leaves
 * out keys without a value, and reads a missing array item and a number JSON cannot write as
 * `null`.
 */
export function jsonEqual(a: unknown, b: unknown): boolean {
  // Alone, a value JSON cannot write serializes to nothing at all.
  if (unwritten(a) || unwritten(b)) return unwritten(a) && unwritten(b);
  return same(a, b, false);
}

/**
 * Whether two values hold the same data: as `jsonEqual`, but objects by their fields whatever their
 * order, as the core compares copies of a workspace (`same` in relay_sync/json.rs). A copy read from
 * the relay or the disk has them in its schema's order, and one that got a field from another copy
 * has that last: compared as texts, it counted as edited, and its chat became a conflict copy.
 */
export function sameData(a: unknown, b: unknown): boolean {
  if (unwritten(a) || unwritten(b)) return unwritten(a) && unwritten(b);
  return same(a, b, true);
}

/** What `JSON.stringify` leaves out of an object, and writes as `null` in an array. */
const unwritten = (value: unknown) =>
  value === undefined || typeof value === 'function' || typeof value === 'symbol';

const customized = (value: object) => typeof (value as { toJSON?: unknown }).toJSON === 'function';

function same(a: unknown, b: unknown, anyOrder: boolean): boolean {
  if (a === b) return true;
  if (typeof a === 'number' || typeof b === 'number') {
    // Neither NaN nor an infinity has a JSON form: each is written as `null`.
    const x = typeof a === 'number' && !Number.isFinite(a) ? null : a;
    const y = typeof b === 'number' && !Number.isFinite(b) ? null : b;
    return x === y;
  }
  if (a === null || b === null || typeof a !== 'object' || typeof b !== 'object') return false;
  // A value that writes itself, such as a date, is compared as it writes.
  if (customized(a) || customized(b)) return JSON.stringify(a) === JSON.stringify(b);
  const list = Array.isArray(a);
  if (list !== Array.isArray(b)) return false;
  if (list) {
    const x = a as unknown[];
    const y = b as unknown[];
    if (x.length !== y.length) return false;
    for (let index = 0; index < x.length; index++) {
      const left = x[index];
      const right = y[index];
      if (left === right) continue;
      if (!same(unwritten(left) ? null : left, unwritten(right) ? null : right, anyOrder))
        return false;
    }
    return true;
  }
  const x = a as Record<string, unknown>;
  const y = b as Record<string, unknown>;
  const keys = Object.keys(x);
  const others = Object.keys(y);
  let i = 0;
  let j = 0;
  for (;;) {
    while (i < keys.length && unwritten(x[keys[i]])) i++;
    while (j < others.length && unwritten(y[others[j]])) j++;
    if (i === keys.length || j === others.length) return i === keys.length && j === others.length;
    if (keys[i] !== others[j]) break;
    if (!same(x[keys[i]], y[others[j]], anyOrder)) return false;
    i++;
    j++;
  }
  // From here on the two name their fields in another order.
  if (!anyOrder) return false;
  const left = keys.slice(i).filter((key) => !unwritten(x[key]));
  const right = new Set(others.slice(j).filter((key) => !unwritten(y[key])));
  return (
    left.length === right.size &&
    left.every((key) => right.has(key) && same(x[key], y[key], anyOrder))
  );
}
