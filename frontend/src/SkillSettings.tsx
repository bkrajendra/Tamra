import { useCallback, useEffect, useState } from 'react';
import { Dialog } from './Dialog';
import { Folders } from './Folders';
import { SkillTexts } from './Skills';
import {
  allowSkill,
  lookInFolder,
  nameOfSkill,
  readSkill,
  readSkills,
  sourceOf,
  suggestSkills,
  switchSkill,
  type Skill,
  type SkillList,
} from './skillList';

const GROUPS = [
  { source: 'project', title: 'From this project' },
  { source: 'user', title: 'Yours' },
  { source: 'tamra', title: 'Part of Tamra' },
];

const STATES: Record<Skill['state'], string> = {
  active: 'On',
  off: 'Off',
  waiting: 'Not allowed',
  invalid: 'Cannot be used',
};

/** All skills, and what the user can do about them. */
export function SkillSettings() {
  const [list, setList] = useState<SkillList | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [search, setSearch] = useState('');
  const [reading, setReading] = useState<Skill | null>(null);
  const [adding, setAdding] = useState(false);
  const read = useCallback(() => readSkills().then(setList, (e: Error) => setProblem(e.message)), []);
  useEffect(() => void read(), [read]);
  const act = (work: Promise<void>) =>
    void work.then(
      () => {
        setProblem(null);
        return read();
      },
      (e: Error) => setProblem(e.message),
    );
  const wanted = search.trim().toLowerCase();
  const found = list?.skills.filter((s) => `${s.id} ${s.description ?? ''}`.toLowerCase().includes(wanted)) ?? [];
  const missing = list?.wants.filter((id) => !list.skills.some((s) => s.id === id)) ?? [];
  return (
    <section className="update-settings skill-settings">
      <p className="quiet-text">
        A skill is a text with a method for one kind of work. The assistant gets a list of those that are on, and reads one when it fits. What it reads
        goes to the maker of the assistant, like the rest of the project.
      </p>
      {list && (
        <label>
          <input type="checkbox" checked={list.suggest} onChange={(e) => act(suggestSkills(e.target.checked))} />
          Suggest skills by itself, for the stage and the words of a message
        </label>
      )}
      {problem && (
        <p className="bad" role="alert">
          {problem}
        </p>
      )}
      {list?.notices.map((notice) => (
        <p key={notice} className="bad">
          {notice}
        </p>
      ))}
      {missing.length > 0 && <p className="bad">This project asks for skills that are not here: {missing.join(', ')}.</p>}
      <input type="search" className="field" placeholder="Search skills" aria-label="Search skills" value={search} onChange={(e) => setSearch(e.target.value)} />
      {GROUPS.map(({ source, title }) => {
        const skills = found.filter((s) => sourceOf(s.id) === source);
        return (
          skills.length > 0 && (
            <div key={source}>
              <h4>{title}</h4>
              <ul>
                {skills.map((skill, i) => (
                  <One
                    // A second one of the same name is listed too, as one that cannot be used.
                    key={`${skill.id}/${skill.folder ?? i}`}
                    skill={skill}
                    asked={list?.wants.includes(skill.id) ?? false}
                    onRead={() => setReading(skill)}
                    onSwitch={(on) => act(switchSkill(skill.id, on))}
                    onForbid={() => act(allowSkill(skill.id, null))}
                  />
                ))}
              </ul>
            </div>
          )
        );
      })}
      {list && found.length === 0 && <p className="quiet-text">No skill has these words.</p>}
      <h4>More folders</h4>
      {list?.folders.map((folder) => (
        <div key={folder} className="folder">
          <span className="path">{folder}</span>
          <button type="button" className="button" onClick={() => act(lookInFolder(folder, false))}>
            Remove
          </button>
        </div>
      ))}
      <div className="start">
        <button type="button" className="button" onClick={() => setAdding(true)}>
          Add a folder…
        </button>
        <button type="button" className="button" onClick={() => void read()}>
          Look again
        </button>
      </div>
      {reading && (
        <SkillTexts title={nameOfSkill(reading.id)} load={() => readSkill(reading.id)} onClose={() => setReading(null)}>
          {reading.state === 'waiting' && (
            <div className="buttons">
              <span className="quiet-text">You allow exactly this text. If it changes, Tamra asks again.</span>
              <button
                type="button"
                className="button main"
                onClick={() => {
                  act(allowSkill(reading.id, reading.digest));
                  setReading(null);
                }}
              >
                Allow
              </button>
            </div>
          )}
        </SkillTexts>
      )}
      {adding && (
        <AddFolder
          onClose={() => setAdding(false)}
          onAdd={(path) => {
            act(lookInFolder(path, true));
            setAdding(false);
          }}
        />
      )}
    </section>
  );
}

interface OneProps {
  skill: Skill;
  /** The project asks for it. */
  asked: boolean;
  onRead: () => void;
  onSwitch: (on: boolean) => void;
  onForbid: () => void;
}

function One({ skill, asked, onRead, onSwitch, onForbid }: OneProps) {
  const name = nameOfSkill(skill.id);
  const can = skill.state === 'active' || skill.state === 'off';
  const about = [STATES[skill.state], skill.version, skill.license, asked && 'the project asks for it'].filter(Boolean).join(' · ');
  return (
    <li>
      <input type="checkbox" aria-label={`Use ${name}`} disabled={!can} checked={skill.state === 'active'} onChange={(e) => onSwitch(e.target.checked)} />
      <div>
        <strong>{name}</strong> <span className="quiet-text">{about}</span>
        {skill.description && <p>{skill.description}</p>}
        {[...skill.reasons, ...skill.warnings].map((why) => (
          <p key={why} className={skill.state === 'invalid' ? 'bad' : 'quiet-text'}>
            {why}
          </p>
        ))}
        {skill.folder && <p className="path">{skill.folder}</p>}
      </div>
      <div className="do">
        {skill.digest && (
          <button type="button" className="button" aria-label={`Read ${name}`} onClick={onRead}>
            {skill.state === 'waiting' ? 'Read and allow…' : 'Read'}
          </button>
        )}
        {sourceOf(skill.id) === 'project' && can && (
          <button type="button" className="button" title="The assistant cannot get it any more" onClick={onForbid}>
            Do not allow
          </button>
        )}
      </div>
    </li>
  );
}

function AddFolder({ onAdd, onClose }: { onAdd: (path: string) => void; onClose: () => void }) {
  const [folder, setFolder] = useState<string | null>(null);
  return (
    <Dialog title="Add a folder with skills" className="open-project" onClose={onClose}>
      <Folders start={null} problem={null} busy={false} onFolder={setFolder} />
      <div className="buttons">
        <span className="quiet-text">Skills are folders with a file SKILL.md. Choose one, or the folder that holds them.</span>
        <button type="button" className="button main" disabled={folder === null} onClick={() => folder !== null && onAdd(folder)}>
          Add this folder
        </button>
      </div>
    </Dialog>
  );
}
