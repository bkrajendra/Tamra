import { readCookie, writeCookie } from './cookie';

export const THEMES = [
  { id: 'light', label: 'Light' },
  { id: 'dark', label: 'Dark' },
  { id: 'system', label: 'Same as the system' },
] as const;

export type Theme = (typeof THEMES)[number]['id'];

const COOKIE = 'tamra_theme';

export function savedTheme(): Theme {
  const saved = readCookie(COOKIE);
  return THEMES.find((t) => t.id === saved)?.id ?? 'light';
}

export function applyTheme(theme: Theme) {
  document.documentElement.dataset.theme = theme;
}

export function saveTheme(theme: Theme) {
  writeCookie(COOKIE, theme);
  applyTheme(theme);
}
