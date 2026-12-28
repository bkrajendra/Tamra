import { RotateCcw, Sun } from 'lucide-react';
import { BACKGROUNDS, FIRST_LOOK, KINDS, type Kind, type Look } from './look';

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
  return (
    <>
      <div className="scroll">
        <h3>Visibility</h3>
        <ul>
          {KINDS.map(({ id, label, color }) => (
            <li key={id}>
              <label className="row">
                <input type="checkbox" checked={!look.hidden.has(id)} onChange={() => toggle(id)} />
                <span className="swatch" style={{ backgroundColor: color }} />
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
        <label className="setting">
          <span>Lighting</span>
          <span className="slider">
            <Sun size={16} aria-hidden="true" />
            <input
              type="range"
              min={10}
              max={150}
              step={5}
              value={look.light}
              onChange={(e) => onLook({ ...look, light: Number(e.target.value) })}
            />
            <output>{look.light}%</output>
          </span>
        </label>
      </div>
      <div className="foot">
        <button
          type="button"
          className="button"
          onClick={() => {
            onLook(FIRST_LOOK);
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
