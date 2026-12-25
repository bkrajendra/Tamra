import { useEffect, useState } from 'react';
import { isSignedIn, type Host } from './api';

const RETRY_MS = 2000;

/** What Tamra has open, followed as it changes. */
export function useHost(): { host: Host | null; error: string | null } {
  const [host, setHost] = useState<Host | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let source: EventSource;
    let timer: number | undefined;
    let done = false;
    let first: Host | undefined;
    const connect = () => {
      source = new EventSource('/api/v1/updates');
      source.onmessage = (event) => {
        const next = JSON.parse(event.data) as Host;
        // After an update, this page is the one of the version before.
        if (first && (first.version !== next.version || first.build !== next.build)) return location.reload();
        first ??= next;
        setHost(next);
        setError(null);
      };
      source.onerror = async () => {
        // The browser's own retry cannot tell a refusal from a stopped server.
        source.close();
        const signedIn = await isSignedIn().catch(() => true);
        if (done) return;
        if (signedIn) {
          setError('Tamra is not answering. Check that it is still running.');
          timer = window.setTimeout(connect, RETRY_MS);
        } else {
          setError('Open the full address that Tamra printed in the terminal.');
        }
      };
    };
    connect();
    return () => {
      done = true;
      source.close();
      window.clearTimeout(timer);
    };
  }, []);

  return { host, error };
}
