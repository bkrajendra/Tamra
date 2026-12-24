import { useEffect, useState } from 'react';
import { readDetails } from './api';

const RETRY_MS = 2000;

/** What the document held when its drawings were made. The last known stays until newer is read. */
export function useDetails<T>(id: string | null): { details: T | null; failed: boolean; current: boolean } {
  const [read, setRead] = useState<{ id: string; details: T | null } | null>(null);
  useEffect(() => {
    if (!id) return;
    let done = false;
    let timer: number | undefined;
    const load = () =>
      readDetails<T>(id)
        .then((details) => !done && setRead({ id, details }))
        .catch(() => {
          if (done) return;
          setRead({ id, details: null });
          timer = window.setTimeout(load, RETRY_MS);
        });
    void load();
    return () => {
      done = true;
      window.clearTimeout(timer);
    };
  }, [id]);
  if (!id) return { details: null, failed: false, current: true };
  return { details: read?.details ?? null, failed: read?.id === id && read.details === null, current: read?.id === id };
}
