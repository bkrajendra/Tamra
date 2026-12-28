import { RotateCcw } from 'lucide-react';
import { BACKGROUNDS, EFFECTS, FIRST_LOOK, KINDS, LEVELS, MASKS, QUALITIES, TONES, type Kind, type Look } from './look';

interface Props {
  look: Look;
  /** The one that is seen, chosen or not. */
  background: string;
  onLook: (look: Look) => void;
  onReset: () => void;
}

/** What is shown of the board in 3D, and how. */
export function SceneSettings({ look, background, onLook, onReset }: Props) {
  const toggle = (id: Kind) => {
    const hidden = new Set(look.hidden);
    if (!hidden.delete(id)) hidden.add(id);
    onLook({ ...look, hidden });
  };
  const quality = look.quality ?? 'standard';
  const mask = MASKS.find((m) => m.id === look.mask)?.color;
  return (
    <>
      <div className="scroll">
        <h3>Visibility</h3>
        <ul>
          {KINDS.map(({ id, label, color }) => (
            <li key={id}>
              <label className="row">
                <input type="checkbox" checked={!look.hidden.has(id)} onChange={() => toggle(id)} />
                <span className="swatch" style={{ backgroundColor: (id === 'soldermask' && mask) || color }} />
                <span>{label}</span>
              </label>
            </li>
          ))}
          <li>
            <label className="row">
              <input type="checkbox" checked={look.axes} onChange={() => onLook({ ...look, axes: !look.axes })} />
              <svg className="swatch-axes" viewBox="0 0 26 16" fill="none" strokeWidth="2" aria-hidden="true">
                <path d="M13 10V1" stroke="#2f7de1" />
                <path d="M13 10 4 15" stroke="#d63a2f" />
                <path d="m13 10 9 5" stroke="#2e9e4f" />
              </svg>
              <span>Axes</span>
            </label>
          </li>
        </ul>
        <h3>Appearance</h3>
        <div className="setting" role="group" aria-labelledby="quality-label">
          <span id="quality-label">Rendering</span>
          <span className="segments">
            {QUALITIES.map(({ id, label }) => (
              <button key={id} type="button" aria-pressed={quality === id} onClick={() => onLook({ ...look, quality: id })}>
                {label}
              </button>
            ))}
          </span>
        </div>
        <div className="setting" role="group" aria-labelledby="mask-label">
          <span id="mask-label">Solder mask</span>
          <span className="colors">
            {MASKS.map(({ id, label, color }) => (
              <button
                key={id}
                type="button"
                className={color ? undefined : 'auto'}
                style={{ backgroundColor: color ?? undefined }}
                aria-label={label}
                title={label}
                aria-pressed={look.mask === id}
                onClick={() => onLook({ ...look, mask: id })}
              >
                {!color && 'Auto'}
              </button>
            ))}
          </span>
        </div>
        <div className="setting" role="group" aria-labelledby="background-label">
          <span id="background-label">Background</span>
          <span className="colors">
            {BACKGROUNDS.map(({ id, label, color }) => (
              <button
                key={id}
                type="button"
                style={{ backgroundColor: color }}
                aria-label={label}
                title={label}
                aria-pressed={background === color}
                onClick={() => onLook({ ...look, background: color })}
              />
            ))}
          </span>
        </div>
        {quality === 'standard' ? (
          <Level label="Lighting" min={10} max={150} value={look.light} onChange={(light) => onLook({ ...look, light })} />
        ) : (
          <>
            <h3>Light</h3>
            {LEVELS.map(({ id, label, max }) => (
              <Level key={id} label={label} min={0} max={max} value={look[id]} onChange={(level) => onLook({ ...look, [id]: level })} />
            ))}
            <label className="setting">
              <span>Tone mapping</span>
              <select
                className="field"
                value={look.tone}
                onChange={(e) => onLook({ ...look, tone: TONES.find((t) => t.id === e.target.value)?.id ?? 'neutral' })}
              >
                {TONES.map(({ id, label }) => (
                  <option key={id} value={id}>
                    {label}
                  </option>
                ))}
              </select>
            </label>
            <h3>Effects</h3>
            <ul>
              {EFFECTS.map(({ id, label }) => (
                <li key={id}>
                  <label className="row">
                    <span>{label}</span>
                    <input
                      type="checkbox"
                      role="switch"
                      className="switch"
                      checked={look[id]}
                      onChange={() => onLook({ ...look, [id]: !look[id] })}
                    />
                  </label>
                </li>
              ))}
            </ul>
          </>
        )}
      </div>
      <div className="foot">
        <button
          type="button"
          className="button"
          onClick={() => {
            onLook({ ...FIRST_LOOK, quality: look.quality });
            onReset();
          }}
        >
          <RotateCcw size={16} aria-hidden="true" />
          Reset view
        </button>
      </div>
    </>
  );
}

interface LevelProps {
  label: string;
  min: number;
  max: number;
  /** In percent. */
  value: number;
  onChange: (value: number) => void;
}

function Level({ label, min, max, value, onChange }: LevelProps) {
  return (
    <label className="setting">
      <span>{label}</span>
      <span className="slider">
        <input type="range" min={min} max={max} step={5} value={value} onChange={(e) => onChange(Number(e.target.value))} />
        <output>{value}%</output>
      </span>
    </label>
  );
}
