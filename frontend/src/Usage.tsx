import type { Item, Spent, Talk } from './agent';
import { PlanLimits } from './Limits';

const count = new Intl.NumberFormat('en', { notation: 'compact', maximumFractionDigits: 1 });
const exact = new Intl.NumberFormat('en');
const dollars = (usd: number) => `$${usd < 0.1 ? usd.toFixed(3) : usd.toFixed(2)}`;
const timeOf = (ms: number) => (ms < 60_000 ? `${(ms / 1000).toFixed(1)} s` : `${Math.floor(ms / 60_000)} min ${Math.round((ms % 60_000) / 1000)} s`);
const read = (m: Spent) => m.input + m.cacheRead + m.cacheWritten;
const sum = <T,>(all: T[], of: (one: T) => number) => all.reduce((total, one) => total + of(one), 0);

function Tokens({ n }: { n: number }) {
  return <td title={`${exact.format(n)} tokens`}>{count.format(n)}</td>;
}

function costOf(models: Spent[]): number | null {
  const known = models.flatMap((m) => m.costUsd ?? []);
  return known.length > 0 ? sum(known, (c) => c) : null;
}

/** The models with all that they took. */
function byModel(models: Spent[]): Spent[] {
  const found = new Map<string, Spent>();
  for (const m of models) {
    const all = found.get(m.model);
    const cost = costOf(all ? [all, m] : [m]);
    found.set(m.model, {
      ...m,
      input: m.input + (all?.input ?? 0),
      cacheRead: m.cacheRead + (all?.cacheRead ?? 0),
      cacheWritten: m.cacheWritten + (all?.cacheWritten ?? 0),
      output: m.output + (all?.output ?? 0),
      costUsd: cost,
    });
  }
  return [...found.values()];
}

const KINDS = { read: 'Files read', write: 'Files written', shell: 'Commands', other: 'Web and other tools' };

/** How often each kind of tool was used, the most used first. */
function toolsIn(items: Item[]) {
  const groups = new Map<string, { calls: number; failed: number; names: Map<string, number> }>();
  for (const item of items) {
    if (item.kind !== 'tool') continue;
    const { kind, name } = item.tool;
    const title = typeof kind === 'object' ? kind.mcp : KINDS[kind];
    const group = groups.get(title) ?? { calls: 0, failed: 0, names: new Map<string, number>() };
    group.calls += 1;
    if (item.ok === false) group.failed += 1;
    group.names.set(name, (group.names.get(name) ?? 0) + 1);
    groups.set(title, group);
  }
  return [...groups].sort(([, a], [, b]) => b.calls - a.calls);
}

/** What the turns took, in one sentence. */
export function Took({ turns }: { turns: Talk['turns'] }) {
  const models = turns.flatMap((t) => t.models);
  if (models.length === 0) return null;
  const cost = costOf(models);
  return (
    <>
      It read {count.format(sum(models, read))} tokens and wrote {count.format(sum(models, (m) => m.output))}
      {cost !== null && `, ${dollars(cost)} at list price`}.
    </>
  );
}

/** What a conversation took: calls of models, tokens and tools. */
export function UsagePanel({ talk }: { talk: Talk }) {
  const { turns, items, limits } = talk;
  const models = byModel(turns.flatMap((t) => t.models));
  const cost = costOf(models);
  const tools = toolsIn(items);
  const latest = turns.at(-1);
  const window_ = latest && Math.max(0, ...latest.models.map((m) => m.window ?? 0));
  const answers = items.flatMap((i) => (i.kind === 'approval' ? [i.state] : []));
  if (turns.length === 0 && tools.length === 0 && limits.length === 0) {
    return <p className="hello">Nothing to count yet. The numbers come after the first answer.</p>;
  }
  return (
    <div className="scroll usage" tabIndex={0} aria-label="Usage">
      <PlanLimits limits={limits} />
      {turns.length === 0 && <p className="quiet-text">The tokens of this conversation were not recorded.</p>}
      {turns.length > 0 && (
        <>
          <dl className="numbers">
            <div>
              <dt>Model calls</dt>
              <dd>{exact.format(sum(turns, (t) => t.calls))}</dd>
            </div>
            <div>
              <dt>Tokens read</dt>
              <dd title={exact.format(sum(models, read))}>{count.format(sum(models, read))}</dd>
            </div>
            <div>
              <dt>Tokens written</dt>
              <dd title={exact.format(sum(models, (m) => m.output))}>{count.format(sum(models, (m) => m.output))}</dd>
            </div>
            <div>
              <dt>Tool calls</dt>
              <dd>{exact.format(sum(tools, ([, t]) => t.calls))}</dd>
            </div>
            {turns.some((t) => t.ms !== null) && (
              <div>
                <dt>Model time</dt>
                <dd>{timeOf(sum(turns, (t) => t.ms ?? 0))}</dd>
              </div>
            )}
            {cost !== null && (
              <div>
                <dt>List price</dt>
                <dd>{dollars(cost)}</dd>
              </div>
            )}
          </dl>
          {cost !== null && (
            <p className="quiet-text">The list price is what these tokens cost with an API key. A plan is not billed by it, but has limits of its own.</p>
          )}
          {latest?.context && window_ ? (
            <section>
              <h3>Size of the conversation</h3>
              <meter min={0} max={window_} high={window_ * 0.8} value={latest.context} />
              <p className="quiet-text">
                {count.format(latest.context)} of {count.format(window_)} tokens. A new conversation starts small again.
              </p>
            </section>
          ) : null}
          <section>
            <h3>Models</h3>
            <table>
              <thead>
                <tr>
                  <th>Model</th>
                  <th title="Read for the full price">New</th>
                  <th title="Read again for a small part of the price">Cached</th>
                  <th>Written</th>
                  <th>Price</th>
                </tr>
              </thead>
              <tbody>
                {models.map((m) => (
                  <tr key={m.model}>
                    <td>{m.model}</td>
                    <Tokens n={m.input + m.cacheWritten} />
                    <Tokens n={m.cacheRead} />
                    <Tokens n={m.output} />
                    <td>{m.costUsd === null ? '' : dollars(m.costUsd)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </section>
        </>
      )}
      {tools.length > 0 && (
        <section>
          <h3>Tools</h3>
          {tools.map(([title, group]) => (
            <details key={title}>
              <summary>
                <span>{title}</span>
                <span>
                  {group.calls}
                  {group.failed > 0 && <span className="failed">, {group.failed} failed or refused</span>}
                </span>
              </summary>
              <ul>
                {[...group.names].sort(([, a], [, b]) => b - a).map(([name, calls]) => (
                  <li key={name}>
                    <code>{name}</code>
                    <span>{calls}</span>
                  </li>
                ))}
              </ul>
            </details>
          ))}
          {answers.length > 0 && (
            <p className="quiet-text">
              You were asked {answers.length} times: {answers.filter((a) => a === 'allowed').length} allowed, {answers.filter((a) => a === 'denied').length} not allowed.
            </p>
          )}
        </section>
      )}
      {turns.length > 1 && (
        <section>
          <h3>Turns</h3>
          <table>
            <thead>
              <tr>
                <th>Time</th>
                <th>Calls</th>
                <th>Read</th>
                <th>Written</th>
                <th>Price</th>
              </tr>
            </thead>
            <tbody>
              {turns.toReversed().map((turn) => {
                const price = costOf(turn.models);
                return (
                  <tr key={turn.time}>
                    <td>{new Date(turn.time).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}</td>
                    <td>{turn.calls}</td>
                    <Tokens n={sum(turn.models, read)} />
                    <Tokens n={sum(turn.models, (m) => m.output)} />
                    <td>{price === null ? '' : dollars(price)}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </section>
      )}
    </div>
  );
}
