// The shapes in crates/tamra-core/src/model.rs.

export type Status =
  | { state: 'absent' }
  | { state: 'rendering' }
  | { state: 'ready'; exportMs: number }
  | { state: 'failed'; message: string };

/** How the drawings compare with the newest state known. */
export type Update = { state: 'current' } | { state: 'updating' } | { state: 'stale'; message: string };

export interface Section<T> {
  status: Status;
  items: T[];
  update: Update;
  /** The drawings show changes that are not in the project's files. */
  unsaved: boolean;
  snapshot: string | null;
  /** Where to read what the document holds. */
  details: string | null;
  check: Check;
}

/** KiCad's ERC or DRC. Nothing is known until one has run. */
export type Check =
  | { state: 'notRun' }
  | { state: 'running' }
  | { state: 'done'; findings: string; errors: number; warnings: number; excluded: number; current: boolean }
  | { state: 'failed'; message: string };

export interface Finding {
  severity: 'error' | 'warning' | 'excluded';
  rule: string;
  message: string;
  /** The sheet's id, for a schematic. */
  sheet: string | null;
  items: { text: string; atMm: Point | null }[];
}

/** The area a drawing covers: left, top, width and height in the millimetres of the document. */
export type ViewBox = [number, number, number, number];

export interface Sheet {
  id: string;
  name: string;
  path: string;
  file: string;
  page: string;
  depth: number;
  asset: string | null;
  viewBox: ViewBox | null;
}

export interface Layer {
  id: string;
  name: string;
  copper: boolean;
  asset: string | null;
  viewBox: ViewBox | null;
}

export interface Project {
  name: string;
  exporter:
    | { state: 'searching' }
    | { state: 'available'; name: string; version: string }
    | { state: 'missing'; message: string };
  schematic: Section<Sheet>;
  board: Section<Layer>;
  /** The board in 3D. It is only made when asked for. */
  scene: {
    making: boolean;
    shown: { asset: string; current: boolean; exportMs: number; missingModels: string[] } | null;
    failed: { message: string; current: boolean } | null;
  };
  live: { connection: 'none' | 'connected' | 'lost'; activity: Activity[] };
}

/** Something a connected design tool did. */
export interface Activity {
  id: number;
  document: 'schematic' | 'board';
  tool: string;
  summary: string;
  status: 'verified' | 'applied' | 'failed';
  objects: string[];
  at: string;
  kept: 'unsaved' | 'saved' | 'discarded';
}

// The shapes in crates/tamra-core/src/details.rs.

/** Millimetres as KiCad counts them, y down. */
export type Point = [number, number];

/** Points into the document's `nets`. */
type NetIndex = number | null;

export interface Pin {
  number: string;
  name: string;
  net: NetIndex;
  atMm: Point;
  /** Only for a footprint's. */
  pad: { sizeMm: Point; rotationDeg: number; cornerMm: number; layers: string[] } | null;
}

export interface Part {
  id: string;
  reference: string;
  value: string;
  unit: number | null;
  library: string;
  layer: string | null;
  atMm: Point;
  rotationDeg: number;
  notFitted: boolean;
  fields: Record<string, string>;
  /** The symbols it stands for: a symbol's own first, then the part's other units. */
  links: string[];
  outline: Point[];
  pins: Pin[];
}

export interface SheetDetails {
  paper: string;
  title: string;
  date: string;
  revision: string;
  company: string;
  comments: string[];
  parts: Part[];
  wires: { net: NetIndex; ends: [Point, Point] }[];
  labels: { net: NetIndex; text: string; atMm: Point }[];
}

export interface SchematicDetails {
  nets: string[];
  sheets: Record<string, SheetDetails>;
}

export interface Track {
  net: NetIndex;
  layer: string;
  widthMm: number;
  /** Start and end, with a point between them for an arc. */
  points: Point[];
}

export interface BoardDetails {
  sizeMm: [number, number] | null;
  thicknessMm: number | null;
  copperLayers: number;
  nets: string[];
  tracks: Track[];
  vias: { net: NetIndex; layers: string[]; atMm: Point; diameterMm: number }[];
  zones: number;
  fills: { net: NetIndex; layer: string; points: Point[] }[];
  parts: Part[];
}

export async function readDetails<T>(id: string): Promise<T> {
  const response = await fetch(`/api/v1/details/${encodeURIComponent(id)}`);
  if (!response.ok) throw new Error(`the server answered ${response.status}`);
  return (await response.json()) as T;
}

/** Asks for KiCad's check of a document. How it goes comes with the project. */
export const runCheck = (document: 'schematic' | 'board') => start(`checks/${document}`);

/** Asks for the board in 3D. How it goes comes with the project. */
export const makeScene = () => start('scene');

async function start(work: string): Promise<void> {
  const response = await fetch(`/api/v1/${work}`, { method: 'POST' });
  // 409: it is running already.
  if (!response.ok && response.status !== 409) throw new Error(`the server answered ${response.status}`);
}

/** Whether this browser may see the project: false when the address was opened without its key. */
export async function isSignedIn(): Promise<boolean> {
  const response = await fetch('/api/v1/project');
  return response.status !== 401;
}

export const sceneUrl = (id: string) => `/api/v1/scene/${encodeURIComponent(id)}`;

export const assetUrl = (id: string) => `/api/v1/assets/${encodeURIComponent(id)}`;
