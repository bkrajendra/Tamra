import { CircleAlert, Crosshair } from 'lucide-react';
import type { ReactNode } from 'react';
import type { Project } from './api';
import { usePointer } from './controls';

/** KiCad's version without the part that only names the build. */
const shortVersion = (version: string) => /^[\d.]+(?:-rc\d+)?/.exec(version)?.[0] ?? version;

function Exporter({ exporter }: { exporter: Project['exporter'] }) {
  switch (exporter.state) {
    case 'searching':
      return <span>Looking for KiCad…</span>;
    case 'available':
      return <span title={exporter.version}>{`${exporter.name} ${shortVersion(exporter.version)}`}</span>;
    case 'missing':
      return <span title={exporter.message}>KiCad unavailable</span>;
  }
}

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
  exporter: Project['exporter'];
  facts: string[];
  showsPointer: boolean;
}

export function StatusBar({ problem, check, exporter, facts, showsPointer }: Props) {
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
      <Exporter exporter={exporter} />
      {facts.map((fact) => (
        <span key={fact}>{fact}</span>
      ))}
      {showsPointer && <Pointer />}
    </footer>
  );
}
