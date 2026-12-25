const YEAR_S = 365 * 24 * 60 * 60;

/** Kept in a cookie: each start of Tamra has its own port, and only cookies are shared between ports. */
export const readCookie = (name: string) => new RegExp(`(?:^|; )${name}=(\\w+)`).exec(document.cookie)?.[1];

export function writeCookie(name: string, value: string) {
  document.cookie = `${name}=${value}; path=/; max-age=${YEAR_S}; samesite=strict`;
}
