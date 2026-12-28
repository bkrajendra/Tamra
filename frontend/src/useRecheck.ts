import { useEffect, useRef, useState } from 'react';
import { runCheck, type Project } from './api';

/** How long after a turn its last changes may still come in. */
const SETTLE_MS = 1500;

/** Has KiCad check again what an assistant changed, once it is done. */
export function useRecheck(project: Project, working: boolean) {
  const { schematic, board, exporter } = project;
  const design = `${schematic.snapshot} ${board.snapshot}`;
  /** The design when the assistant began. */
  const before = useRef<string | null>(null);
  const [settled, setSettled] = useState(false);
  useEffect(() => {
    if (working) {
      before.current ??= design;
      setSettled(false);
      return;
    }
    if (before.current === null) return;
    const timer = window.setTimeout(() => setSettled(true), SETTLE_MS);
    return () => window.clearTimeout(timer);
    // Only where a turn begins and ends.
  }, [working]);
  const updating = schematic.update.state === 'updating' || board.update.state === 'updating';
  useEffect(() => {
    if (!settled || updating) return;
    setSettled(false);
    const changed = before.current !== design;
    before.current = null;
    if (!changed || exporter.state !== 'available') return;
    for (const document of ['schematic', 'board'] as const) {
      const { parts, check } = project[document];
      const known = check.state === 'running' || (check.state === 'done' && check.current);
      if (parts > 0 && !known) void runCheck(document).catch(() => {});
    }
  }, [settled, updating]);
}
