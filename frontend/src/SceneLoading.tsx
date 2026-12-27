import type { CSSProperties } from 'react';
import { assetUrl, type Project } from './api';
import { KINDS, type Kind, type Look } from './look';

/** What a board is made of, from the bottom up, each with the layer that is drawn on it. */
const FILMS: { kind: Kind; layer?: string }[] = [
  { kind: 'copper', layer: 'B.Cu' },
  { kind: 'board' },
  { kind: 'copper', layer: 'F.Cu' },
  { kind: 'soldermask' },
  { kind: 'silkscreen', layer: 'F.SilkS' },
];

interface Props {
  board: Project['board'];
  look: Look;
  message: string;
  hint?: string;
  /** The board in 3D is there, so this fades away. */
  done: boolean;
  onGone: () => void;
}

/**
 * The layers of this board, coming together over and over until its 3D view is there. Only `translate` and
 * `opacity` change, so that it stays smooth while the page is busy with reading the 3D file.
 */
export function SceneLoading({ board, look, message, hint, done, onGone }: Props) {
  const box = board.items.find((l) => l.asset)?.viewBox;
  const ratio = box && box[2] > 0 && box[3] > 0 ? box[2] / box[3] : 1.5;
  return (
    <div
      className="scene-loading"
      data-done={done}
      style={{ background: look.background, '--ratio': ratio } as CSSProperties}
      onAnimationEnd={(e) => {
        // Those of the layers end here too.
        if (done && e.target === e.currentTarget) onGone();
      }}
    >
      <div className="films" aria-hidden="true">
        {FILMS.map(({ kind, layer }, at) => {
          const asset = board.items.find((l) => l.id === layer)?.asset;
          const color = KINDS.find((k) => k.id === kind)?.color;
          return (
            <div key={layer ?? kind} data-kind={kind} style={{ '--at': at, '--color': color } as CSSProperties}>
              {asset && <span style={{ maskImage: `url("${assetUrl(asset)}")` }} />}
            </div>
          );
        })}
      </div>
      <div className="card" role="status">
        <strong>{message}</strong>
        {hint && <p>{hint}</p>}
      </div>
    </div>
  );
}
