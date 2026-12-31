import { BookOpen } from 'lucide-react';
import type { Item, LeftOutSkill, OfferedSkill } from './agent';

const nameOf = (id: string) => id.slice(id.indexOf('/') + 1);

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
      return `needed by ${nameOf(skill.what)}`;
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

const whyNot = ({ why, what = '' }: LeftOutSkill) => (why === 'contradicts' ? `it contradicts ${nameOf(what)}` : LEFT_OUT[why]);

/** What was offered with a message, and which of it the assistant opened. */
export function SkillsLine({ offered, leftOut, read, text }: Extract<Item, { kind: 'skills' }>) {
  const opened = offered.filter((s) => read.includes(s.file)).length;
  const counts = [opened > 0 && `${opened} read`, opened < offered.length && `${offered.length - opened} not read`];
  return (
    <details className="tool-line">
      <summary>
        <BookOpen size={14} aria-hidden="true" />
        <span>Skills: {counts.filter(Boolean).join(', ')}</span>
      </summary>
      <ul className="skills">
        {offered.map((skill) => (
          <li key={skill.id}>
            <strong>{nameOf(skill.id)}</strong> ({skill.id.split('/')[0]}
            {skill.version && `, ${skill.version}`}), {read.includes(skill.file) ? 'read' : 'not read'}: {reasonOf(skill)}
          </li>
        ))}
        {leftOut.map((skill) => (
          <li key={skill.id}>
            <strong>{nameOf(skill.id)}</strong>, left out: {whyNot(skill)}
          </li>
        ))}
      </ul>
      <p>Tamra put this before your message:</p>
      <pre tabIndex={0}>{text}</pre>
    </details>
  );
}
