/** What can be hidden in 3D, by the end of KiCad's name for its mesh. All else is parts. */
export const KINDS = [
  { id: 'board', label: 'Board', ends: ['_PCB'], color: '#b8a878' },
  { id: 'parts', label: 'Components', ends: [], color: '#8d8f98' },
  { id: 'copper', label: 'Copper', ends: ['_copper', '_pad', '_via'], color: '#c58a3d' },
  { id: 'soldermask', label: 'Solder mask', ends: ['_soldermask'], color: '#1f8a4c' },
  { id: 'silkscreen', label: 'Silkscreen', ends: ['_silkscreen'], color: '#ffffff' },
] as const;

export type Kind = (typeof KINDS)[number]['id'];

export const BACKGROUNDS = [
  { id: 'dark', label: 'Dark', color: '#23262e' },
  { id: 'light', label: 'Light', color: '#e4e6ec' },
  { id: 'slate', label: 'Slate', color: '#9a9fbd' },
] as const;

export const backgroundFor = (dark: boolean) => BACKGROUNDS[dark ? 0 : 1].color;

/** How the board in 3D is shown. */
export interface Look {
  hidden: ReadonlySet<Kind>;
  axes: boolean;
  /** `null` goes with the theme. */
  background: string | null;
  /** In percent. */
  light: number;
}

export const FIRST_LOOK: Look = { hidden: new Set(), axes: false, background: null, light: 70 };

/** With the background that is seen. */
export type Seen = Look & { background: string };
