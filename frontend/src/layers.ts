import type { Layer } from './api';

const SHOWN_AT_FIRST = new Set(['F.Cu', 'B.Cu', 'F.SilkS', 'Edge.Cuts']);

export const shownAtFirst = (layers: Layer[]) =>
  new Set(layers.filter((l) => l.asset && SHOWN_AT_FIRST.has(l.id)).map((l) => l.id));

/** Choices of layers that people switch between, each with what is drawn of it. */
export function presets(layers: Layer[]): { label: string; ids: Set<string> }[] {
  const of = (wanted: (l: Layer) => boolean) => new Set(layers.filter((l) => l.asset && wanted(l)).map((l) => l.id));
  const outline = (l: Layer) => l.id === 'Edge.Cuts';
  return [
    { label: 'Default', ids: shownAtFirst(layers) },
    { label: 'Front', ids: of((l) => l.id.startsWith('F.') || outline(l)) },
    { label: 'Back', ids: of((l) => l.id.startsWith('B.') || outline(l)) },
    { label: 'Copper', ids: of((l) => l.copper || outline(l)) },
    { label: 'All', ids: of(() => true) },
    { label: 'None', ids: new Set<string>() },
  ];
}

/** Parts of the layer list. */
export const groups: [Group, ...Group[]] = [
  { label: 'All', has: () => true },
  { label: 'Copper', has: (l) => l.copper },
  { label: 'Silkscreen', has: (l) => l.id.endsWith('.SilkS') },
  { label: 'Mask', has: (l) => l.id.endsWith('.Mask') || l.id.endsWith('.Paste') },
];

interface Group {
  label: string;
  has: (layer: Layer) => boolean;
}

export const sameLayers = (a: Set<string>, b: Set<string>) => a.size === b.size && [...a].every((id) => b.has(id));

/** Height in the stack seen from the top: back, inner copper from the lowest up, front, outline. */
export function height(id: string): number {
  if (id === 'Edge.Cuts') return 1000;
  const inner = /^In(\d+)\.Cu$/.exec(id);
  if (inner) return 100 - Number(inner[1]);
  if (id.startsWith('B.')) return id === 'B.Cu' ? 20 : 10;
  if (id.startsWith('F.')) return id === 'F.Cu' ? 200 : 210;
  return 300;
}

export const bottomFirst = (layers: Layer[]) => [...layers].sort((a, b) => height(a.id) - height(b.id));
