import { useState } from 'react';
import { runCheck, type Check, type Finding, type Point, type Sheet } from './api';

const KINDS = [
  { id: 'error', label: 'Errors' },
  { id: 'warning', label: 'Warnings' },
  { id: 'excluded', label: 'Excluded' },
] as const;

export const placesOf = (finding: Finding): Point[] => finding.items.flatMap((i) => (i.atMm ? [i.atMm] : []));

const count = (n: number, one: string) => `${n} ${one}${n === 1 ? '' : 's'}`;

function summary(check: Check, name: string): string {
  switch (check.state) {
    case 'notRun':
      return `${name} has not been run.`;
    case 'running':
      return `KiCad is running ${name}…`;
    case 'failed':
      return check.message;
    case 'done': {
      const found = `KiCad found ${count(check.errors, 'error')} and ${count(check.warnings, 'warning')}.`;
      return check.current ? found : `Out of date: the design changed after ${name}. ${found}`;
    }
  }
}

/** In a few words, for the status bar and the tab: what is known, and whether that is good. */
export function verdict(check: Check, name: string): { good: boolean | null; text: string } {
  if (check.state === 'running') return { good: null, text: `Running ${name}…` };
  if (check.state === 'failed') return { good: false, text: `${name} failed` };
  if (check.state === 'notRun') return { good: null, text: `${name} not run` };
  const found = [check.errors && count(check.errors, 'error'), check.warnings && count(check.warnings, 'warning')];
  const text = found.filter(Boolean).join(', ');
  if (!check.current) return { good: null, text: `${name} out of date` };
  if (check.errors > 0) return { good: false, text: `${name}: ${text}` };
  return { good: true, text: `No ${name} errors${text && `, ${text}`}` };
}

interface Props {
  view: 'schematic' | 'board';
  check: Check;
  /** Whether KiCad has been looked for. */
  ready: boolean;
  findings: Finding[];
  sheets: Sheet[];
  picked: Finding | null;
  onPick: (finding: Finding) => void;
}

/** What KiCad's own check of the document found. */
export function Checks({ view, check, ready, findings, sheets, picked, onPick }: Props) {
  const [hidden, setHidden] = useState<ReadonlySet<string>>(new Set(['excluded']));
  const [refused, setRefused] = useState(false);
  const name = view === 'board' ? 'DRC' : 'ERC';
  const toggle = (id: string) => {
    const next = new Set(hidden);
    if (!next.delete(id)) next.add(id);
    setHidden(next);
  };
  const run = () =>
    runCheck(view).then(
      () => setRefused(false),
      () => setRefused(true),
    );
  const listed = findings.filter((f) => !hidden.has(f.severity));
  const warn = check.state === 'failed' || (check.state === 'done' && !check.current);
  return (
    <section className="card" aria-labelledby="checks-heading">
      <div className="heading">
        <h2 id="checks-heading">{view === 'board' ? 'Design rules (DRC)' : 'Electrical rules (ERC)'}</h2>
        <button type="button" className="button" disabled={!ready || check.state === 'running'} onClick={run}>
          {check.state === 'done' ? 'Run again' : 'Run'}
        </button>
      </div>
      <p className={warn ? 'quiet warn' : 'quiet'} role="status">
        {refused ? `${name} could not be started.` : summary(check, name)}
      </p>
      {findings.length > 0 && (
        <div className="chips" role="group" aria-label="Show">
          {KINDS.map(({ id, label }) => (
            <button key={id} type="button" aria-pressed={!hidden.has(id)} onClick={() => toggle(id)}>
              {label} ({findings.filter((f) => f.severity === id).length})
            </button>
          ))}
        </div>
      )}
      <ul>
        {listed.map((f, i) => (
          <li key={i}>
            <button type="button" className="entry" aria-pressed={f === picked} onClick={() => onPick(f)}>
              <span className="what" data-severity={f.severity}>
                {f.message}
              </span>
              <span className="number">{sheets.find((s) => s.id === f.sheet)?.name}</span>
              {f.items.map((item, j) => (
                <span key={j} className="objects">
                  {item.text}
                </span>
              ))}
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}

/** Marks where something was found, in millimetres over the drawing. */
export function FindingMarks({ findings, picked, old }: { findings: Finding[]; picked: Finding | null; old: boolean }) {
  return (
    <g className={old ? 'marks old' : 'marks'}>
      {findings
        .filter((f) => f.severity !== 'excluded' || f === picked)
        .map((f, i) =>
          placesOf(f).map(([x, y], j) => (
            <circle key={`${i} ${j}`} data-severity={f.severity} data-picked={f === picked} cx={x} cy={y} r={f === picked ? 1.2 : 0.7} />
          )),
        )}
    </g>
  );
}
