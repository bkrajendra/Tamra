import type { BoardDetails, Part, Pin, SheetDetails } from './api';
import { trackPath } from './geometry';
import { isSelected, type Selection } from './selection';

function Outlines({ parts }: { parts: Part[] }) {
  return parts.map((p) => <polygon key={p.id} className="picked-part" points={p.outline.join(' ')} />);
}

/** Drawn in millimetres over the sheet. */
export function SheetOverlay({ held, net, selection }: { held: SheetDetails; net: number; selection: Selection | null }) {
  const pins = held.parts.flatMap((p) => p.pins).filter((p) => p.net === net);
  const picked = held.parts.filter((p) => isSelected(p, selection));
  const pin = selection?.kind === 'part' ? selection.pin : null;
  return (
    <>
      {held.wires
        .filter((w) => w.net === net)
        .map(({ ends: [a, b] }) => (
          <line key={`${a} ${b}`} className="picked-net" strokeWidth={0.6} x1={a[0]} y1={a[1]} x2={b[0]} y2={b[1]} />
        ))}
      {[...pins, ...held.labels.filter((l) => l.net === net)].map((p, i) => (
        <circle key={i} className="picked-copper" cx={p.atMm[0]} cy={p.atMm[1]} r={0.6} />
      ))}
      <Outlines parts={picked} />
      {pin !== null &&
        picked
          .flatMap((p) => p.pins)
          .filter((p) => p.number === pin)
          .map((p, i) => <circle key={i} className="picked-pin" cx={p.atMm[0]} cy={p.atMm[1]} r={1} />)}
    </>
  );
}

function PadShape({ pin, className }: { pin: Pin; className: string }) {
  if (!pin.pad) return null;
  const [width, height] = pin.pad.sizeMm;
  const [x, y] = pin.atMm;
  return (
    <rect
      className={className}
      x={x - width / 2}
      y={y - height / 2}
      width={width}
      height={height}
      rx={pin.pad.cornerMm}
      transform={`rotate(${-pin.pad.rotationDeg} ${x} ${y})`}
    />
  );
}

interface BoardProps {
  board: BoardDetails;
  net: number;
  selection: Selection | null;
  shown: Set<string>;
}

/** Drawn in millimetres over the board. Copper on hidden layers stays hidden. */
export function BoardOverlay({ board, net, selection, shown }: BoardProps) {
  const seen = (p: Pin) => p.pad?.layers.some((l) => shown.has(l));
  const pads = board.parts.flatMap((p) => p.pins).filter((p) => p.net === net && seen(p));
  const picked = board.parts.filter((p) => isSelected(p, selection));
  const pin = selection?.kind === 'part' ? selection.pin : null;
  return (
    <>
      {board.fills
        .filter((f) => f.net === net && shown.has(f.layer))
        .map((f, i) => (
          <polygon key={i} className="picked-fill" points={f.points.join(' ')} />
        ))}
      {board.tracks
        .filter((t) => t.net === net && shown.has(t.layer))
        .map((t, i) => (
          <path key={i} className="picked-net" strokeWidth={t.widthMm} d={trackPath(t)} />
        ))}
      {pads.map((p, i) => (
        <PadShape key={i} className="picked-copper" pin={p} />
      ))}
      {board.vias
        .filter((v) => v.net === net && v.layers.some((l) => shown.has(l)))
        .map((v, i) => (
          <circle key={i} className="picked-copper" cx={v.atMm[0]} cy={v.atMm[1]} r={v.diameterMm / 2} />
        ))}
      <Outlines parts={picked} />
      {pin !== null &&
        picked
          .flatMap((p) => p.pins)
          .filter((p) => p.number === pin)
          .map((p, i) => <PadShape key={i} className="picked-pin" pin={p} />)}
    </>
  );
}
