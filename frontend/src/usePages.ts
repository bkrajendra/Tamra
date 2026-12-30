import { useCallback, useEffect, useState } from 'react';
import { readPages, type Pages } from './api';

/** The page settings in the project's files, read again when the drawings are of another `snapshot`. */
export function usePages(snapshot: string | null): { read: Pages | null; again: () => void } {
  const [read, setRead] = useState<Pages | null>(null);
  const [asked, setAsked] = useState(0);
  useEffect(() => {
    if (snapshot === null) return;
    let done = false;
    readPages().then(
      (pages) => !done && setRead(pages),
      () => !done && setRead(null),
    );
    return () => {
      done = true;
    };
  }, [snapshot, asked]);
  return { read, again: useCallback(() => setAsked((n) => n + 1), []) };
}
