// The thread that works out the limit estimate (src/lib/limit-thread.ts). What this imports runs in the
// thread too, and a thread takes plain values alone: limit-use.ts imports types, and nothing of the page.
/// <reference lib="webworker" />
import { createLimitEstimate, type LimitChange } from './limit-use';

const thread = self as unknown as DedicatedWorkerGlobalScope;
const estimate = createLimitEstimate();
thread.onmessage = ({ data }: MessageEvent<LimitChange>) => thread.postMessage(estimate(data));
