import type { Found, Tools } from './api';

/** A version without the part that only names the build. */
export const shortVersion = (version: string) => /^[\d.]+(?:-rc\.?\d+)?/.exec(version)?.[0] ?? version;

export interface Tool {
  id: 'kicad' | 'kicadAi' | 'freerouting' | 'pcbparts';
  name: string;
  need: 'Required' | 'Recommended' | 'Optional';
  what: string;
  licence: string;
  home: string;
}

export const TOOLS: Tool[] = [
  {
    id: 'kicad',
    name: 'KiCad',
    need: 'Required',
    what: 'Draws schematics and boards, and runs ERC and DRC',
    licence: 'GPL-3.0-or-later',
    home: 'https://www.kicad.org',
  },
  {
    id: 'kicadAi',
    name: 'kicad-ai-mcp',
    need: 'Recommended',
    what: 'Lets an AI assistant edit the design while you watch it here',
    licence: 'GPL-3.0-or-later',
    home: 'https://github.com/bkrajendra/thingsvu-tools',
  },
  {
    id: 'freerouting',
    name: 'Freerouting',
    need: 'Optional',
    what: 'Routes a whole board for the AI assistant',
    licence: 'GPL-3.0',
    home: 'https://github.com/freerouting/freerouting',
  },
  {
    id: 'pcbparts',
    name: 'pcbparts',
    need: 'Optional',
    what: 'Online service that finds parts, stock and prices for the AI assistant',
    licence: 'MIT',
    home: 'https://github.com/Averyy/pcbparts-mcp',
  },
];

/** What does not work with a KiCad before 11. */
export const KICAD_10_LIMITS =
  'KiCad 10 is supported in part. Changes that are not saved do not show, and boards take longer to draw. KiCad 11 is recommended.';

export function stateOf(id: Tool['id'], found: Found): string {
  switch (found.state) {
    case 'searching':
      return 'Looking…';
    case 'ready':
      if (id === 'pcbparts') return 'Connected to Claude Code';
      return found.version ?? 'Installed';
    case 'missing':
      // Claude Desktop keeps the addresses of such services in the account.
      return id === 'pcbparts' ? 'Not in Claude Code' : 'Not found';
  }
}

/** The programs for the status bar. The ones that are missing are left out, but not KiCad. */
export function versionsOf(tools: Tools): { name: string; text: string; title: string }[] {
  return TOOLS.flatMap(({ id, name }) => {
    const found = tools[id];
    if (id === 'pcbparts') return [];
    if (found.state === 'ready') {
      const version = found.version && shortVersion(found.version);
      const title = [found.version, found.partial ? KICAD_10_LIMITS : null].filter(Boolean).join('\n');
      return [{ name, text: [name === 'kicad-ai-mcp' ? 'kicad-ai' : name, version].filter(Boolean).join(' '), title }];
    }
    if (id !== 'kicad') return [];
    const text = found.state === 'searching' ? 'Looking for KiCad…' : 'KiCad unavailable';
    return [{ name, text, title: found.state === 'missing' ? (found.message ?? '') : '' }];
  });
}
