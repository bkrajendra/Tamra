import type { WantedSkills } from './skillList';

// The shapes in crates/tamra/src/agent, and what a page can ask of it.

import type { Point, Project } from './api';

/** A program that can be talked to, such as Claude Code or Codex. */
export interface Provider {
  id: string;
  name: string;
  /** Where its makers tell how to install it. */
  home: string;
  /** The command that signs in, for people who type it themselves. */
  signIn: string;
  state: 'missing' | 'signedOut' | 'ready' | 'unknown';
  version: string | null;
  /** The kind, not whose it is. */
  account: string | null;
  /** Where it is on this computer. */
  program: string | null;
  /** The last error since Tamra started. */
  problem: string | null;
}

/** Read only, ask before each change, or change the design alone once Tamra has kept it as it was. */
export type Access = 'look' | 'ask' | 'edit';

export type AgentState = 'starting' | 'ready' | 'working' | 'waiting' | 'ended';

/** The conversation whose program runs. */
export interface AgentStatus {
  conversation: string;
  state: AgentState;
  /** The files with changes that are lost when the program ends. */
  unsaved: string[];
}

export interface Conversation {
  id: string;
  provider: string;
  title: string;
  access: Access;
  /** `null` for the provider's usual one. */
  model: string | null;
  /** In milliseconds since 1970. */
  used: number;
}

/** A model that can be chosen. */
export interface Model {
  id: string;
  name: string;
  about: string;
}

/** The tokens of one model in one turn. */
export interface Spent {
  model: string;
  input: number;
  cacheRead: number;
  cacheWritten: number;
  output: number;
  costUsd: number | null;
  /** The most tokens that it can read at once. */
  window: number | null;
}

export interface Usage {
  calls: number;
  ms: number | null;
  /** The tokens that the last call read. */
  context: number | null;
  models: Spent[];
}

export interface Tool {
  kind: 'read' | 'write' | 'shell' | 'other' | { mcp: string };
  name: string;
  files: string[];
  input: unknown;
}

/** A change to the design that was described and not made yet. */
export interface Plan {
  /** The tool that made it. */
  tool: string;
  /** As that tool describes it. */
  result: unknown;
  /** Long lists or texts were shortened. */
  cut: boolean;
}

/** Why a skill was suggested, and what that is about. */
type Because =
  | { why: 'attached' | 'project' }
  /** A stage, a word of the message, or the id of another skill. */
  | { why: 'stage' | 'word' | 'neededBy'; what: string };

export type OfferedSkill = Because & {
  id: string;
  /** What the assistant reads. */
  file: string;
  digest: string;
  version: string | null;
};

export interface LeftOutSkill {
  id: string;
  why: 'missing' | 'off' | 'waiting' | 'invalid' | 'noCopy' | 'offHere' | 'contradicts' | 'tooMuch';
  what?: string;
}

export interface Skills {
  /** Exactly what the assistant got. */
  text: string;
  offered: OfferedSkill[];
  leftOut: LeftOutSkill[];
}

/** A limit of the user's plan, as the provider told it last. */
export interface Limit {
  name: string;
  /** In percent, if the provider tells. */
  used: number | null;
  /** In seconds since 1970. */
  resetsAt: number | null;
  /** Nothing more is answered until then. */
  reached: boolean;
}

export type AgentEvent =
  | { type: 'started'; data: { native: string; model: string | null; account: string | null } }
  | { type: 'prompt'; data: { id: string; text: string } }
  | { type: 'skills'; data: Skills }
  | { type: 'text'; data: { message: string; text: string } }
  | { type: 'tool-started'; data: { call: string; tool: Tool } }
  | { type: 'tool-finished'; data: { call: string; ok: boolean; output: string } }
  | { type: 'approval-wanted'; data: { request: string; tool: Tool; plan?: Plan; noWayBack?: string } }
  | { type: 'approval-withdrawn'; data: { request: string } }
  | { type: 'approval-settled'; data: { request: string; allowed: boolean; by: 'user' | 'timeout' } }
  /** The program made the conversation shorter by itself. */
  | { type: 'compacted' }
  | { type: 'usage'; data: Usage }
  | { type: 'limits'; data: Limit[] }
  | { type: 'went-back'; data: { turns: number; again: boolean } }
  | { type: 'changed'; data: { entry: number; files: string[]; gaps: string[] } }
  | { type: 'turn-finished'; data: { result: 'done' | 'interrupted' | 'failed'; reason: string | null } }
  | { type: 'notice'; data: { text: string } }
  | { type: 'findings'; data: Found }
  | { type: 'judged'; data: { finding: number; reason: string | null } }
  | { type: 'ended'; data: { reason: string | null } };

/** What a finding is about. */
export type ReviewPlace = { part: string; pin: string } | { part: string } | { net: string };

/** What a second assistant says about the design. It may be wrong. */
export interface ReviewFinding {
  severity: 'must' | 'should' | 'could';
  title: string;
  detail: string;
  places: ReviewPlace[];
  /** Without it, the finding is only suspected. */
  evidence: string | null;
  check: string | null;
}

export interface Found {
  findings: ReviewFinding[];
  /** What the reviewer did not look at. */
  notChecked: string[];
  /** What named nothing that is in the design. */
  dropped: string[];
}

/** One thing in the conversation as it is shown. */
export type Item =
  | { kind: 'prompt'; key: string; text: string; time: number }
  /** `read` has the files of those that the assistant opened since. */
  | ({ kind: 'skills'; key: string; read: string[] } & Skills)
  | { kind: 'text'; key: string; text: string }
  | { kind: 'tool'; key: string; tool: Tool; ok: boolean | null; output: string }
  | {
      kind: 'approval';
      key: string;
      tool: Tool;
      plan?: Plan;
      /** Why the project cannot go back to before this turn. */
      noWayBack?: string;
      state: 'waiting' | 'allowed' | 'denied' | 'expired' | 'withdrawn';
    }
  | { kind: 'changed'; key: string; entry: number; files: string[]; gaps: string[] }
  /** The user undid turns, or brought them back. */
  | { kind: 'went'; key: string; turns: number; again: boolean }
  | { kind: 'note'; key: string; text: string; bad: boolean };

export interface Talk {
  items: Item[];
  /** What each turn took, as far as the provider told. */
  turns: (Usage & { time: number })[];
  /** From the last program that said so. */
  model: string | null;
  account: string | null;
  /** Of the user's plan. */
  limits: Limit[];
  /** The limit that the last turn ended at. */
  endedAt: Limit | null;
  /** Of a review. */
  found: Found | null;
  /** Why findings are no problem, by their place in the list. */
  judged: Record<number, string>;
}

export const NOTHING_SAID: Talk = { items: [], turns: [], model: null, account: null, limits: [], endedAt: null, found: null, judged: {} };

const change = (items: Item[], key: string, next: (item: Item) => Item) =>
  items.map((item) => (item.key === key ? next(item) : item));

/** As programs write the same path differently on Windows. */
const plain = (path: string) => path.replaceAll('\\', '/').toLowerCase();

/** Notes which skills were opened. Nothing tells whether the assistant went by them. */
const withRead = (items: Item[], { kind, files }: Tool) =>
  kind !== 'read'
    ? items
    : items.map((item) => {
        if (item.kind !== 'skills') return item;
        const opened = item.offered.filter((s) => !item.read.includes(s.file) && files.some((f) => plain(f) === plain(s.file)));
        return opened.length === 0 ? item : { ...item, read: [...item.read, ...opened.map((s) => s.file)] };
      });

/** The conversation after one more event. */
export function after(talk: Talk, sequence: number, time: number, event: AgentEvent): Talk {
  const { items } = talk;
  const add = (item: Item): Talk => ({ ...talk, items: [...items, item] });
  const note = (text: string, bad = false) => add({ kind: 'note', key: `n${sequence}`, text, bad });
  switch (event.type) {
    case 'started':
      return { ...talk, model: event.data.model, account: event.data.account };
    case 'prompt':
      return { ...add({ kind: 'prompt', key: `p${sequence}`, text: event.data.text, time }), endedAt: null };
    case 'skills':
      return add({ kind: 'skills', key: `s${sequence}`, read: [], ...event.data });
    case 'text': {
      const last = items.at(-1);
      const key = `m${event.data.message}`;
      if (last?.kind === 'text' && last.key.startsWith(`${key}/`)) {
        return { ...talk, items: [...items.slice(0, -1), { ...last, text: last.text + event.data.text }] };
      }
      return add({ kind: 'text', key: `${key}/${sequence}`, text: event.data.text });
    }
    case 'tool-started':
      return add({ kind: 'tool', key: `c${event.data.call}`, tool: event.data.tool, ok: null, output: '' });
    case 'tool-finished': {
      const { call, ok, output } = event.data;
      const used = items.findLast((i) => i.key === `c${call}`);
      const next = change(items, `c${call}`, (i) => (i.kind === 'tool' ? { ...i, ok, output } : i));
      return { ...talk, items: ok && used?.kind === 'tool' ? withRead(next, used.tool) : next };
    }
    case 'approval-wanted': {
      const { request, tool, plan, noWayBack } = event.data;
      return add({ kind: 'approval', key: `r${request}`, tool, plan, noWayBack, state: 'waiting' });
    }
    case 'approval-withdrawn':
    case 'approval-settled': {
      const state =
        event.type === 'approval-withdrawn'
          ? 'withdrawn'
          : event.data.allowed
            ? 'allowed'
            : event.data.by === 'timeout'
              ? 'expired'
              : 'denied';
      return { ...talk, items: change(items, `r${event.data.request}`, (i) => (i.kind === 'approval' ? { ...i, state } : i)) };
    }
    case 'compacted':
      return note('The assistant made this conversation shorter for itself, because it had become long.');
    case 'usage':
      return { ...talk, turns: [...talk.turns, { ...event.data, time }] };
    case 'limits': {
      const told = new Set(event.data.map((l) => l.name));
      return { ...talk, limits: [...talk.limits.filter((l) => !told.has(l.name)), ...event.data] };
    }
    case 'turn-finished':
      if (event.data.result === 'done') return talk;
      if (event.data.result === 'interrupted') return note('Stopped.');
      return { ...note(event.data.reason ?? 'This did not work.', true), endedAt: talk.limits.find((l) => l.reached) ?? null };
    case 'went-back':
      return add({ kind: 'went', key: `w${sequence}`, ...event.data });
    case 'notice':
      return note(event.data.text);
    case 'findings':
      return { ...talk, found: event.data, judged: {} };
    case 'judged': {
      const { [event.data.finding]: _, ...judged } = talk.judged;
      const { finding, reason } = event.data;
      return { ...talk, judged: reason === null ? judged : { ...judged, [finding]: reason } };
    }
    case 'changed':
      return add({ kind: 'changed', key: `h${sequence}`, ...event.data });
    case 'ended':
      return talk;
  }
}

/** Why Tamra refused something. */
export class Refused extends Error {
  constructor(
    readonly code: string,
    message: string,
  ) {
    super(message);
  }
}

type Method = 'GET' | 'POST' | 'PUT' | 'PATCH' | 'DELETE';
const ask = <T,>(method: Method, what: string, body?: unknown) => request<T>(method, `agent/${what}`, body);

/** Asks for something below `/api/v1`, and tells why it was refused. */
export async function request<T>(method: Method, what: string, body?: unknown): Promise<T> {
  const response = await fetch(`/api/v1/${what}`, {
    method,
    headers: body === undefined ? {} : { 'content-type': 'application/json' },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const text = await response.text();
  if (response.ok) return (text ? JSON.parse(text) : undefined) as T;
  let refusal: { code?: string; error?: string } = {};
  try {
    refusal = JSON.parse(text) as typeof refusal;
  } catch {
    // It has no words for it.
  }
  throw new Refused(refusal.code ?? '', refusal.error ?? `the server answered ${response.status}`);
}

const at = (id: string) => `conversations/${encodeURIComponent(id)}`;

export const readProviders = () => ask<Provider[]>('GET', 'providers');
/** Opens a terminal window on the user's machine. */
export const signIn = (provider: string) => ask<void>('POST', `providers/${encodeURIComponent(provider)}/sign-in`);
export const readConversations = () => ask<Conversation[]>('GET', 'conversations');
/** Starts the provider's program for a moment. */
export const readModels = (provider: string) => ask<Model[]>('GET', `providers/${encodeURIComponent(provider)}/models`);
export const startConversation = (provider: string, access: Access, model: string | null) =>
  ask<Conversation>('POST', 'conversations', { provider, access, model });
/** Also while it runs. */
export const changeConversation = (id: string, change: { access?: Access; model?: string }) =>
  ask<Conversation>('PATCH', at(id), change);
/** With `discard` also when that loses changes. */
export const deleteConversation = (id: string, discard = false) => ask<void>('DELETE', `${at(id)}?discard=${discard}`);
/**
 * `prompt` is the page's own id for it, so that nothing is asked twice. `discard` lets another
 * conversation lose changes, and `anyway` goes on without skills that cannot be had.
 */
export const sendPrompt = (id: string, prompt: string, text: string, skills: WantedSkills, discard = false, anyway = false) =>
  ask<void>('POST', `${at(id)}/prompts?discard=${discard}`, { id: prompt, text, skills, anyway });
export const interrupt = (id: string) => ask<void>('POST', `${at(id)}/interrupt`);
export const answerApproval = (id: string, request: string, allow: boolean, reason?: string) =>
  ask<void>('POST', `${at(id)}/approvals/${encodeURIComponent(request)}`, { allow, reason });
/** A conversation in which an assistant read a copy of the design. */
export interface Review extends Omit<Conversation, 'access'> {
  /** In milliseconds since 1970. */
  created: number;
  /** The design is not what was reviewed any more. */
  outdated: boolean;
}

export const readReviews = () => ask<Review[]>('GET', 'reviews');
export const startReview = (provider: string, model: string | null) => ask<Review>('POST', 'reviews', { provider, model });
/** Without a reason the finding counts again. */
export const judge = (id: string, finding: number, reason: string | null) =>
  ask<void>('PUT', `reviews/${encodeURIComponent(id)}/findings/${finding}`, { reason });

/** What the project held before and after a turn. */
export interface Kept {
  id: number;
  at: number;
  conversation: string;
  files: string[];
  /** It was not undone. */
  active: boolean;
  /** Not empty if it is an undo itself. Going back to before it is "redo". */
  takesBack: number[];
}

export interface Past {
  /** The oldest first. */
  entries: Kept[];
  bytes: number;
}

export const readHistory = () => ask<Past>('GET', 'history');
export const clearHistory = () => ask<void>('DELETE', 'history');
/** `discard` loses what the assistant has not saved, `anyway` undoes what others changed since. */
export const goBack = (entry: number, agreed: { discard?: boolean; anyway?: boolean }) =>
  ask<void>('POST', `history/${entry}/back`, agreed);
export interface Connections {
  added: { name: string; pins: string[] }[];
  removed: { name: string; pins: string[] }[];
  renamed: { before: string; after: string }[];
  /** `null` is no connection. */
  pins: { part: string; reference: string; number: string; name: string; before: string | null; after: string | null; place: Place }[];
}

/** On a sheet, or on the board where there is none. */
export interface Place {
  sheet: string | null;
  layer: string | null;
  atMm: Point;
}

export interface Property {
  property: string;
  before: string | null;
  after: string | null;
}

export interface PartChange {
  id: string;
  reference: string;
  value: string;
  place: Place;
  what: 'added' | 'removed' | 'changed';
  changes?: Property[];
}

export interface CopperChange {
  net: string;
  tracksAdded: number;
  tracksRemoved: number;
  viasAdded: number;
  viasRemoved: number;
  lengthBeforeMm: number;
  lengthAfterMm: number;
  areaBeforeMm2: number;
  areaAfterMm2: number;
}

/** What a turn changed. */
export interface Changes {
  /** `null` if it is the same, or could not be read. */
  schematic: {
    /** `null` if they are not known. */
    connections: Connections | null;
    parts: PartChange[];
    sheetsAdded: string[];
    sheetsRemoved: string[];
    drawing: { sheet: string; symbols: string[]; wires: number; labels: number; page: Property[] }[];
  } | null;
  board: {
    connections: Connections;
    parts: PartChange[];
    moved: { id: string; reference: string; distanceMm: number; turnedDeg: number; side: string | null; place: Place }[];
    board: Property[];
    copper: CopperChange[];
  } | null;
  settings: Property[];
  /** The names of the sheets, by their ids. */
  sheets: Record<string, string>;
  problems: string[];
}

/** The project before and after a turn. `null` if there was no design. */
export interface Drawings {
  before: Project | null;
  after: Project | null;
}

/** `of` is where the two states are kept, such as `agent/history/5`. */
export const readChanges = (of: string) => request<Changes>('GET', `${of}/changes`);
/** Takes until KiCad has drawn both. */
export const readDrawings = (of: string) => request<Drawings>('GET', `${of}/drawings`);
export const pastAsset = (of: string, asset: string) => `/api/v1/${of}/assets/${asset}`;
/** What the user sent to a fab, newest first. */
export interface Order {
  id: number;
  /** In milliseconds since 1970. */
  at: number;
  name: string;
  /** The manufacturing files, below the project's folder. */
  files: string[];
}

export const readOrders = () => request<Order[]>('GET', 'orders');
/** Keeps the manufacturing files and the design as they are now. */
export const addOrder = (name: string) => request<void>('POST', 'orders', { name });
export const forgetOrder = (id: number) => request<void>('DELETE', `orders/${id}`);
export const orderFile = (id: number, file: string) => `/api/v1/orders/${id}/file?path=${encodeURIComponent(file)}`;

export const eventsUrl = (id: string, sequence: number) => `/api/v1/agent/${at(id)}/events?after=${sequence}`;
