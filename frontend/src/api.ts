// The shapes in crates/tamra-core/src/model.rs.

export type Status =
  | { state: 'absent' }
  | { state: 'rendering' }
  | { state: 'ready'; exportMs: number }
  | { state: 'failed'; message: string };

export interface Section<T> {
  status: Status;
  items: T[];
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
  snapshot: string;
  exporter:
    | { state: 'searching' }
    | { state: 'available'; name: string; version: string }
    | { state: 'missing'; message: string };
  schematic: Section<Sheet>;
  board: Section<Layer>;
}

export class SignedOut extends Error {}

export async function getProject(signal: AbortSignal): Promise<Project> {
  const response = await fetch('/api/v1/project', { signal });
  if (response.status === 401) throw new SignedOut();
  if (!response.ok) throw new Error(`Tamra answered with status ${response.status}`);
  return response.json();
}

export const assetUrl = (id: string) => `/api/v1/assets/${encodeURIComponent(id)}`;
