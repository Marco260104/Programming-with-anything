import { defineConfig } from 'vitest/config';

export default defineConfig({
  test: {
    include: ['test/**/*.test.ts'],
    environment: 'node',
    // Real filesystem, child processes, and HTTP need a 30-second test and hook timeout.
    testTimeout: 30_000,
    hookTimeout: 30_000,
    // CI retries timing-sensitive tests and reports every test that needs a retry.
    retry: Number(process.env.PROGRAMMING_WITH_ANYTHING_TEST_RETRY) || 0,
    reporters: process.env.CI ? ['default', './scripts/flaky-reporter.mjs'] : ['default'],
    env: {
      // Keep tests away from the installed bridge range.
      PROGRAMMING_WITH_ANYTHING_BRIDGE_PORTS: '0',
      // Shorten evidence waits for in-process tests without changing production windows.
      PROGRAMMING_WITH_ANYTHING_EVIDENCE_MS: '1500'
    }
  }
});
