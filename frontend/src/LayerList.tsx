import { ChevronDown, Layers as LayersIcon } from 'lucide-react';
import { useState } from 'react';
import type { Layer } from './api';
import { groups, presets, sameLayers } from './layers';
import { MenuButton } from './Menu';

interface Props {
  layers: Layer[];
  shown: Set<string>;
  /** Whether KiCad is done, so that a layer without a drawing has none. */
  drawn: boolean;
  filter: string;
  onShown: (ids: Set<string>) => void;
}

export function Layers({ layers, shown, drawn, filter, onShown }: Props) {
  const [group, setGroup] = useState(groups[0].label);
  const toggle = (id: string) => {
    const next = new Set(shown);
    if (!next.delete(id)) next.add(id);
    onShown(next);
  };
  const wanted = filter.trim().toLowerCase();
  const inGroup = groups.find((g) => g.label === group) ?? groups[0];
  const listed = layers.filter((l) => inGroup.has(l) && [l.name, l.id].some((t) => t.toLowerCase().includes(wanted)));
  const all = presets(layers);
  const preset = all.find((p) => sameLayers(p.ids, shown));
  return (
    <>
      <div className="chips" role="group" aria-label="List">
        {groups.map(({ label }) => (
          <button key={label} type="button" aria-pressed={label === group} onClick={() => setGroup(label)}>
            {label}
          </button>
        ))}
      </div>
      <ul className="scroll">
        {listed.map((l) => (
          <li key={l.id}>
            <label className="row">
              <input type="checkbox" checked={shown.has(l.id)} disabled={!l.asset} onChange={() => toggle(l.id)} />
              <span className="swatch" style={{ backgroundColor: l.color ?? 'transparent' }} />
              <span>{l.name}</span>
              {!l.asset && drawn && <span className="number">not drawn</span>}
            </label>
          </li>
        ))}
      </ul>
      {listed.length === 0 && <p className="quiet">No layer matches.</p>}
      <div className="foot">
        <MenuButton
          up
          label="Layer presets"
          className="select"
          items={all.map((p) => ({
            label: p.label,
            checked: p === preset,
            disabled: !drawn,
            run: () => onShown(p.ids),
          }))}
        >
          <LayersIcon size={16} aria-hidden="true" />
          <span>{preset ? `Preset: ${preset.label}` : 'Layer presets'}</span>
          <ChevronDown size={16} aria-hidden="true" />
        </MenuButton>
      </div>
    </>
  );
}
