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
}

export interface Sheet {
  id: string;
  name: string;
  path: string;
  file: string;
  page: string;
  depth: number;
  asset: string | null;
}

export interface Layer {
  id: string;
  name: string;
  copper: boolean;
  asset: string | null;
}

export interface Project {
  name: string;
  exporter:
    | { state: 'searching' }
    | { state: 'available'; name: string; version: string }
    | { state: 'missing'; message: string };
  schematic: Section<Sheet>;
  board: Section<Layer>;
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

/** Whether this browser may see the project: false when the address was opened without its key. */
export async function isSignedIn(): Promise<boolean> {
  const response = await fetch('/api/v1/project');
  return response.status !== 401;
}

export const assetUrl = (id: string) => `/api/v1/assets/${encodeURIComponent(id)}`;
