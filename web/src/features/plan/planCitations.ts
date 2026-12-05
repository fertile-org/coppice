/** Trailing Sources block and inline `[n]` citations for Plan Review (design option A). */

export type PlanSource = {
  n: number;
  ref: string;
  finding: string;
};

export type CitedPlan = {
  body: string;
  /** Original Sources header line (summary text). */
  summary: string | null;
  sources: PlanSource[];
};

const SOURCES_HEADER =
  /^Sources · (\d+) web · (\d+) past tickets? · checked .+$/;

const CITE_HREF_PREFIX = '#plan-cite-';

/** Split a trailing Sources block from plan markdown. */
export function splitCitedPlan(markdown: string): CitedPlan {
  const lines = markdown.split('\n');
  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i]?.trim() ?? '';
    if (!SOURCES_HEADER.test(line)) continue;
    const body = lines.slice(0, i).join('\n').trimEnd();
    const summary = lines[i]?.trim() ?? null;
    const sources: PlanSource[] = [];
    for (const raw of lines.slice(i + 1)) {
      const trimmed = raw.trim();
      if (!trimmed) continue;
      const item = trimmed.replace(/^[-*]\s+/, '');
      const match = /^(\d+)\.\s+(.+?)(?:\s+[—–-]\s+(.+))?$/.exec(item);
      if (!match) continue;
      sources.push({
        n: Number(match[1]),
        ref: (match[2] ?? '').trim(),
        finding: (match[3] ?? '').trim(),
      });
    }
    return { body, summary, sources };
  }
  return { body: markdown, summary: null, sources: [] };
}

/** Turn prose `[n]` (outside fences/inline code) into markdown links for Plan Review. */
export function rewriteCitationMarkers(markdown: string): string {
  const lines = markdown.split('\n');
  let inFence = false;
  return lines
    .map((line) => {
      const trimmed = line.trimStart();
      if (trimmed.startsWith('```') || trimmed.startsWith('~~~')) {
        inFence = !inFence;
        return line;
      }
      if (inFence) return line;
      return rewriteCitationMarkersInLine(line);
    })
    .join('\n');
}

function rewriteCitationMarkersInLine(line: string): string {
  let out = '';
  let i = 0;
  while (i < line.length) {
    if (line[i] === '`') {
      const end = line.indexOf('`', i + 1);
      if (end < 0) {
        out += line.slice(i);
        break;
      }
      out += line.slice(i, end + 1);
      i = end + 1;
      continue;
    }
    if (line[i] === '[') {
      const close = line.indexOf(']', i + 1);
      if (close > i + 1) {
        const inner = line.slice(i + 1, close);
        if (/^\d+$/.test(inner)) {
          out += `[[${inner}]](${CITE_HREF_PREFIX}${inner})`;
          i = close + 1;
          continue;
        }
      }
    }
    out += line[i];
    i += 1;
  }
  return out;
}

export function citationHref(n: number): string {
  return `${CITE_HREF_PREFIX}${n}`;
}

export function parseCitationHref(href: string | undefined): number | null {
  if (!href?.startsWith(CITE_HREF_PREFIX)) return null;
  const n = Number(href.slice(CITE_HREF_PREFIX.length));
  return Number.isFinite(n) ? n : null;
}

export function sourceByNumber(
  sources: PlanSource[],
  n: number,
): PlanSource | undefined {
  return sources.find((source) => source.n === n);
}
