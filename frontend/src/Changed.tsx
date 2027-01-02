import { History as Clock, Redo2, Undo2 } from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import { clearHistory, goBack, readHistory, Refused, type Item, type Kept, type Past } from './agent';
import { Compare } from './Compare';
import { Dialog } from './Dialog';
import { fileName } from './questions';

const messageOf = (error: unknown) => (error instanceof Error ? error.message : String(error));

/** What the user can go back to. It is read again whenever `stamp` changes. */
export function usePast(stamp: string): Kept[] {
  const [entries, setEntries] = useState<Kept[]>([]);
  useEffect(() => {
    let current = true;
    readHistory().then(
      (past) => current && setEntries(past.entries),
      // Then there is no button, and the rest of the chat still works.
      () => current && setEntries([]),
    );
    return () => {
      current = false;
    };
  }, [stamp]);
  return entries;
}

/** Changes with everything in a conversation that changes what one can go back to. */
export const stampOf = (id: string | null, items: Item[]) =>
  `${id}/${items.filter((i) => i.kind === 'changed' || i.kind === 'went').length}`;

/** The files of a turn in a few words. */
function wordsOf(files: string[]): string {
  const has = (ending: string) => files.some((f) => f.endsWith(ending));
  const sheets = files.filter((f) => f.endsWith('.kicad_sch')).length;
  const isLibrary = (f: string) => /\.kicad_(sym|mod)$|-lib-table$/.test(f);
  const isSetting = (f: string) => /\.kicad_(pro|dru|wks)$|^\.tamra\//.test(f);
  const words = [
    sheets > 1 ? `${sheets} sheets` : sheets === 1 && 'the schematic',
    has('.kicad_pcb') && 'the board',
    files.some(isLibrary) && 'the libraries',
    files.some(isSetting) && 'the project settings',
    ...files.filter((f) => !/\.kicad_/.test(f) && !isLibrary(f) && !isSetting(f)).map(fileName),
  ].filter((w) => w !== false);
  return words.length > 1 ? `${words.slice(0, -1).join(', ')} and ${words.at(-1)}` : (words[0] ?? 'the project');
}

interface Props {
  item: Extract<Item, { kind: 'changed' }>;
  past: Kept[];
  busy: boolean;
  onBack: (entry: number) => void;
}

/** What a turn changed, with the way back. */
export function Changed({ item, past, busy, onBack }: Props) {
  const own = past.find((e) => e.id === item.entry);
  const [shown, setShown] = useState(false);
  const last = past.at(-1);
  const later = past.filter((e) => e.active && e.id > item.entry && e.takesBack.length === 0).length;
  // One button brings back all that went together, at the oldest of them.
  const again = own && !own.active && last?.active && Math.min(...last.takesBack) === own.id ? last : null;
  return (
    <div className={own && !own.active ? 'changed undone' : 'changed'}>
      <details>
        <summary>
          Changed {wordsOf(item.files)}
          {own && !own.active && ' (undone)'}
        </summary>
        <ul>
          {item.files.map((file) => (
            <li key={file}>{file}</li>
          ))}
        </ul>
        {item.gaps.map((gap) => (
          <p key={gap}>Undo does not bring back everything. {gap}</p>
        ))}
      </details>
      {own && (
        <button type="button" className="plain" title="Lists what changed, and draws it before and after" onClick={() => setShown(true)}>
          Show
        </button>
      )}
      {shown && <Compare of={`agent/history/${item.entry}`} onClose={() => setShown(false)} />}
      {own?.active && (
        <button
          type="button"
          className="plain"
          disabled={busy}
          title={later > 0 ? 'Puts the design back to what it was before this turn' : 'Puts the design back to what it was before'}
          onClick={() => onBack(own.id)}
        >
          <Undo2 size={14} aria-hidden="true" />
          {later > 0 ? 'Go back to before this' : 'Undo'}
        </button>
      )}
      {again && (
        <button type="button" className="plain" disabled={busy} title="Brings the changes back" onClick={() => onBack(again.id)}>
          <Redo2 size={14} aria-hidden="true" />
          Redo
        </button>
      )}
    </div>
  );
}

interface Question {
  title: string;
  text: string;
  yes: string;
}

/** Goes back, and asks first about whatever would go with it. */
export function useGoBack(past: Kept[], mayLose: () => Promise<boolean>, onProblem: (problem: string | null) => void) {
  const [question, setQuestion] = useState<(Question & { answer: (yes: boolean) => void }) | null>(null);
  const agree = async (asked: Question) => {
    const yes = await new Promise<boolean>((answer) => setQuestion({ ...asked, answer }));
    setQuestion(null);
    return yes;
  };
  const back = async (entry: number) => {
    onProblem(null);
    const later = past.filter((e) => e.active && e.id > entry && e.takesBack.length === 0).length;
    const turns = later === 1 ? 'the later turn' : `the ${later} later turns`;
    if (
      later > 0 &&
      !(await agree({
        title: 'Go back to before this turn?',
        text: `This also undoes ${turns}, in this and in other conversations. “Redo” brings all of it back.`,
        yes: 'Go back',
      }))
    )
      return;
    if (!(await mayLose())) return;
    try {
      try {
        await goBack(entry, { discard: true });
      } catch (e) {
        if (!(e instanceof Refused) || e.code !== 'changed-since') throw e;
        const text = `${e.message}. They go back too. Tamra keeps them as they are now, so “Redo” brings them back.`;
        if (await agree({ title: 'Undo later changes too?', text, yes: 'Undo them too' })) await goBack(entry, { discard: true, anyway: true });
      }
    } catch (e) {
      onProblem(messageOf(e));
    }
  };
  const dialog = question && (
    <Dialog title={question.title} className="sure" onClose={() => question.answer(false)}>
      <p>{question.text}</p>
      <div className="buttons">
        <button type="button" className="button" onClick={() => question.answer(false)}>
          Cancel
        </button>
        <button type="button" className="button main" onClick={() => question.answer(true)}>
          {question.yes}
        </button>
      </div>
    </Dialog>
  );
  return { back: (entry: number) => void back(entry), dialog };
}

/** How much space the way back takes, for the open project. */
export function HistorySettings() {
  const [past, setPast] = useState<Past | null>(null);
  const [sure, setSure] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const read = useCallback(() => readHistory().then(setPast, (e) => setProblem(messageOf(e))), []);
  useEffect(() => void read(), [read]);
  const clear = () => {
    setSure(false);
    clearHistory().then(read, (e) => setProblem(messageOf(e)));
  };
  const count = past?.entries.length ?? 0;
  const size = past && (past.bytes < 1e6 ? `${Math.ceil(past.bytes / 1e3)} KB` : `${(past.bytes / 1e6).toFixed(1)} MB`);
  return (
    <div className="history">
      <Clock size={16} aria-hidden="true" />
      <p>
        {count === 0
          ? 'Tamra keeps the design as it was before each turn that changes it. There is nothing for this project yet.'
          : `Tamra can undo ${count === 1 ? 'one step' : `${count} steps`} in this project. That takes ${size}, outside of the project.`}
      </p>
      {count > 0 &&
        (sure ? (
          <button type="button" className="button danger" autoFocus onClick={clear} onBlur={() => setSure(false)}>
            Delete? Nothing can be undone then
          </button>
        ) : (
          <button type="button" className="button" onClick={() => setSure(true)}>
            Delete
          </button>
        ))}
      {problem && (
        <p className="bad" role="alert">
          {problem}
        </p>
      )}
    </div>
  );
}
