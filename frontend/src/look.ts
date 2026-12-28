import { readCookie, writeCookie } from './cookie';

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

/** `null` is the colour that the board's stackup names. */
export const MASKS = [
  { id: 'design', label: 'As designed', color: null },
  { id: 'green', label: 'Green', color: '#0a6a30' },
  { id: 'black', label: 'Black', color: '#101113' },
  { id: 'blue', label: 'Blue', color: '#0b3d91' },
] as const;

export type Mask = (typeof MASKS)[number]['id'];

/** Realistic draws light, shadows and materials as they are, which asks more of the graphics chip. */
export const QUALITIES = [
  { id: 'realistic', label: 'Realistic' },
  { id: 'standard', label: 'Standard' },
] as const;

export type Quality = (typeof QUALITIES)[number]['id'];

/** How light becomes colours on the screen. */
export const TONES = [
  { id: 'neutral', label: 'Neutral' },
  { id: 'film', label: 'Film' },
  { id: 'soft', label: 'Soft' },
  { id: 'none', label: 'None' },
] as const;

export type Tone = (typeof TONES)[number]['id'];

/** Those of the realistic view, in percent. */
export const LEVELS = [
  { id: 'direct', label: 'Direct light', max: 200 },
  { id: 'ambient', label: 'Ambient light', max: 200 },
  { id: 'reflections', label: 'Reflections', max: 200 },
  { id: 'exposure', label: 'Exposure', max: 200 },
] as const;

export const EFFECTS = [
  { id: 'partShadows', label: 'Shadows on the board' },
  { id: 'groundShadow', label: 'Shadow on the ground' },
  { id: 'groundReflection', label: 'Reflection on the ground' },
  { id: 'occlusion', label: 'Ambient occlusion' },
  { id: 'texture', label: 'Board texture' },
] as const;

type Levels = Record<(typeof LEVELS)[number]['id'], number>;
type Effects = Record<(typeof EFFECTS)[number]['id'], boolean>;

/** How the board in 3D is shown. */
export interface Look extends Levels, Effects {
  hidden: ReadonlySet<Kind>;
  axes: boolean;
  /** `null` goes with the theme. */
  background: string | null;
  /** In percent, for the standard view. */
  light: number;
  /** `null` until the person has chosen. */
  quality: Quality | null;
  mask: Mask;
  tone: Tone;
}

export const FIRST_LOOK: Look = {
  hidden: new Set(),
  axes: false,
  background: null,
  light: 70,
  quality: null,
  mask: 'design',
  tone: 'neutral',
  direct: 100,
  ambient: 100,
  reflections: 100,
  exposure: 100,
  partShadows: true,
  groundShadow: true,
  groundReflection: true,
  occlusion: true,
  texture: true,
};

/** What the scene needs to know: with the background that is seen, and what the design says about its pads. */
export type Seen = Look & { background: string; finish: string | null };

const COOKIE = 'tamra_scene';

/** What was chosen before. What is hidden, and the background, start anew each time. */
export function savedLook(): Look {
  const said = readCookie(COOKIE)?.split('_') ?? [];
  const [quality, mask, tone] = said;
  const look = { ...FIRST_LOOK };
  look.quality = QUALITIES.find((q) => q.id === quality)?.id ?? null;
  look.mask = MASKS.find((m) => m.id === mask)?.id ?? look.mask;
  look.tone = TONES.find((t) => t.id === tone)?.id ?? look.tone;
  LEVELS.forEach(({ id, max }, i) => {
    const level = Number.parseInt(said[3 + i] ?? '', 10);
    if (level >= 0 && level <= max) look[id] = level;
  });
  EFFECTS.forEach(({ id }, i) => {
    const on = said[3 + LEVELS.length + i];
    if (on === '0' || on === '1') look[id] = on === '1';
  });
  return look;
}

export function saveLook(look: Look) {
  const levels = LEVELS.map(({ id }) => look[id]);
  const effects = EFFECTS.map(({ id }) => (look[id] ? 1 : 0));
  writeCookie(COOKIE, [look.quality ?? 'unasked', look.mask, look.tone, ...levels, ...effects].join('_'));
}
