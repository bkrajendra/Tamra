import type { Layer } from './api';
import { presets, sameLayers } from './layers';

interface Props {
  layers: Layer[];
  shown: Set<string>;
  /** Whether KiCad is done, so that a layer without a drawing has none. */
  drawn: boolean;
  onShown: (ids: Set<string>) => void;
}

export function Layers({ layers, shown, drawn, onShown }: Props) {
  const toggle = (id: string) => {
    const next = new Set(shown);
    if (!next.delete(id)) next.add(id);
    onShown(next);
  };
  return (
    <>
      <div className="presets" role="group" aria-label="Show">
        {presets(layers).map((p) => (
          <button
            key={p.label}
            type="button"
            aria-pressed={sameLayers(p.ids, shown)}
            disabled={!drawn}
            onClick={() => onShown(p.ids)}
          >
            {p.label}
          </button>
        ))}
      </div>
      <ul>
        {layers.map((l) => (
          <li key={l.id}>
            <label className="row">
              <input type="checkbox" checked={shown.has(l.id)} disabled={!l.asset} onChange={() => toggle(l.id)} />
              <span>{l.name}</span>
              {!l.asset && drawn && <span className="number">not drawn</span>}
            </label>
          </li>
        ))}
      </ul>
    </>
  );
}
