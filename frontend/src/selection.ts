import type { ReviewPlace } from './agent';
import type { BoardDetails, Part, Pin, Point, SchematicDetails, SheetDetails } from './api';
import { area, boxOf, distanceToLine, distanceToPad, distanceToTrack, inside, type Box } from './geometry';
import { height } from './layers';

/** What the person picked. It names things in a way that holds in both views and after an update. */
export type Selection =
  | { kind: 'part'; keys: string[]; pin: string | null }
  | { kind: 'net'; name: string };

/** What was read of each document, if it was. */
export interface Documents {
  schematic: SchematicDetails | null;
  board: BoardDetails | null;
}

/** The symbols a part stands for. A footprint that is not from the schematic only stands for itself. */
const keysOf = (part: Part) => (part.links.length > 0 ? part.links : [part.id]);

export const selectPart = (part: Part, pin: Pin | null = null): Selection => ({
  kind: 'part',
  keys: keysOf(part),
  pin: pin?.number || null,
});

export const isSelected = (part: Part, selection: Selection | null) =>
  selection?.kind === 'part' && keysOf(part).some((key) => selection.keys.includes(key));

export interface OnSheet {
  sheet: string;
  part: Part;
}

export const partsOf = (schematic: SchematicDetails | null): OnSheet[] =>
  Object.entries(schematic?.sheets ?? {}).flatMap(([sheet, held]) => held.parts.map((part) => ({ sheet, part })));

/** The net that is picked, by itself or with a pin. For a pin, the document in view has the first word. */
export function netOf(selection: Selection | null, { schematic, board }: Documents, view: 'schematic' | 'board'): string | null {
  if (selection?.kind === 'net') return selection.name;
  if (!selection?.pin) return null;
  const of = (parts: Part[], nets: string[]) => {
    const pins = parts.filter((p) => isSelected(p, selection)).flatMap((p) => p.pins);
    const net = pins.find((p) => p.number === selection.pin && p.net !== null)?.net;
    return net == null ? null : (nets[net] ?? null);
  };
  const onBoard = board && of(board.parts, board.nets);
  const onSheets = schematic && of(partsOf(schematic).map((p) => p.part), schematic.nets);
  return view === 'board' ? (onBoard ?? onSheets) : (onSheets ?? onBoard);
}

function nearest<T>(items: Iterable<T>, distance: (item: T) => number, limit: number): T | null {
  let best: T | null = null;
  let least = limit;
  for (const item of items) {
    const d = distance(item);
    if (d <= least && (best === null || d < least)) [best, least] = [item, d];
  }
  return best;
}

/** The smallest part around `at`. */
function partAt(at: Point, parts: Part[]): Part | null {
  const around = parts.filter((p) => inside(at, p.outline));
  return around.sort((a, b) => area(a.outline) - area(b.outline))[0] ?? null;
}

const pinsOf = (parts: Part[]) => parts.flatMap((part) => part.pins.map((pin) => ({ part, pin })));

const net = (nets: string[], index: number | null | undefined): Selection | null => {
  const name = index == null ? undefined : nets[index];
  return name === undefined ? null : { kind: 'net', name };
};

/** What is at `at` on a sheet. `reach` is how far off a thin line may be, in mm. */
export function pickOnSheet(held: SheetDetails, nets: string[], at: Point, reach: number): Selection | null {
  const pin = nearest(pinsOf(held.parts), ({ pin }) => distanceToPad(at, pin), Math.max(reach, 0.5));
  if (pin) return selectPart(pin.part, pin.pin);
  const wire = nearest(held.wires, (w) => distanceToLine(at, ...w.ends), reach);
  if (wire) return net(nets, wire.net);
  const part = partAt(at, held.parts);
  return part && selectPart(part);
}

/** Whether a footprint is on a side of which anything is shown. */
const sideShown = (part: Part, shown: Set<string>) => [...shown].some((id) => id.startsWith((part.layer ?? '').slice(0, 2)));

/** What is at `at` on the board, as seen from the front. */
export function pickOnBoard(board: BoardDetails, shown: Set<string>, at: Point, reach: number): Selection | null {
  const visible = <T>(items: T[], layersOf: (item: T) => string[]) =>
    items
      .map((item) => ({ item, level: Math.max(...layersOf(item).filter((l) => shown.has(l)).map(height)) }))
      .filter(({ level }) => level > -Infinity)
      .sort((a, b) => b.level - a.level)
      .map(({ item }) => item);
  const pads = visible(pinsOf(board.parts), ({ pin }) => pin.pad?.layers ?? []);
  const tracks = visible(board.tracks, (t) => [t.layer]);
  const vias = visible(board.vias, (v) => v.layers);
  // What is right under the pointer comes before anything beside it.
  for (const limit of [0, reach]) {
    const pad = nearest(pads, ({ pin }) => distanceToPad(at, pin), limit);
    if (pad) return selectPart(pad.part, pad.pin);
    const toVia = (v: BoardDetails['vias'][number]) =>
      Math.max(0, Math.hypot(at[0] - v.atMm[0], at[1] - v.atMm[1]) - v.diameterMm / 2);
    const via = nearest(vias, toVia, limit);
    if (via) return net(board.nets, via.net);
    const track = nearest(tracks, (t) => distanceToTrack(at, t), limit);
    if (track) return net(board.nets, track.net);
  }
  const part = partAt(at, board.parts.filter((p) => sideShown(p, shown)));
  if (part) return selectPart(part);
  const fill = visible(board.fills, (f) => [f.layer]).find((f) => inside(at, f.points));
  return net(board.nets, fill?.net);
}

export const partBox = (part: Part) => boxOf([...part.outline, part.atMm]);

export function netBoxOnSheet(held: SheetDetails, index: number): Box | null {
  const wires = held.wires.filter((w) => w.net === index).flatMap((w) => w.ends);
  const labels = held.labels.filter((l) => l.net === index).map((l) => l.atMm);
  return boxOf([...wires, ...labels, ...pinsOf(held.parts).flatMap(({ pin }) => (pin.net === index ? [pin.atMm] : []))]);
}

export function netBoxOnBoard(board: BoardDetails, index: number): Box | null {
  const tracks = board.tracks.filter((t) => t.net === index).flatMap((t) => t.points);
  const vias = board.vias.filter((v) => v.net === index).map((v) => v.atMm);
  const fills = board.fills.filter((f) => f.net === index).flatMap((f) => f.points);
  return boxOf([...tracks, ...vias, ...fills, ...pinsOf(board.parts).flatMap(({ pin }) => (pin.net === index ? [pin.atMm] : []))]);
}

export interface Spot {
  view: 'schematic' | 'board';
  sheet?: string;
  box: Box | null;
  selection: Selection;
}

/** Where the first of the places is that one of the documents has, looking at `first` first. */
export function spotOf(places: ReviewPlace[], documents: Documents, first: 'schematic' | 'board'): Spot | null {
  const views = first === 'board' ? (['board', 'schematic'] as const) : (['schematic', 'board'] as const);
  for (const place of places) {
    for (const view of views) {
      const spot = view === 'board' ? onBoard(place, documents.board) : onSheets(place, documents.schematic);
      if (spot) return spot;
    }
  }
  return null;
}

/** The part, and the pin if one is named and there. A symbol with more units is where that pin is. */
function named<T>(place: Exclude<ReviewPlace, { net: string }>, all: T[], of: (one: T) => Part) {
  const own = all.filter((one) => of(one).reference === place.part);
  const wanted = 'pin' in place ? place.pin : null;
  const pinOf = (one: T) => of(one).pins.find((p) => p.number === wanted) ?? of(one).pins.find((p) => p.name === wanted) ?? null;
  const held = (wanted !== null && own.find(pinOf)) || own[0];
  return held ? { held, pin: pinOf(held) } : null;
}

const boxOfPart = (part: Part, pin: Pin | null) => (pin ? boxOf([pin.atMm]) : partBox(part));

function onBoard(place: ReviewPlace, board: BoardDetails | null): Spot | null {
  if (!board) return null;
  if ('net' in place) {
    const index = board.nets.indexOf(place.net);
    return index < 0 ? null : { view: 'board', box: netBoxOnBoard(board, index), selection: { kind: 'net', name: place.net } };
  }
  const found = named(place, board.parts, (p) => p);
  return found && { view: 'board', box: boxOfPart(found.held, found.pin), selection: selectPart(found.held, found.pin) };
}

function onSheets(place: ReviewPlace, schematic: SchematicDetails | null): Spot | null {
  if (!schematic) return null;
  if ('net' in place) {
    const index = schematic.nets.indexOf(place.net);
    for (const [sheet, held] of Object.entries(schematic.sheets)) {
      const box = index < 0 ? null : netBoxOnSheet(held, index);
      if (box) return { view: 'schematic', sheet, box, selection: { kind: 'net', name: place.net } };
    }
    return null;
  }
  const found = named(place, partsOf(schematic), (on) => on.part);
  if (!found) return null;
  const { sheet, part } = found.held;
  return { view: 'schematic', sheet, box: boxOfPart(part, found.pin), selection: selectPart(part, found.pin) };
}
