import { useEffect, useState } from 'react';
import { getProject, SignedOut, type Project } from './api';

const POLL_MS = 400;

/** The open project, asked for again until every drawing is made. */
export function useProject(): { project: Project | null; error: string | null } {
  const [project, setProject] = useState<Project | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const abort = new AbortController();
    let timer: number | undefined;
    const load = async () => {
      try {
        const next = await getProject(abort.signal);
        setProject(next);
        setError(null);
        const busy = [next.schematic, next.board].some((s) => s.status.state === 'rendering');
        if (busy) timer = window.setTimeout(load, POLL_MS);
      } catch (e) {
        if (abort.signal.aborted) return;
        if (e instanceof SignedOut) {
          setError('Open the full address that Tamra printed in the terminal.');
        } else {
          setError('Tamra is not answering. Check that it is still running.');
          timer = window.setTimeout(load, 2000);
        }
      }
    };
    void load();
    return () => {
      abort.abort();
      window.clearTimeout(timer);
    };
  }, []);

  return { project, error };
}
