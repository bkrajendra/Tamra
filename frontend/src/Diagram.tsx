import { Copy } from 'lucide-react';
import { memo, useEffect, useState, useSyncExternalStore } from 'react';
import { readConnections, toMermaid, type Connections } from './connections';
import { Dialog } from './Dialog';

const FONT = 'Arial, "Liberation Sans", Helvetica, sans-serif';

const isDark = () => {
  const { theme } = document.documentElement.dataset;
  return theme === 'dark' || (theme === 'system' && window.matchMedia('(prefers-color-scheme: dark)').matches);
};

function onTheme(changed: () => void) {
  const system = window.matchMedia('(prefers-color-scheme: dark)');
  const chosen = new MutationObserver(changed);
  chosen.observe(document.documentElement, { attributeFilter: ['data-theme'] });
  system.addEventListener('change', changed);
  return () => {
    chosen.disconnect();
    system.removeEventListener('change', changed);
  };
}

interface Drawn {
  text: string;
  /** `null` if the text cannot be drawn. */
  picture: { url: string; width: number; height: number } | null;
}

/** Mermaid is large, so it is only loaded for the first diagram. */
async function draw(text: string, dark: boolean): Promise<Drawn> {
  const { default: mermaid } = await import('mermaid');
  mermaid.initialize({ theme: dark ? 'dark' : 'default', fontFamily: FONT });
  const { svg, width, height } = await mermaid.render('diagram', text);
  return { text, picture: { url: URL.createObjectURL(new Blob([svg], { type: 'image/svg+xml' })), width, height } };
}

/**
 * Draws a text in Mermaid's language, or shows the text if that does not work. As an image it can
 * neither run nor load anything, whatever the assistant took over from somewhere.
 */
export const Diagram = memo(function Diagram({ text, title = 'Diagram' }: { text: string; title?: string }) {
  const [drawn, setDrawn] = useState<Drawn | null>(null);
  const [large, setLarge] = useState(false);
  const dark = useSyncExternalStore(onTheme, isDark);
  useEffect(() => {
    let wanted = true;
    // Not while the text still grows.
    const timer = window.setTimeout(() => {
      draw(text, dark).then(
        (next) => {
          if (wanted) setDrawn(next);
          else if (next.picture) URL.revokeObjectURL(next.picture.url);
        },
        () => wanted && setDrawn({ text, picture: null }),
      );
    }, 150);
    return () => {
      wanted = false;
      window.clearTimeout(timer);
    };
  }, [text, dark]);
  useEffect(() => {
    const url = drawn?.picture?.url;
    return () => {
      if (url) URL.revokeObjectURL(url);
    };
  }, [drawn]);
  if (!drawn) return <p className="quiet-text">Drawing…</p>;
  if (!drawn.picture) return <pre tabIndex={0}>{text}</pre>;
  const { url, width, height } = drawn.picture;
  return (
    <div className="diagram">
      <button type="button" className="drawn" title="Enlarge" onClick={() => setLarge(true)}>
        <img src={url} width={width} height={height} alt={title} />
      </button>
      <div>
        <span className="quiet-text">Click to enlarge</span>
        <button
          type="button"
          className="icon"
          aria-label="Copy as Mermaid"
          title="Copy as Mermaid"
          onClick={() => void navigator.clipboard.writeText(text).catch(() => {})}
        >
          <Copy size={14} aria-hidden="true" />
        </button>
      </div>
      {large && (
        <Dialog title={title} className="large-diagram" onClose={() => setLarge(false)}>
          <img src={url} alt={title} />
        </Dialog>
      )}
    </div>
  );
});

/** Connections as a picture and as a table. */
export function Circuit({ connections }: { connections: Connections }) {
  const title = connections.title || 'Connections';
  return (
    <figure className="circuit">
      <figcaption>{title}</figcaption>
      <Diagram text={toMermaid(connections)} title={title} />
      <details>
        <summary>As a table ({connections.nets.length} nets)</summary>
        <table>
          <thead>
            <tr>
              <th>Net</th>
              <th>Pins</th>
            </tr>
          </thead>
          <tbody>
            {connections.nets.map((net, i) => (
              <tr key={i}>
                <td>{net.name}</td>
                <td>{net.pins.map((p) => `${p.ref}.${p.pin}`).join(', ')}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </details>
    </figure>
  );
}

/** A block of code that is meant as a picture. `null` for every other. */
export function pictureOf(language: string, text: string) {
  if (language === 'mermaid') return <Diagram text={text} />;
  const connections = language === 'connections' ? readConnections(text) : null;
  return connections && <Circuit connections={connections} />;
}
