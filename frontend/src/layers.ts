import type { Layer } from './api';

const SHOWN_AT_FIRST = new Set(['F.Cu', 'B.Cu', 'F.SilkS', 'Edge.Cuts']);

export const shownAtFirst = (layers: Layer[]) =>
  new Set(layers.filter((l) => l.asset && SHOWN_AT_FIRST.has(l.id)).map((l) => l.id));

/** Height in the stack seen from the top: back, inner copper from the lowest up, front, outline. */
function height(id: string): number {
  if (id === 'Edge.Cuts') return 1000;
  const inner = /^In(\d+)\.Cu$/.exec(id);
  if (inner) return 100 - Number(inner[1]);
  if (id.startsWith('B.')) return id === 'B.Cu' ? 20 : 10;
  if (id.startsWith('F.')) return id === 'F.Cu' ? 200 : 210;
  return 300;
}

export const bottomFirst = (layers: Layer[]) => [...layers].sort((a, b) => height(a.id) - height(b.id));
