import { CircleAlert, Crosshair } from 'lucide-react';
import type { ReactNode } from 'react';
import type { Tools } from './api';
import { usePointer } from './controls';
import { versionsOf } from './tools';

function Pointer() {
  const at = usePointer();
  const [x, y] = at?.map((v) => `${v.toFixed(2)} mm`) ?? ['–', '–'];
  return (
    <span className="pointer">
      <Crosshair size={18} aria-hidden="true" />
      <span>X: {x}</span>
      <span>Y: {y}</span>
    </span>
  );
}

interface Props {
  /** Takes the place of the check's result, because it says why the drawing may be wrong. */
  problem: string | null;
  check: ReactNode;
  tools: Tools;
  onTools: () => void;
  facts: string[];
  showsPointer: boolean;
  /** Tamra's own. */
  version: ReactNode;
}

export function StatusBar({ problem, check, tools, onTools, facts, showsPointer, version }: Props) {
  return (
    <footer className="card">
      <span className="first" role="status">
        {problem ? (
          <span className="problem" title={problem}>
            <CircleAlert size={16} aria-hidden="true" />
            {problem}
          </span>
        ) : (
          check
        )}
      </span>
      <span className="versions">
        <button type="button" onClick={onTools}>
          {versionsOf(tools).map(({ name, text, title }) => (
            <span key={name} title={title}>
              {text}
            </span>
          ))}
        </button>
      </span>
      {facts.map((fact) => (
        <span key={fact}>{fact}</span>
      ))}
      {showsPointer && <Pointer />}
      {version}
    </footer>
  );
}
