import { describe, expect, it } from 'vitest';
import {
  parseCitationHref,
  rewriteCitationMarkers,
  splitCitedPlan,
} from './planCitations';

describe('planCitations', () => {
  it('splits a trailing Sources block with singular or plural past tickets', () => {
    const singular = splitCitedPlan(
      `### Approach\nUse invoice.paid.[1]\n\nSources · 1 web · 1 past ticket · checked Dec 1, 2026\n1. https://docs.stripe.com/billing — use invoice.paid\n`,
    );
    expect(singular.summary).toBe(
      'Sources · 1 web · 1 past ticket · checked Dec 1, 2026',
    );
    expect(singular.sources).toEqual([
      {
        n: 1,
        ref: 'https://docs.stripe.com/billing',
        finding: 'use invoice.paid',
      },
    ]);
    expect(singular.body).toContain('invoice.paid.[1]');

    const plural = splitCitedPlan(
      `Body.\n\nSources · 2 web · 2 past tickets · checked Dec 1, 2026\n1. https://a.test — one\n2. Ticket #4f2a — two\n`,
    );
    expect(plural.summary).toContain('2 past tickets');
    expect(plural.sources).toHaveLength(2);
  });

  it('leaves plans without Sources unchanged', () => {
    const plan = '### Approach\nShip it.\n';
    expect(splitCitedPlan(plan)).toEqual({
      body: plan,
      summary: null,
      sources: [],
    });
  });

  it('rewrites [n] outside code and leaves code alone', () => {
    const rewritten = rewriteCitationMarkers(
      'Verify signatures.[1] Keep `[2]` and\n```\n[3]\n```\nand `code [4]` plain.',
    );
    expect(rewritten).toContain('[[1]](#plan-cite-1)');
    expect(rewritten).toContain('`[2]`');
    expect(rewritten).toContain('```\n[3]\n```');
    expect(rewritten).toContain('`code [4]`');
    expect(parseCitationHref('#plan-cite-1')).toBe(1);
    expect(parseCitationHref('#other')).toBeNull();
  });
});
