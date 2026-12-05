import '@testing-library/jest-dom/vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { PlanBodyWithDesigns } from './PlanBodyWithDesigns';

describe('PlanBodyWithDesigns citations', () => {
  it('renders [n] as a citation control and keeps Sources collapsed', () => {
    const plan = `### Approach
Verify every webhook with the signing secret.[1]

### Steps
- [ ] Add the route

Sources · 1 web · 0 past tickets · checked Dec 1, 2026
1. https://docs.stripe.com/webhooks — default tolerance 5 min
`;
    render(<PlanBodyWithDesigns plan={plan} sets={[]} ticketId="t1" />);

    const cite = screen.getByRole('button', { name: 'Citation 1' });
    expect(cite).toHaveTextContent('[1]');

    const sources = screen.getByText(/Sources · 1 web · 0 past tickets/);
    expect(sources.closest('details')).not.toHaveAttribute('open');

    fireEvent.mouseEnter(cite);
    expect(
      screen.getByText(/docs.stripe.com\/webhooks · default tolerance 5 min/),
    ).toBeVisible();
  });

  it('leaves a plan without citations looking like plain markdown', () => {
    render(
      <PlanBodyWithDesigns
        plan={'### Approach\nShip the fix.\n\n### Steps\n- [ ] Do it\n'}
        sets={[]}
        ticketId="t1"
      />,
    );
    expect(screen.getByText('Ship the fix.')).toBeVisible();
    expect(screen.queryByRole('button', { name: /Citation/ })).toBeNull();
    expect(screen.queryByText(/^Sources ·/)).toBeNull();
  });

  it('does not turn [n] inside code into a citation', () => {
    const plan = `### Approach
Leave \`[1]\` alone.

\`\`\`
[2]
\`\`\`

Sources · 0 web · 0 past tickets · checked Dec 1, 2026
`;
    render(<PlanBodyWithDesigns plan={plan} sets={[]} ticketId="t1" />);
    expect(screen.queryByRole('button', { name: /Citation/ })).toBeNull();
    expect(screen.getByText('[1]')).toBeVisible();
  });
});
