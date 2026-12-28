import { useEffect, useState } from 'react';
import { after, eventsUrl, NOTHING_SAID, type AgentEvent, type Talk } from './agent';

const RETRY_MS = 2000;

type Told = { type: 'reset' } | (AgentEvent & { sequence: number; time: number });

/** Everything that happened in a conversation, followed as it goes on. */
export function useTalk(id: string | null): Talk {
  const [talk, setTalk] = useState<{ id: string | null; talk: Talk }>({ id, talk: NOTHING_SAID });

  useEffect(() => {
    if (id === null) return;
    let source: EventSource;
    let timer: number | undefined;
    let frame: number | undefined;
    let sequence = 0;
    let now = NOTHING_SAID;
    // Words come faster than they have to be drawn.
    const show = () => {
      frame ??= requestAnimationFrame(() => {
        frame = undefined;
        setTalk({ id, talk: now });
      });
    };
    const connect = () => {
      source = new EventSource(eventsUrl(id, sequence));
      source.onmessage = (message) => {
        const event = JSON.parse(message.data) as Told;
        if (event.type === 'reset') now = NOTHING_SAID;
        else {
          sequence = event.sequence;
          now = after(now, sequence, event.time, event);
        }
        show();
      };
      source.onerror = () => {
        // The browser would ask for all of it again.
        source.close();
        timer = window.setTimeout(connect, RETRY_MS);
      };
    };
    connect();
    return () => {
      source.close();
      window.clearTimeout(timer);
      if (frame !== undefined) cancelAnimationFrame(frame);
    };
  }, [id]);

  return talk.id === id ? talk.talk : NOTHING_SAID;
}
