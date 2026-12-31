import { BookOpen, X } from 'lucide-react';
import { useEffect, useState } from 'react';
import type { Item, LeftOutSkill, OfferedSkill } from './agent';
import { Dialog } from './Dialog';
import {
  CHANGED,
  chooseSkills,
  nameOfSkill,
  readCopy,
  readSkills,
  sourceOf,
  type Preview,
  type Skill,
  type SkillText,
  type WantedSkills,
} from './skillList';

const WAIT_MS = 300;

function reasonOf(skill: OfferedSkill): string {
  switch (skill.why) {
    case 'attached':
      return 'you chose it';
    case 'project':
      return 'the project asks for it';
    case 'stage':
      return `for the ${skill.what} stage`;
    case 'word':
      return `your message says ‘${skill.what}’`;
    case 'neededBy':
      return `needed by ${nameOfSkill(skill.what)}`;
  }
}

const LEFT_OUT: Record<Exclude<LeftOutSkill['why'], 'contradicts'>, string> = {
  missing: 'it is not there',
  off: 'it is switched off',
  waiting: 'you did not allow it yet',
  invalid: 'it has a fault',
  noCopy: 'Tamra could not keep a copy of it',
  offHere: 'the project does not want it',
  tooMuch: 'there were enough others',
};

const whyNot = ({ why, what = '' }: LeftOutSkill) => (why === 'contradicts' ? `it contradicts ${nameOfSkill(what)}` : LEFT_OUT[why]);

/** What was offered with a message, and which of it the assistant opened. */
export function SkillsLine({ offered, leftOut, read, text }: Extract<Item, { kind: 'skills' }>) {
  const [open, setOpen] = useState<OfferedSkill | null>(null);
  const opened = offered.filter((s) => read.includes(s.file)).length;
  const counts = [opened > 0 && `${opened} read`, opened < offered.length && `${offered.length - opened} not read`];
  return (
    <details className="tool-line">
      <summary>
        <BookOpen size={14} aria-hidden="true" />
        <span>{offered.length > 0 ? `Skills: ${counts.filter(Boolean).join(', ')}` : 'The fab’s limits for the board'}</span>
      </summary>
      <ul className="skills">
        {offered.map((skill) => (
          <li key={skill.id}>
            <button type="button" className="link" title={`Read the text that the assistant was offered (${skill.digest.slice(0, 8)})`} onClick={() => setOpen(skill)}>
              {nameOfSkill(skill.id)}
            </button>{' '}
            ({sourceOf(skill.id)}
            {skill.version && `, ${skill.version}`}), {read.includes(skill.file) ? 'read' : 'not read'}: {reasonOf(skill)}
          </li>
        ))}
        {leftOut.map((skill) => (
          <li key={skill.id}>
            <strong>{nameOfSkill(skill.id)}</strong>, left out: {whyNot(skill)}
          </li>
        ))}
      </ul>
      <p>Tamra put this before your message:</p>
      <pre tabIndex={0}>{text}</pre>
      {open && <SkillTexts title={nameOfSkill(open.id)} load={() => readCopy(open.digest)} onClose={() => setOpen(null)} />}
    </details>
  );
}

interface TextsProps {
  title: string;
  load: () => Promise<SkillText[]>;
  onClose: () => void;
  /** What the user can do with it. */
  children?: React.ReactNode;
}

/** All texts of a skill, as they are and not as they would be shown. */
export function SkillTexts({ title, load, onClose, children }: TextsProps) {
  const [texts, setTexts] = useState<SkillText[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => void load().then(setTexts, (e: Error) => setProblem(e.message)), []);
  return (
    <Dialog title={title} className="skill-texts" onClose={onClose}>
      <div className="scroll">
        {problem && (
          <p className="quiet bad" role="alert">
            {problem}
          </p>
        )}
        {texts?.map(({ file, text }) => (
          <section key={file}>
            <h3>{file}</h3>
            <pre tabIndex={0}>{text}</pre>
          </section>
        ))}
      </div>
      {texts && children}
    </Dialog>
  );
}

export const NO_SKILLS = { attached: [] as string[], without: [] as string[] };
export type ChosenSkills = typeof NO_SKILLS;

/** What Tamra would add to the message as it is now. */
export function usePreview(text: string, conversation: string | null, wanted: WantedSkills, stamp: string): Preview | null {
  const [preview, setPreview] = useState<Preview | null>(null);
  const [changes, setChanges] = useState(0);
  useEffect(() => {
    const changed = () => setChanges((n) => n + 1);
    window.addEventListener(CHANGED, changed);
    return () => window.removeEventListener(CHANGED, changed);
  }, []);
  const key = JSON.stringify([text, conversation, wanted, stamp, changes]);
  useEffect(() => {
    const stop = new AbortController();
    const timer = window.setTimeout(() => {
      // Without an answer there is no chip, and the message can still be sent.
      chooseSkills(text, conversation, wanted, stop.signal).then(setPreview, () => stop.signal.aborted || setPreview(null));
    }, WAIT_MS);
    return () => {
      window.clearTimeout(timer);
      stop.abort();
    };
  }, [key]);
  return preview;
}

interface ChipProps {
  preview: Preview | null;
  chosen: ChosenSkills;
  onChosen: (chosen: ChosenSkills) => void;
  onSettings: () => void;
}

/** The skills that go with the message. They can be looked at, taken off and added. */
export function SkillsChip({ preview, chosen, onChosen, onSettings }: ChipProps) {
  const [open, setOpen] = useState(false);
  const [all, setAll] = useState<Skill[]>([]);
  useEffect(() => {
    if (open) readSkills().then((list) => setAll(list.skills), () => setAll([]));
  }, [open]);
  if (preview === null) return null;
  const { offered, attached, stage } = preview;
  const reasons = new Map(attached?.offered.map((s) => [s.id, reasonOf(s)]));
  const more = all.filter((s) => s.state === 'active' && !offered.includes(s.id));
  const count = offered.length === 1 ? '1 skill' : `${offered.length === 0 ? 'no' : offered.length} skills`;
  return (
    <>
      <span className={offered.length > 0 ? 'chip' : 'offer'}>
        <button type="button" aria-expanded={open} title="Methods that Tamra tells the assistant to read" onClick={() => setOpen(!open)}>
          {stage ? `${stage}: ${count}` : count}
        </button>
      </span>
      {open && (
        <div className="skills-panel">
          <ul>
            {offered.map((id) => (
              <li key={id}>
                <span>
                  <strong>{nameOfSkill(id)}</strong>
                  {reasons.has(id) && `, ${reasons.get(id)}`}
                </span>
                <button
                  type="button"
                  className="icon"
                  aria-label={`Leave out ${nameOfSkill(id)}`}
                  title="Leave out"
                  onClick={() => onChosen({ attached: chosen.attached.filter((a) => a !== id), without: [...chosen.without, id] })}
                >
                  <X size={12} aria-hidden="true" />
                </button>
              </li>
            ))}
            {attached?.leftOut.map((skill) => (
              <li key={skill.id}>
                <span>
                  {nameOfSkill(skill.id)}, left out: {whyNot(skill)}
                </span>
              </li>
            ))}
          </ul>
          {more.length > 0 && (
            <select
              className="select"
              aria-label="Add a skill"
              value=""
              onChange={(e) =>
                onChosen({ attached: [...chosen.attached, e.target.value], without: chosen.without.filter((w) => w !== e.target.value) })
              }
            >
              <option value="">Add a skill…</option>
              {more.map(({ id }) => (
                <option key={id} value={id}>
                  {nameOfSkill(id)} ({sourceOf(id)})
                </option>
              ))}
            </select>
          )}
          {attached ? (
            <>
              <p>This goes before your message:</p>
              <pre tabIndex={0}>{attached.text}</pre>
            </>
          ) : (
            offered.length > 0 && <p>The assistant was already told about these, so nothing is added.</p>
          )}
          <button type="button" className="link" onClick={onSettings}>
            All skills
          </button>
        </div>
      )}
    </>
  );
}

interface MissingProps {
  /** One in a line. */
  reasons: string;
  onAnswer: (goOn: boolean) => void;
  onSettings: () => void;
}

/** Asks before a turn goes without a skill that somebody asked for. */
export function MissingSkills({ reasons, onAnswer, onSettings }: MissingProps) {
  return (
    <Dialog title="Go on without a skill?" className="sure" onClose={() => onAnswer(false)}>
      <p>You or this project asked for a skill that the assistant cannot get:</p>
      <ul className="missing">
        {reasons.split('\n').map((reason) => (
          <li key={reason}>{reason}</li>
        ))}
      </ul>
      <div className="buttons">
        <button
          type="button"
          className="button"
          onClick={() => {
            onAnswer(false);
            onSettings();
          }}
        >
          Open the settings
        </button>
        <button type="button" className="button main" onClick={() => onAnswer(true)}>
          Go on without
        </button>
      </div>
    </Dialog>
  );
}
