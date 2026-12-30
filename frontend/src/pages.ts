import blank from '../../crates/tamra-kicad/src/templates/page-blank.kicad_wks?raw';
import compact from '../../crates/tamra-kicad/src/templates/page-compact.kicad_wks?raw';
import frame from '../../crates/tamra-kicad/src/templates/page-frame.kicad_wks?raw';
import signOff from '../../crates/tamra-kicad/src/templates/page-sign-off.kicad_wks?raw';
import type { PageSettings, PageSize, WantedPages } from './api';
import standard from './standard.kicad_wks?raw';

export const CUSTOM = 'User';

/** KiCad's names, what people call them, and their size when they lie. */
export const SIZES: { id: string; label: string; mm: [number, number] }[] = [
  { id: 'A5', label: 'A5', mm: [210, 148] },
  { id: 'A4', label: 'A4', mm: [297, 210] },
  { id: 'A3', label: 'A3', mm: [420, 297] },
  { id: 'A2', label: 'A2', mm: [594, 420] },
  { id: 'A1', label: 'A1', mm: [841, 594] },
  { id: 'A0', label: 'A0', mm: [1189, 841] },
  { id: 'A', label: 'ANSI A', mm: [279.4, 215.9] },
  { id: 'B', label: 'ANSI B', mm: [431.8, 279.4] },
  { id: 'C', label: 'ANSI C', mm: [558.8, 431.8] },
  { id: 'D', label: 'ANSI D', mm: [863.6, 558.8] },
  { id: 'E', label: 'ANSI E', mm: [1117.6, 863.6] },
  { id: 'USLetter', label: 'US Letter', mm: [279.4, 215.9] },
  { id: 'USLegal', label: 'US Legal', mm: [355.6, 215.9] },
  { id: 'USLedger', label: 'US Ledger', mm: [431.8, 279.4] },
  { id: 'GERBER', label: 'Gerber', mm: [812.8, 812.8] },
];

/** Width and height of the page as it is turned. */
export function sizeOf({ size, portrait, widthMm, heightMm }: PageSize): [number, number] {
  if (size === CUSTOM) return [widthMm || 297, heightMm || 210];
  const [width, height] = SIZES.find((s) => s.id === size)?.mm ?? [297, 210];
  return portrait ? [height, width] : [width, height];
}

/** The drawing sheets to choose from. The files are those that go into the project, but for KiCad's own. */
export const TEMPLATES = [
  { id: 'standard', label: 'KiCad standard', text: standard },
  { id: 'compact', label: 'Compact', text: compact },
  { id: 'signOff', label: 'Sign-off', text: signOff },
  { id: 'frame', label: 'Frame only', text: frame },
  { id: 'blank', label: 'Blank', text: blank },
];
/** One that is not from Tamra. */
export const OTHER = 'other';

export const NEW_PAGE: WantedPages = {
  settings: {
    paper: { size: 'A4', portrait: false, widthMm: null, heightMm: null },
    title: '',
    date: '',
    revision: '',
    company: '',
    comments: Array<string>(9).fill(''),
  },
  template: 'standard',
};

/** The fields that a sheet can have for itself, besides `paper`. */
export const TEXTS = [
  { id: 'title', label: 'Title' },
  { id: 'company', label: 'Company' },
  { id: 'revision', label: 'Revision' },
  { id: 'date', label: 'Issue date' },
  ...Array.from({ length: 9 }, (_, i) => ({ id: `comment${i + 1}`, label: `Comment ${i + 1}` })),
];

const SIGNED = ['Drawn by', 'Checked by', 'Approved by'];

/** What the template makes of a field. */
export const labelOf = ({ id, label }: (typeof TEXTS)[number], template: string) => {
  const signed = template === 'signOff' && id.startsWith('comment') ? SIGNED[Number(id.slice(7)) - 1] : undefined;
  return signed ? `${signed} (${label.toLowerCase()})` : label;
};

export function textOf(settings: PageSettings, id: string): string {
  if (id.startsWith('comment')) return settings.comments[Number(id.slice(7)) - 1] ?? '';
  return settings[id as 'title' | 'date' | 'revision' | 'company'];
}

export function withText(settings: PageSettings, id: string, text: string): PageSettings {
  if (!id.startsWith('comment')) return { ...settings, [id]: text };
  const at = Number(id.slice(7)) - 1;
  return { ...settings, comments: settings.comments.map((old, i) => (i === at ? text : old)) };
}

/** The fields in words, for a sentence or a list. */
export const fieldNames = (own: string[]) =>
  [{ id: 'paper', label: 'Paper' }, ...TEXTS]
    .filter(({ id }) => own.includes(id))
    .map(({ label }) => label)
    .join(', ');
