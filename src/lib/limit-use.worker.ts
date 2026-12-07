// The thread that works out the limit estimate (src/lib/limit-thread.ts).
/// <reference lib="webworker" />
import { createLimitEstimate, type LimitChange } from './limit-use';

const thread = self as unknown as DedicatedWorkerGlobalScope;
const estimate = createLimitEstimate();
thread.onmessage = ({ data }: MessageEvent<LimitChange>) => thread.postMessage(estimate(data));
