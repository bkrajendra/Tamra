export const THEMES = [
  { id: 'light', label: 'Light' },
  { id: 'dark', label: 'Dark' },
  { id: 'system', label: 'Same as the system' },
] as const;

export type Theme = (typeof THEMES)[number]['id'];

const COOKIE = 'tamra_theme';
const YEAR_S = 365 * 24 * 60 * 60;

/** Kept in a cookie: each start of Tamra has its own port, and only cookies are shared between ports. */
export function savedTheme(): Theme {
  const saved = new RegExp(`(?:^|; )${COOKIE}=(\\w+)`).exec(document.cookie)?.[1];
  return THEMES.find((t) => t.id === saved)?.id ?? 'light';
}

export function applyTheme(theme: Theme) {
  document.documentElement.dataset.theme = theme;
}

export function saveTheme(theme: Theme) {
  document.cookie = `${COOKIE}=${theme}; path=/; max-age=${YEAR_S}; samesite=strict`;
  applyTheme(theme);
}
