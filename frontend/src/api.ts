import type { AgentStatus } from './agent';

// The shapes in crates/tamra-core/src/model.rs.

export type Status =
  | { state: 'absent' }
  | { state: 'rendering' }
  | { state: 'ready'; exportMs: number }
  | { state: 'failed'; message: string };

/** How the drawings compare with the newest state known. */
export type Update = { state: 'current' } | { state: 'updating' } | { state: 'stale'; message: string };

export interface Section<T> {
  status: Status;
  items: T[];
  update: Update;
  /** The drawings show changes that are not in the project's files. */
  unsaved: boolean;
  snapshot: string | null;
  /** Where to read what the document holds. */
  details: string | null;
  /** How many parts it has. */
  parts: number;
  check: Check;
}

/** KiCad's ERC or DRC. Nothing is known until one has run. */
export type Check =
  | { state: 'notRun' }
  | { state: 'running' }
  | { state: 'done'; findings: string; errors: number; warnings: number; excluded: number; current: boolean }
  | { state: 'failed'; message: string };

export interface Finding {
  severity: 'error' | 'warning' | 'excluded';
  rule: string;
  message: string;
  /** The sheet's id, for a schematic. */
  sheet: string | null;
  items: { text: string; atMm: Point | null }[];
}

/** The area a drawing covers: left, top, width and height in the millimetres of the document. */
export type ViewBox = [number, number, number, number];

export interface Sheet {
  id: string;
  name: string;
  path: string;
  file: string;
  page: string;
  depth: number;
  asset: string | null;
  /** The same drawing with the page's frame and title block. */
  framed?: string | null;
  viewBox: ViewBox | null;
}

export interface Layer {
  id: string;
  name: string;
  copper: boolean;
  asset: string | null;
  /** The colour KiCad draws it in. */
  color: string | null;
  viewBox: ViewBox | null;
}

/** What Tamra has open. */
export interface Host {
  version: string;
  /** The commit it was built from. */
  build: string | null;
  tools: Tools;
  settings: Settings;
  update: NewVersion;
  /** The conversation whose agent runs. */
  agent: AgentStatus | null;
  /** The review that runs beside it. */
  review: AgentStatus | null;
  /** `id` is another one each time a project is opened. */
  open: { id: number; path: string; project: Project; flow: Flow } | null;
}

/** How far the project is on its way from a brief to manufacturing files. */
export interface Flow {
  stages: Stage[];
  /** What KiCad lacks for the whole way. */
  missing: string | null;
}

export interface Stage {
  id: Paper | 'schematic' | 'board' | 'review' | 'files';
  state: 'open' | 'waiting' | 'running' | 'bad' | 'outdated' | 'done';
  why: string;
  /** Whether the project says how to test the first board. Only for files that belong to the design. */
  sheet?: 'missing' | 'older' | 'there';
  /** The fab of the board, and whether DRC goes by its limits. */
  fab?: {
    name: string;
    old: boolean;
    /** DRC found no errors, under the rules as they are. */
    passed: boolean;
    looser: string[];
    unchecked: string[];
    open: string[];
    /** Has the assistant set the rules. */
    ask: string | null;
  };
}

/** A text that the user approves. */
export type Paper = 'brief' | 'parts';

export interface PaperText {
  text: string;
  /** Names exactly this text. */
  hash: string;
}

/** What the user chose. */
export interface Settings {
  /** The setup was finished or skipped. */
  setupDone: boolean;
  /** The kicad-cli to use before any that is found. */
  kicadCli: string | null;
  /** Look for a new version at each start. */
  checkUpdates: boolean;
  /** Offer the chat beside an open project. */
  chat: boolean;
}

/** Tamra's own updates. */
export type NewVersion =
  | { state: 'off' | 'unknown' | 'checking' | 'newest' }
  | { state: 'available' | 'updated'; version: string }
  | { state: 'working'; version: string; step: string }
  | { state: 'failed'; message: string };

/** An AI assistant that an installer can set up. */
export type Client = 'claudeCode' | 'claudeDesktop';

/** The programs that Tamra works with. */
export interface Tools {
  checking: boolean;
  kicad: Found;
  kicadAi: Found;
  freerouting: Found;
  pcbparts: Found;
  /** Which assistants are on this computer. */
  assistants: Record<Client, boolean>;
  /** Whether kicad-ai-mcp reports its changes to Tamra. */
  live: boolean;
  /** The last installation since Tamra started. */
  install: {
    tool: 'kicadAi' | 'freerouting' | 'pcbparts';
    state: 'running' | 'done' | 'failed';
    message?: string;
    log: string[];
  } | null;
}

export type Found =
  | { state: 'searching' }
  | { state: 'missing'; message: string | null }
  | { state: 'ready'; version: string | null; path: string | null; partial: boolean };

/** A folder to choose a project in. */
export interface Folder {
  path: string;
  parent: string | null;
  places: Entry[];
  folders: Entry[];
  projects: Entry[];
}

export interface Entry {
  name: string;
  path: string;
}

export interface Project {
  name: string;
  exporter:
    | { state: 'searching' }
    | { state: 'available'; name: string; version: string }
    | { state: 'missing'; message: string };
  schematic: Section<Sheet>;
  board: Section<Layer>;
  /** The board in 3D. It is only made when asked for. */
  scene: {
    making: boolean;
    shown: { asset: string; current: boolean; exportMs: number; missingModels: string[] } | null;
    failed: { message: string; current: boolean } | null;
  };
  live: { connection: 'none' | 'connected' | 'lost'; activity: Activity[] };
}

/** Something a connected design tool did. */
export interface Activity {
  id: number;
  document: 'schematic' | 'board';
  tool: string;
  summary: string;
  status: 'verified' | 'applied' | 'failed';
  objects: string[];
  at: string;
  kept: 'unsaved' | 'saved' | 'discarded';
}

// The shapes in crates/tamra-core/src/details.rs.

/** Millimetres as KiCad counts them, y down. */
export type Point = [number, number];

/** Points into the document's `nets`. */
type NetIndex = number | null;

export interface Pin {
  number: string;
  name: string;
  net: NetIndex;
  atMm: Point;
  /** Only for a footprint's. */
  pad: { sizeMm: Point; rotationDeg: number; cornerMm: number; layers: string[] } | null;
}

export interface Part {
  id: string;
  reference: string;
  value: string;
  unit: number | null;
  library: string;
  layer: string | null;
  atMm: Point;
  rotationDeg: number;
  notFitted: boolean;
  fields: Record<string, string>;
  /** The symbols it stands for: a symbol's own first, then the part's other units. */
  links: string[];
  outline: Point[];
  pins: Pin[];
}

export interface SheetDetails {
  paper: string;
  title: string;
  date: string;
  revision: string;
  company: string;
  comments: string[];
  parts: Part[];
  wires: { net: NetIndex; ends: [Point, Point] }[];
  labels: { net: NetIndex; text: string; atMm: Point }[];
}

export interface SchematicDetails {
  nets: string[];
  sheets: Record<string, SheetDetails>;
}

export interface Track {
  net: NetIndex;
  layer: string;
  widthMm: number;
  /** Start and end, with a point between them for an arc. */
  points: Point[];
}

export interface BoardDetails {
  sizeMm: [number, number] | null;
  thicknessMm: number | null;
  copperLayers: number;
  /** From the front to the back. Empty where the board file names no layers. */
  stackup: { name: string; copper: boolean; thicknessMm: number }[];
  finish: string | null;
  nets: string[];
  tracks: Track[];
  vias: { net: NetIndex; layers: string[]; atMm: Point; diameterMm: number }[];
  zones: number;
  fills: { net: NetIndex; layer: string; points: Point[] }[];
  parts: Part[];
}

/** Where to read a drawing or the like of the open project. The sample board names files of the page. */
const sourceOf = (kind: 'details' | 'assets' | 'scene', id: string) =>
  id.startsWith('/') ? id : `/api/v1/${kind}/${encodeURIComponent(id)}`;

export async function readDetails<T>(id: string): Promise<T> {
  const response = await fetch(sourceOf('details', id));
  if (!response.ok) throw new Error(`the server answered ${response.status}`);
  return (await response.json()) as T;
}

/** Opens another project in place of this one. Fails with the reason, in words. */
export const openProject = (path: string, stop = false) => send(stopping('open', stop), { path });

/** Makes a project in a folder of its own in `folder`, and opens it. Gives the path of its file. */
export async function makeProject(
  name: string,
  folder: string,
  wishes: string | null,
  page: WantedPages | null,
  fab: string | null,
  stop = false,
): Promise<string> {
  const response = await post(stopping('projects', stop), { name, folder, wishes, page, fab });
  return ((await response.json()) as { path: string }).path;
}

// The shapes in crates/tamra-kicad/src/pages.rs.

export interface PageSize {
  /** As KiCad names it, or `User` for one with a width and height. */
  size: string;
  portrait: boolean;
  widthMm: number | null;
  heightMm: number | null;
}

/** The page and title block of a sheet, or what the project's sheets share. */
export interface PageSettings {
  paper: PageSize;
  title: string;
  date: string;
  revision: string;
  company: string;
  /** Always nine. The first is comment 1. */
  comments: string[];
}

export interface WantedPages {
  settings: PageSettings;
  template: string;
}

export interface SheetPage {
  settings: PageSettings;
  /** The fields that it has for itself. */
  own: string[];
  /** It should have the project's settings and does not. */
  behind: boolean;
}

export interface Pages {
  project: PageSettings;
  template: string;
  otherTemplate: string | null;
  /** By sheet file. */
  sheets: Record<string, SheetPage>;
}

export async function readPages(): Promise<Pages> {
  const response = await fetch('/api/v1/pages');
  if (!response.ok) throw new Error(await reason(response));
  return (await response.json()) as Pages;
}

/** Changes the project's settings, and every sheet's that has none of its own. */
export const savePages = (wanted: WantedPages) => send('pages', wanted);

/** Changes one sheet file. What is not `own` becomes the project's. */
export const saveSheetPage = (file: string, settings: PageSettings, own: string[]) =>
  send('pages/sheet', { file, settings, own });

// The shapes in crates/tamra-core/src/fab.rs, as they are in the files.

export interface FabProfile {
  id: string;
  fab: string;
  service: string;
  checked: string;
  layers: number;
  limits: Record<string, { min: number; advised?: number; source: string; worked_out?: string; note?: string }>;
  board_size?: { min?: [number, number]; max: [number, number]; note?: string };
  board_thickness?: { offered?: number[]; min?: number; max?: number; note?: string };
  open?: { what: string; why: string }[];
  /** Checked so long ago that the fab may have changed its limits. */
  old: boolean;
}

export interface Fabs {
  profiles: FabProfile[];
  /** Files of the user that are no profile, and why. */
  problems: string[];
  folder: string | null;
}

export const readFabs = () => read<Fabs>('fabs');

/** The profile that the open project keeps. */
export const readFab = () => read<FabProfile | null>('fab');

/** Gives the open project the profile of this id, or none. */
export const saveFab = (id: string | null) => send('fab', { id });

async function read<T>(what: string): Promise<T> {
  const response = await fetch(`/api/v1/${what}`);
  if (!response.ok) throw new Error(await reason(response));
  return (await response.json()) as T;
}

/** `stop` also ends the turn of an agent, without which Tamra refuses. */
const stopping = (what: string, stop: boolean) => (stop ? `${what}?stop=true` : what);

/** What is left out stays as it is. An empty `kicadCli` stands for none. */
export const changeSettings = (change: Partial<{ setupDone: boolean; kicadCli: string; checkUpdates: boolean; chat: boolean }>) =>
  send('settings', change);

/** Starts an installation. How it goes comes with the tools. */
export const installTool = (
  wanted: { tool: 'kicadAi'; clients: Client[] } | { tool: 'freerouting' | 'pcbparts' },
) => send('tools/install', wanted);

/** Whether kicad-ai-mcp reports its changes to Tamra. */
export const setLive = (on: boolean) => send('tools/live', { on });

/** Puts the newest version in the place of this one, which then starts again. */
export const startUpdate = () => send('update', {});

export const lookForUpdate = () => start('update/check');

/** Looks for the tools again. */
export const checkTools = () => start('tools/check');

async function send(what: string, body: unknown): Promise<void> {
  await post(what, body);
}

/** Fails with the reason, in words. */
async function post(what: string, body: unknown): Promise<Response> {
  const response = await fetch(`/api/v1/${what}`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify(body),
  });
  if (!response.ok) throw new Error(await reason(response));
  return response;
}

/** A board to look at without KiCad. */
export async function readSample(): Promise<Project> {
  return JSON.parse(await readText('/sample/project.json')) as Project;
}

export const closeProject = (stop = false) => fetch(`/api/v1/${stopping('close', stop)}`, { method: 'POST' });

/** The files of the projects opened last, the newest first. */
export async function readRecent(): Promise<string[]> {
  const response = await fetch('/api/v1/recent');
  return response.ok ? ((await response.json()) as string[]) : [];
}

/** Without a path, the user's own folder. */
export async function readFolder(path: string | null): Promise<Folder> {
  const response = await fetch(`/api/v1/folders${path === null ? '' : `?path=${encodeURIComponent(path)}`}`);
  if (!response.ok) throw new Error(await reason(response));
  return (await response.json()) as Folder;
}

async function reason(response: Response): Promise<string> {
  const { error } = (await response.json().catch(() => ({}))) as { error?: string };
  return error ?? `the server answered ${response.status}`;
}

/** Ends the program. */
export const quit = async (stop = false) => {
  const response = await fetch(`/api/v1/${stopping('quit', stop)}`, { method: 'POST' });
  if (!response.ok) throw new Error(await reason(response));
};

/** Asks for KiCad's check of a document. How it goes comes with the project. */
export const runCheck = (document: 'schematic' | 'board') => start(`checks/${document}`);

export async function readPaper(paper: Paper): Promise<PaperText> {
  const response = await fetch(`/api/v1/flow/${paper}`);
  if (!response.ok) throw new Error(await reason(response));
  return (await response.json()) as PaperText;
}

/** Approves the text of this hash. Without one, takes the approval back. */
export const approvePaper = (paper: Paper, hash: string | null) => send(`flow/${paper}`, { hash });

/** Asks for the board in 3D. How it goes comes with the project. */
export const makeScene = () => start('scene');

async function start(work: string): Promise<void> {
  const response = await fetch(`/api/v1/${work}`, { method: 'POST' });
  // 409: it is running already.
  if (!response.ok && response.status !== 409) throw new Error(`the server answered ${response.status}`);
}

/** A file that comes with the page. */
export async function readText(path: string): Promise<string> {
  const response = await fetch(path);
  if (!response.ok) throw new Error(`the server answered ${response.status}`);
  return response.text();
}

/** Whether this browser may use Tamra: false when the address was opened without its key. */
export async function isSignedIn(): Promise<boolean> {
  const response = await fetch('/api/v1/recent');
  return response.status !== 401;
}

export const sceneUrl = (id: string) => sourceOf('scene', id);

export const assetUrl = (id: string) => sourceOf('assets', id);
