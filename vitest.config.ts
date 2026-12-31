import { defineConfig } from 'vitest/config';
import { changelog } from './vite.config.js';
const ci = !!process.env.CI;
export default defineConfig({
  plugins: [changelog()],
  test: {
    include: ['src/**/*.test.ts'],
    environment: 'node',
    maxWorkers: ci ? 1 : undefined,
    // Only for a test that hangs: CI is slow, and a computer that builds for other chats is as well.
    testTimeout: 60_000,
  },
});
