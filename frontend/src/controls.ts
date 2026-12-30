import { useSyncExternalStore } from 'react';
import type { Point } from './api';
import { readCookie, writeCookie } from './cookie';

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

/**
 * Select picks what is clicked, and pan only moves the drawing. Dragging moves it in both.
 * In 3D, dragging turns the board with the first, and moves it with the second.
 */
export type Tool = 'select' | 'pan';

const TOOLS_COOKIE = 'tamra_tools';

/** Whether the tools button floats over the drawing. */
export const savedToolsShown = () => readCookie(TOOLS_COOKIE) !== 'hidden';
export const saveToolsShown = (shown: boolean) => writeCookie(TOOLS_COOKIE, shown ? 'shown' : 'hidden');

const FRAME_COOKIE = 'tamra_frame';

/** Whether sheets are shown with their frame and title block. */
export const savedFrame = () => readCookie(FRAME_COOKIE) === 'shown';
export const saveFrame = (shown: boolean) => writeCookie(FRAME_COOKIE, shown ? 'shown' : 'hidden');

const FOLLOW_COOKIE = 'tamra_follow';

/** Whether the view goes along to where the assistant works, without asking. */
export const savedFollows = () => readCookie(FOLLOW_COOKIE) === 'always';
export const saveFollows = (follows: boolean) => writeCookie(FOLLOW_COOKIE, follows ? 'always' : 'ask');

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
