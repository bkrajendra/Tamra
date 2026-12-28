import type { Plan } from './agent';

/** The lists in a plan that hold what changes, with what they are for people. */
const CHANGES: [key: string, title: string][] = [
  ['steps', 'Steps'],
  ['new_footprints', 'New footprints'],
  ['flag_changes', 'Flags'],
  ['property_changes', 'Fields'],
  ['sheet_fields', 'Fields on other sheets'],
  ['reference_changes', 'References'],
  ['sheet_edits', 'Sheets'],
  ['moves', 'Moved'],
  ['removals', 'Removed'],
  ['operations', 'Changes'],
  ['field_changes', 'Texts moved'],
  ['changes', 'Changes'],
  ['rule_changes', 'Rules'],
];
/** What a plan holds besides its changes. */
const ABOUT = new Set([
  'plan_id', 'can_apply', 'circuit', 'kind', 'note', 'units', 'counts', 'expected_nets', 'references', 'fallback_nets',
  'readability', 'readability_before', 'findings', 'warnings', 'errors', 'report', 'before', 'after',
]);
const LINES = 8;

type Entry = Record<string, unknown>;
const isEntry = (value: unknown): value is Entry => typeof value === 'object' && value !== null && !Array.isArray(value);
const isEmpty = (value: unknown) =>
  value === null || value === '' || (Array.isArray(value) ? value.length === 0 : isEntry(value) && Object.keys(value).length === 0);
const words = (key: string) => key.replace(/_mm$/, '').replace(/_deg$/, '').replaceAll('_', ' ');
const listOf = (value: unknown): unknown[] => (Array.isArray(value) ? value : []);

function textOf(value: unknown): string {
  if (Array.isArray(value)) return value.map(textOf).join(', ');
  if (!isEntry(value)) return value === null || value === '' ? 'nothing' : String(value);
  const { x, y, ...rest } = value;
  if (typeof x === 'number' && typeof y === 'number' && Object.keys(rest).length === 0) return `(${x}, ${y})`;
  return Object.entries(value)
    .filter(([, v]) => !isEmpty(v))
    .map(([k, v]) => `${words(k)} ${textOf(v)}`)
    .join(', ');
}

/** One change in a line, such as "R1 Value: 10k → 4k7". */
function lineOf(change: unknown): string {
  if (!isEntry(change)) return textOf(change);
  if (typeof change.description === 'string') return change.description;
  const { op, edit, kind, id, reference, net, field, what, ...rest } = change;
  const names = [op ?? edit ?? kind, reference, net, field ?? what].filter((name) => name !== undefined && !isEmpty(name));
  let line = names.map((name) => words(textOf(name))).join(' ') || textOf(id ?? 'change');
  const key = (...keys: string[]) => keys.find((k) => k in rest);
  const [from, to] = [key('from', 'from_mm'), key('to', 'to_mm', 'value')];
  if (from && to) {
    line += `: ${textOf(rest[from])} → ${textOf(rest[to])}`;
    delete rest[from];
    delete rest[to];
  }
  const more = textOf(rest);
  return more ? `${line} · ${more}` : line;
}

function Lines({ lines }: { lines: string[] }) {
  const [first, more] = [lines.slice(0, LINES), lines.slice(LINES)];
  const list = (some: string[]) => (
    <ul>
      {some.map((line, i) => (
        <li key={i}>{line}</li>
      ))}
    </ul>
  );
  return (
    <>
      {list(first)}
      {more.length > 0 && (
        <details>
          <summary>{more.length} more</summary>
          {list(more)}
        </details>
      )}
    </>
  );
}

/** What a plan would change. */
export function PlanView({ plan, input }: { plan: Plan; input: unknown }) {
  const result = isEntry(plan.result) ? plan.result : {};
  const sections = CHANGES.map(([key, title]) => ({ title, lines: listOf(result[key]).map(lineOf) })).filter((s) => s.lines.length > 0);
  if (sections.length === 0) {
    // Such as that of an autorouter, which holds sums.
    const rest = Object.entries(result).filter(([key, value]) => !ABOUT.has(key) && !isEmpty(value));
    sections.push({ title: 'The plan', lines: rest.map(([key, value]) => `${words(key)}: ${textOf(value)}`) });
  }
  const messages = ['errors', 'findings', 'warnings'].flatMap((key) => listOf(result[key]));
  const warnings = new Set(messages.map((m) => (isEntry(m) && typeof m.message === 'string' ? m.message : textOf(m))));
  return (
    <div className="plan">
      {result.can_apply === false && <p className="bad">kicad-ai-mcp says that this plan cannot be applied.</p>}
      {sections.map(({ title, lines }, i) => (
        <section key={i}>
          <h3>{title}</h3>
          <Lines lines={lines} />
        </section>
      ))}
      {warnings.size > 0 && (
        <section className="warnings">
          <h3>Warnings</h3>
          <Lines lines={[...warnings]} />
        </section>
      )}
      {plan.cut && <p className="bad">This plan is long. Only the first 200 entries of each list are shown.</p>}
      <details>
        <summary>All of it</summary>
        <pre tabIndex={0}>{JSON.stringify({ request: input, plan: result }, null, 2)}</pre>
      </details>
    </div>
  );
}
