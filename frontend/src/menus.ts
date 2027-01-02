import type { RefObject } from 'react';
import type { Projects } from './App';
import { ZOOM_IN, ZOOM_OUT, type Controls } from './controls';
import type { MenuItem } from './Menu';
import { placeOf } from './paths';
import { changeAppearance, THEMES, type Appearance } from './theme';
import { VIEWS, type View } from './Workspace';

const COMMAND = /Mac|iPhone|iPad/.test(navigator.userAgent) ? '⌘' : 'Ctrl+';
export const shortcut = (key: string) => COMMAND + key;

export const HOME = 'https://github.com/bkrajendra/Tamra';
const visit = (address: string) => () => void window.open(address, '_blank', 'noopener,noreferrer');

/** Opening, reopening and closing a project. */
export function projectItems(projects: Projects, path: string): MenuItem[] {
  const others = projects.recent.filter((p) => p !== path).slice(0, 6);
  return [
    { label: 'New project…', run: projects.make },
    { label: 'Open project…', shortcut: shortcut('O'), run: projects.choose },
    ...(others.length > 0 ? ['-' as const, { heading: 'Recent' }] : []),
    ...others.map((p) => ({ label: placeOf(p).name, title: p, run: () => projects.open(p) })),
    '-',
    { label: 'Close project', run: projects.close },
  ];
}

interface Part {
  shown: boolean;
  set: (shown: boolean) => void;
}

interface Means {
  projects: Projects;
  path: string;
  view: View;
  onView: (view: View) => void;
  controls: RefObject<Controls | null>;
  /** Whether there is a drawing to zoom. */
  onScreen: boolean;
  left: Part & { name: string };
  right: Part;
  tools: Part;
  grid: Part;
  /** The frame and title block of the sheets. */
  frame: Part;
  /** Missing where the project cannot be changed. */
  onProjectSettings: (() => void) | null;
  /** Whether the view goes along with the assistant, where there is a chat. */
  follow: Part | null;
  fullScreen: () => void;
  theme: Appearance['theme'];
  /** For each document, whether its check can be run now. */
  checks: { schematic: boolean; board: boolean; run: (document: 'schematic' | 'board') => void; show: () => void; review: (() => void) | null };
  findPart: () => void;
  clear: (() => void) | null;
  onHelp: () => void;
  onAbout: () => void;
}

const toggle = (label: string, { shown, set }: Part, more = {}) => ({
  label,
  checked: shown,
  run: () => set(!shown),
  ...more,
});

export function menusOf(m: Means): { label: string; items: MenuItem[] }[] {
  const zoom = (label: string, shortcut: string, run: () => void) => ({ label, shortcut, disabled: !m.onScreen, run });
  return [
    {
      label: 'File',
      items: [...projectItems(m.projects, m.path), '-', ...(m.onProjectSettings ? [{ label: 'Project settings…', run: m.onProjectSettings }] : []), { label: 'Settings', run: m.projects.settings }, { label: 'Quit Tamra', run: m.projects.quit }],
    },
    {
      label: 'View',
      items: [
        ...VIEWS.map(({ id, label }, i) => ({
          label,
          shortcut: String(i + 1),
          checked: m.view === id,
          run: () => m.onView(id),
        })),
        '-',
        zoom('Zoom in', '+', () => m.controls.current?.zoom(ZOOM_IN)),
        zoom('Zoom out', '-', () => m.controls.current?.zoom(ZOOM_OUT)),
        zoom('Fit', 'F', () => m.controls.current?.fit()),
        zoom('Full screen', '', m.fullScreen),
        '-',
        toggle(`${m.left.name} panel`, m.left, { shortcut: shortcut('B') }),
        toggle('Side panel', m.right),
        toggle('Floating tools', m.tools),
        toggle('Grid', m.grid, { disabled: m.view !== 'schematic' }),
        toggle('Page frame', m.frame, { disabled: m.view !== 'schematic' }),
        ...(m.follow ? [toggle('Follow the assistant', m.follow)] : []),
        '-',
        { heading: 'Theme' },
        ...THEMES.map(({ id, label }) => ({ label, checked: m.theme === id, run: () => changeAppearance({ theme: id }) })),
      ],
    },
    {
      label: 'Inspect',
      items: [
        { label: 'Find a part', shortcut: shortcut('K'), run: m.findPart },
        { label: 'Clear selection', shortcut: 'Esc', disabled: !m.clear, run: () => m.clear?.() },
        '-',
        { label: 'Run electrical rules check (ERC)', disabled: !m.checks.schematic, run: () => m.checks.run('schematic') },
        { label: 'Run design rules check (DRC)', disabled: !m.checks.board, run: () => m.checks.run('board') },
        { label: 'Review by a second assistant…', disabled: !m.checks.review, run: () => m.checks.review?.() },
        { label: 'Show findings', run: m.checks.show },
      ],
    },
    {
      label: 'Help',
      items: [
        { label: 'Keyboard shortcuts', run: m.onHelp },
        { label: 'Guide', run: visit(`${HOME}/blob/main/docs/guide.md`) },
        { label: 'Report a problem', run: visit(`${HOME}/issues`) },
        '-',
        { label: 'About Tamra', run: m.onAbout },
      ],
    },
  ];
}
