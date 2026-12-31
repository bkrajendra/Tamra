import { useEffect, useState } from 'react';
import type { Limit } from './agent';

/** From here on the user is told before something long. */
const NEARLY = 80;

const DAY_MS = 86_400_000;

/** A time today, or with its day. */
function when(seconds: number): string {
  const at = new Date(seconds * 1000);
  const time = at.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
  const days = Math.floor((at.getTime() - Date.now()) / DAY_MS);
  if (at.toDateString() === new Date().toDateString()) return time;
  return days < 6 ? `${at.toLocaleDateString([], { weekday: 'long' })} ${time}` : at.toLocaleDateString([], { day: 'numeric', month: 'short' });
}

const isOver = (limit: Limit) => limit.resetsAt !== null && limit.resetsAt * 1000 <= Date.now();

/** The limit that is reached first, as far as is known. */
export function fullest(limits: Limit[]): Limit | null {
  const known = limits.filter((l) => !isOver(l) && (l.reached || l.used !== null));
  return known.toSorted((a, b) => Number(b.reached) - Number(a.reached) || (b.used ?? 0) - (a.used ?? 0))[0] ?? null;
}

const usedWords = (limit: Limit) => (limit.reached ? 'reached' : limit.used === null ? 'not near' : `${limit.used}% used`);

export const limitWords = (limit: Limit) =>
  `${limit.name}: ${usedWords(limit)}${limit.resetsAt === null ? '' : `, starts again ${when(limit.resetsAt)}`}`;

/** Said before something that takes many tokens. */
export const warningOf = (limit: Limit | null) =>
  limit && (limit.reached || (limit.used ?? 0) >= NEARLY) ? `${limitWords(limit)}. A stage is long and may not fit.` : null;

/** All limits, for the usage panel. */
export function PlanLimits({ limits }: { limits: Limit[] }) {
  const current = limits.filter((l) => !isOver(l));
  if (current.length === 0) return null;
  return (
    <section>
      <h3>Your plan</h3>
      {current.map((l) => (
        <div key={l.name}>
          {l.used !== null && <meter min={0} max={100} high={NEARLY} value={l.used} aria-label={l.name} />}
          <p className="quiet-text">{limitWords(l)}</p>
        </div>
      ))}
    </section>
  );
}

/** After a turn that ended at a limit. Tamra does not go on by itself, because that uses the plan. */
export function GoOn({ limit, disabled, onGoOn }: { limit: Limit; disabled: boolean; onGoOn: () => void }) {
  const [over, setOver] = useState(isOver(limit));
  useEffect(() => {
    if (over || limit.resetsAt === null) return;
    const timer = setInterval(() => setOver(isOver(limit)), 5000);
    return () => clearInterval(timer);
  }, [limit, over]);
  return (
    <div className="go-on" role="status">
      <span>{over ? `The ${limit.name} started again.` : `${limitWords(limit)}.`}</span>
      <button type="button" className="button" disabled={disabled || !(over || limit.resetsAt === null)} onClick={onGoOn}>
        Go on
      </button>
    </div>
  );
}
