import type { Page } from '@playwright/test';

/** Records the links the browser opens and what the page asks of the claude.ai panes. */
export async function recordPages(page: Page, platform?: string) {
  await page.addInitScript((platform) => {
    const w = window as any,
      original = w.__TAURI_INTERNALS__.invoke;
    w.openedPages = [];
    w.pageRequests = [];
    w.pageCloses = [];
    w.__TAURI_INTERNALS__.invoke = async (command: string, args: any, options: any) => {
      if (command === 'plugin:opener|open_url') {
        w.openedPages.push(args.url);
        return;
      }
      if (command === 'claude_page') {
        w.pageRequests.push(args.request);
        return;
      }
      if (command === 'close_claude_pages') {
        w.pageCloses.push(args.keep);
        return;
      }
      const answer = await original(command, args, options);
      return platform && command === 'get_installation' ? { ...answer, platform } : answer;
    };
  }, platform);
}

/** The links the browser opened. */
export const openedPages = (page: Page) =>
  page.evaluate(() => (window as any).openedPages as string[]);

/** What the page last asked of a claude.ai pane. */
export const lastPageRequest = (page: Page) =>
  page.evaluate(() => (window as any).pageRequests.at(-1) ?? null);
