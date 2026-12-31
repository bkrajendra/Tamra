import type { OfferedSkill, Skills } from './agent';
import type { Stage } from './api';

// The shapes in crates/tamra/src/skills/api.rs.

export interface Skill {
  /** Where it comes from and its name, such as `tamra/stage-board`. */
  id: string;
  state: 'active' | 'off' | 'waiting' | 'invalid';
  /** Why it is in this state, where that needs a word. */
  reasons: string[];
  /** What its author should know. */
  warnings: string[];
  description: string | null;
  version: string | null;
  license: string | null;
  digest: string | null;
  /** `null` for one of Tamra's. */
  folder: string | null;
}

export interface SkillList {
  skills: Skill[];
  notices: string[];
  /** What the open project asks for. */
  wants: string[];
  /** Tamra suggests skills by itself. */
  suggest: boolean;
  /** More folders to look in. */
  folders: string[];
}

export interface SkillText {
  file: string;
  text: string;
}

/** What the user chose for one message. */
export interface WantedSkills {
  /** The one that is open above the chat. */
  stage: Stage['id'] | null;
  attached: string[];
  /** Suggestions that were taken off. */
  without: string[];
}

export interface Preview {
  stage: string | null;
  /** `null` if there is nothing new for the assistant. */
  attached: Skills | null;
  /** The ids of all that fit, new or not. */
  offered: OfferedSkill['id'][];
}

export const sourceOf = (id: string) => id.slice(0, id.indexOf('/'));
export const nameOfSkill = (id: string) => id.slice(id.indexOf('/') + 1);

async function ask<T>(method: 'GET' | 'POST', what: string, body?: unknown, signal?: AbortSignal): Promise<T> {
  const response = await fetch(`/api/v1/skills${what}`, {
    method,
    signal,
    headers: body === undefined ? {} : { 'content-type': 'application/json' },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const text = await response.text();
  if (response.ok) return (text ? JSON.parse(text) : undefined) as T;
  let error: string | undefined;
  try {
    ({ error } = JSON.parse(text) as { error?: string });
  } catch {
    // It has no words for it.
  }
  throw new Error(error ?? `the server answered ${response.status}`);
}

const at = (id: string) => `/${sourceOf(id)}/${encodeURIComponent(nameOfSkill(id))}`;

export const readSkills = () => ask<SkillList>('GET', '');
export const readSkill = (id: string) => ask<SkillText[]>('GET', at(id));
/** The exact text that a turn was given. */
export const readCopy = (digest: string) => ask<SkillText[]>('GET', `/copies/${encodeURIComponent(digest)}`);
/** Told in the window when the user changed something about skills. */
export const CHANGED = 'tamra-skills';

async function change(what: string, body: unknown): Promise<void> {
  await ask<void>('POST', what, body);
  window.dispatchEvent(new Event(CHANGED));
}

export const switchSkill = (id: string, on: boolean) => change(at(id), { on });
/** Allows exactly the text with this digest. `null` takes that back. */
export const allowSkill = (id: string, digest: string | null) => change(at(id), { allow: digest });
export const suggestSkills = (on: boolean) => change('/suggest', { on });
export const lookInFolder = (path: string, look: boolean) => change('/folders', { path, look });
/** What would go with a message. */
export const chooseSkills = (text: string, conversation: string | null, skills: WantedSkills, signal: AbortSignal) =>
  ask<Preview>('POST', '/choose', { text, conversation, skills }, signal);
