import { describe, expect, it } from 'vitest';
import { deliveredPage } from './artifacts';
import type { ContentBlock } from './domain';

const answer = (text: string): ContentBlock => ({ type: 'markdown', text });
const comment = (text: string): ContentBlock => ({
  type: 'activity',
  text,
  progress: { id: text, revision: 1 },
});
const named = (name: string, body = name) => `\`\`\`html ${name}\n<h1>${body}</h1>\n\`\`\``;
const title = (blocks: ContentBlock[]) => deliveredPage({ blocks })?.title;

describe('the page a finished reply delivered in its text', () => {
  it('is the last its answer shows as a card', () => {
    const page = deliveredPage({
      blocks: [answer(`Two pages.\n\n${named('First')}\n\n${named('Second')}\n\nDone.`)],
    });
    expect(page).toEqual({
      id: expect.stringMatching(/^card:html:/),
      title: 'Second',
      language: 'html',
      source: '<h1>Second</h1>',
    });
    // The same source is the same artifact, whatever names it.
    const again = deliveredPage({ blocks: [answer(named('Renamed', 'Second'))] });
    expect(again?.id).toBe(page?.id);
    expect(deliveredPage({ blocks: [answer(named('Second', 'Changed'))] })?.id).not.toBe(page?.id);
    // A whole page needs no name, and a drawing only a name.
    expect(title([answer('```html\n<!doctype html><title>Report</title><p>Text</p>\n```')])).toBe(
      'Report',
    );
    expect(title([answer('```svg Logo\n<svg></svg>\n```')])).toBe('Logo');
  });

  it('is the last of its comments when a short status follows them', () => {
    const blocks = [comment(named('Early')), comment(named('Late')), comment('Checking it.')];
    expect(title([...blocks, answer('Finished.')])).toBe('Late');
    expect(title([...blocks, answer(named('Answer'))])).toBe('Answer');
  });

  it('is none for code the reply shows as code', () => {
    expect(title([answer('Nothing here.')])).toBeUndefined();
    // A snippet without a name, another language, and a fence the reply never closed.
    expect(title([answer('```html\n<p>Snippet</p>\n```')])).toBeUndefined();
    expect(title([answer('```css Styles\np {}\n```')])).toBeUndefined();
    expect(title([answer('```html Cut off\n<h1>Half')])).toBeUndefined();
    // A call's own text is never a page.
    const tool = {
      id: 'call',
      revision: 1,
      name: 'Read',
      category: 'tool' as const,
      status: 'complete' as const,
      facts: [],
      sources: [],
      agents: [],
    };
    expect(title([{ type: 'activity', text: named('Call'), tool }])).toBeUndefined();
  });
});
