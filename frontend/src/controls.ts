import { useSyncExternalStore } from 'react';
import type { Point } from './api';

/** What the toolbar and the menus can do with the view that is on screen. */
export interface Controls {
  zoom: (factor: number) => void;
  fit: () => void;
  /** Only in 3D. */
  look?: (side: Side) => void;
  picture?: () => Promise<Blob | null>;
}

export const SIDES = ['Tilted', 'Front', 'Back'] as const;
export type Side = (typeof SIDES)[number];

export const ZOOM_IN = 1.25;
export const ZOOM_OUT = 0.8;

/** Select picks what is clicked, and pan only moves the drawing. Dragging moves it in both. */
export type Tool = 'select' | 'pan';

/** Where the pointer is over the drawing. Kept apart, so that only the status bar follows it. */
let pointer: Point | null = null;
const listeners = new Set<() => void>();

export function setPointer(at: Point | null) {
  pointer = at;
  for (const listener of listeners) listener();
}

export const usePointer = () =>
  useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    () => pointer,
  );
