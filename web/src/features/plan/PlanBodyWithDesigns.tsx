import type { Components } from 'react-markdown';
import { TicketMarkdown } from '../../components/TicketMarkdown';
import type { DesignSet } from '../../lib/schemas/design';
import { InlineDesignPicker } from '../designs/InlineDesignPicker';
import { pickerDomId } from '../designs/DesignPlanCard';
import { livePlanDesigns } from '../designs/useDesigns';
import { splitPlanMarkers } from './designMarkers';
import { PlanCitation } from './PlanCitation';
import {
  parseCitationHref,
  rewriteCitationMarkers,
  sourceByNumber,
  splitCitedPlan,
  type PlanSource,
} from './planCitations';

function citationComponents(sources: PlanSource[]): Partial<Components> {
  return {
    a: ({ href, children }) => {
      const n = parseCitationHref(href);
      if (n != null) {
        return <PlanCitation n={n} source={sourceByNumber(sources, n)} />;
      }
      const external = href != null && /^https?:\/\//i.test(href);
      return (
        <a
          href={href}
          className="text-accent underline-offset-2 hover:underline"
          {...(external ? { target: '_blank', rel: 'noreferrer' } : {})}
        >
          {children}
        </a>
      );
    },
  };
}

/** Open/closed marker via CSS so native details still works without extra state. */
function PlanSourcesBlock({
  summary,
  sources,
}: {
  summary: string;
  sources: PlanSource[];
}) {
  return (
    <details className="group mt-4 border-t border-border pt-2">
      <summary className="cursor-pointer list-none font-body text-xs text-text-muted [&::-webkit-details-marker]:hidden">
        <span className="mr-1 inline-block w-3 group-open:hidden">▸</span>
        <span className="mr-1 hidden w-3 group-open:inline-block">▾</span>
        {summary}
      </summary>
      <ol className="mt-1.5 list-decimal space-y-1 pl-5 font-body text-xs text-text-muted">
        {sources.map((source) => (
          <li key={source.n}>
            {/^https?:\/\//i.test(source.ref) ? (
              <a
                href={source.ref}
                className="text-accent underline-offset-2 hover:underline"
                target="_blank"
                rel="noreferrer"
              >
                {source.ref}
              </a>
            ) : (
              source.ref
            )}
            {source.finding ? ` — ${source.finding}` : null}
          </li>
        ))}
      </ol>
    </details>
  );
}

function PlanText({
  text,
  sources,
}: {
  text: string;
  sources: PlanSource[];
}) {
  const cited = splitCitedPlan(text);
  const hasCitations = cited.summary != null || cited.sources.length > 0;
  if (!hasCitations) {
    return <TicketMarkdown>{text}</TicketMarkdown>;
  }
  const body = rewriteCitationMarkers(cited.body);
  return (
    <>
      <TicketMarkdown components={citationComponents(cited.sources.length ? cited.sources : sources)}>
        {body}
      </TicketMarkdown>
      {cited.summary ? (
        <PlanSourcesBlock summary={cited.summary} sources={cited.sources} />
      ) : null}
    </>
  );
}

/** Plan markdown with `{{design:<id>}}` replaced by inline pickers; unmarked sets at top. */
export function PlanBodyWithDesigns({
  plan,
  sets,
  ticketId,
}: {
  plan: string;
  sets: DesignSet[];
  ticketId: string;
}) {
  const byId = new Map(sets.map((set) => [set.id, set]));
  const segments = splitPlanMarkers(plan);
  const markedIds = new Set(
    segments
      .filter((seg): seg is { type: 'design'; setId: string } => seg.type === 'design')
      .map((seg) => seg.setId),
  );
  const fallback = livePlanDesigns(sets).filter((set) => !markedIds.has(set.id));
  // Sources usually sit in the last text segment; parse once for citation popovers
  // when a design marker splits the body from the trailing block.
  const whole = splitCitedPlan(plan);
  const sources = whole.sources;

  return (
    <div className="space-y-2">
      {fallback.map((set) => (
        <InlineDesignPicker
          key={`fallback-${set.id}`}
          design={set}
          ticketId={ticketId}
          sectionId={pickerDomId(set.id)}
        />
      ))}
      {segments.map((segment, index) => {
        if (segment.type === 'text') {
          const text = segment.text.trim();
          if (!text) return null;
          return (
            <PlanText key={`text-${index}`} text={segment.text} sources={sources} />
          );
        }
        const design = byId.get(segment.setId);
        if (!design || design.superseded || design.inherited) {
          return null;
        }
        return (
          <InlineDesignPicker
            key={`mark-${segment.setId}-${index}`}
            design={design}
            ticketId={ticketId}
            sectionId={pickerDomId(segment.setId)}
          />
        );
      })}
    </div>
  );
}
