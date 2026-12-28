import { useSyncExternalStore } from 'react';
import { readCookie, writeCookie } from './cookie';

export const THEMES = [
  { id: 'light', label: 'Light' },
  { id: 'dark', label: 'Dark' },
  { id: 'system', label: 'Same as the system' },
] as const;

/** What buttons and marks are coloured in. The colours are in styles.css, by these names. */
export const COLORS = [
  { id: 'copper', label: 'Copper' },
  { id: 'blue', label: 'Blue' },
  { id: 'teal', label: 'Teal' },
  { id: 'violet', label: 'Violet' },
  { id: 'graphite', label: 'Graphite' },
] as const;

export interface Appearance {
  theme: (typeof THEMES)[number]['id'];
  colors: (typeof COLORS)[number]['id'];
  /** Whether sheets stay white in the dark theme. */
  sheets: 'follow' | 'white';
}

const COOKIES = { theme: 'tamra_theme', colors: 'tamra_colors', sheets: 'tamra_sheets' } as const;

function saved(): Appearance {
  const [theme, colors] = [readCookie(COOKIES.theme), readCookie(COOKIES.colors)];
  return {
    theme: THEMES.find((t) => t.id === theme)?.id ?? 'light',
    colors: COLORS.find((c) => c.id === colors)?.id ?? 'copper',
    sheets: readCookie(COOKIES.sheets) === 'white' ? 'white' : 'follow',
  };
}

let now = saved();
const listeners = new Set<() => void>();
const system = window.matchMedia('(prefers-color-scheme: dark)');

function listen(listener: () => void) {
  listeners.add(listener);
  system.addEventListener('change', listener);
  return () => {
    listeners.delete(listener);
    system.removeEventListener('change', listener);
  };
}

export function applyAppearance() {
  const { dataset } = document.documentElement;
  dataset.theme = now.theme;
  dataset.colors = now.colors;
}

export function changeAppearance(change: Partial<Appearance>) {
  now = { ...now, ...change };
  for (const name of Object.keys(COOKIES) as (keyof Appearance)[]) {
    if (change[name]) writeCookie(COOKIES[name], change[name]);
  }
  applyAppearance();
  for (const listener of listeners) listener();
}

export const useAppearance = () => useSyncExternalStore(listen, () => now);

const isDark = () => now.theme === 'dark' || (now.theme === 'system' && system.matches);

/** Whether the page is dark now, by choice or as the system is. */
export const useDark = () => useSyncExternalStore(listen, isDark);
