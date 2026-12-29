import type { Repository } from './chat-worktrees';
import type { ChatLocation } from './domain';
import { jsonEqual } from './json-equal';
import { locationKey } from './locations';

/**
 * The git repositories of the folders new chats start in (docs/WORKTREES.md), as their computers
 * last read them. A reading stays until the next one, in this window's memory alone.
 */
export class Repositories {
  #known = $state.raw<Record<string, Repository>>({});
  /** The folders not read since worktrees went elsewhere. */
  #before = new Set<string>();
  #reading = new Map<string, Promise<Repository | undefined>>();
  readonly #read: (location: ChatLocation) => Promise<Repository>;

  constructor(read: (location: ChatLocation) => Promise<Repository>) {
    this.#read = read;
  }

  at(location: ChatLocation): Repository | undefined {
    return this.#known[locationKey(location)];
  }

  /** The same, unless where its worktrees go is yet to be read again (`moved`). */
  whole(location: ChatLocation): Repository | undefined {
    return this.#before.has(locationKey(location)) ? undefined : this.at(location);
  }

  /** Reads a folder's repository again. One that cannot be read stays as it was. */
  read(location: ChatLocation): Promise<Repository | undefined> {
    const key = locationKey(location);
    const under = this.#reading.get(key);
    if (under) return under;
    const readings = this.#reading;
    const reading = this.#read({ ...location })
      .then((repository) => {
        // One begun before every folder was forgotten is no longer wanted.
        if (readings !== this.#reading) return repository;
        this.#before.delete(key);
        if (!jsonEqual(this.#known[key], repository))
          this.#known = { ...this.#known, [key]: repository };
        return repository;
      })
      .catch(() => this.#known[key])
      .finally(() => readings.delete(key));
    readings.set(key, reading);
    return reading;
  }

  /** Forgets where worktrees go, as does whatever is being read. All else stays until it is read again. */
  moved() {
    const known = Object.entries(this.#known);
    this.#known = Object.fromEntries(known.map(([key, { apart: _, ...rest }]) => [key, rest]));
    this.#before = new Set(known.map(([key]) => key));
    this.#reading = new Map();
  }

  /** Forgets every folder, as when the workspace changes. */
  clear() {
    this.#known = {};
    this.#before.clear();
    this.#reading = new Map();
  }
}
