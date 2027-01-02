import { CircleAlert, CircleCheck, CircleDashed, CircleUserRound, History, LoaderCircle, X, type LucideIcon } from 'lucide-react';
import { useEffect, useState } from 'react';
import { approvePaper, readPaper, runCheck, type Flow, type Paper, type PaperText, type Stage } from './api';
import { Answer } from './Answer';
import { Dialog } from './Dialog';
import { Orders } from './Orders';

const ICONS: Record<Stage['state'], LucideIcon> = {
  open: CircleDashed,
  waiting: CircleUserRound,
  running: LoaderCircle,
  bad: CircleAlert,
  outdated: History,
  done: CircleCheck,
};

interface About {
  label: string;
  /** What the user can have the assistant do for it. */
  asks: { label: string; prompt: string };
}

const ABOUT: Record<Stage['id'], About> = {
  brief: {
    label: 'Brief',
    asks: { label: 'Ask for a brief', prompt: 'Write the brief of this project. Ask me first about what is missing.' },
  },
  parts: {
    label: 'Parts',
    asks: { label: 'Ask for the parts', prompt: 'Choose the parts for the brief, and write the list for me to approve.' },
  },
  schematic: {
    label: 'Schematic',
    asks: { label: 'Ask for the schematic', prompt: 'Draw the schematic for the brief and the list of parts, one block at a time.' },
  },
  board: {
    label: 'Board',
    asks: { label: 'Ask for the board', prompt: 'Lay out the board from the schematic, one step at a time.' },
  },
  review: {
    label: 'Review',
    asks: { label: 'Ask for a review', prompt: 'Save the design and review the whole of it.' },
  },
  files: {
    label: 'Files',
    asks: { label: 'Ask for the files', prompt: 'Save the design and make the manufacturing files.' },
  },
};

const NEXT = {
  brief: 'I approved the brief. Go on with the parts.',
  parts: 'I approved the parts. Go on with the schematic.',
};

const isPaper = (id: Stage['id']): id is Paper => id === 'brief' || id === 'parts';

interface Props {
  flow: Flow;
  /** Whether the assistant can be asked now. */
  canAsk: boolean;
  onAsk: (prompt: string) => void;
  /** The stage that is open, which is also what messages are about. */
  open: Stage['id'] | null;
  onOpen: (stage: Stage['id'] | null) => void;
  /** What speaks against something long now. */
  warning: string | null;
  /** Has a second assistant review a copy. */
  onReview: () => void;
}

/** The way from a brief to manufacturing files, and how far the project is. */
export function Stages({ flow, canAsk, onAsk, open, onOpen, warning, onReview }: Props) {
  const [reading, setReading] = useState<Paper | null>(null);
  const stage = flow.stages.find((s) => s.id === open);
  return (
    <div className="stages">
      <ol aria-label="Stages">
        {flow.stages.map(({ id, state, why }) => {
          const Icon = ICONS[state];
          return (
            <li key={id}>
              <button type="button" aria-label={`${ABOUT[id].label}: ${why}`} title={why} data-state={state} aria-expanded={id === open} onClick={() => onOpen(id === open ? null : id)}>
                <Icon size={16} className={state === 'running' ? 'turning' : undefined} aria-hidden="true" />
                {ABOUT[id].label}
              </button>
            </li>
          );
        })}
      </ol>
      {stage && (
        <div className="stage" role="group" aria-label={ABOUT[stage.id].label}>
          <p role="status">{stage.why}</p>
          {stage.id === 'files' && <p>An engineer has to review the design before you order it.</p>}
          {flow.missing && (stage.id === 'schematic' || stage.id === 'board') && <p className="warn">{flow.missing}</p>}
          {stage.fab && <Fab of={stage.fab} />}
          {stage.sheet === 'missing' && <p>The project does not say yet how to test the first board.</p>}
          {stage.sheet === 'older' && (
            <p className="warn">The bring-up sheet is older than the design. Its voltages and limits may be wrong for these boards.</p>
          )}
          {warning && <p className="warn">{warning}</p>}
          <div className="buttons">
            <Actions stage={stage} canAsk={canAsk} onAsk={onAsk} onRead={setReading} onReview={onReview} />
          </div>
          {stage.id === 'files' && (
            <Orders
              current={stage.state === 'done' || stage.state === 'waiting'}
              fab={flow.stages.find((s) => s.fab)?.fab?.name ?? ''}
            />
          )}
          <button type="button" className="icon" aria-label="Close" onClick={() => onOpen(null)}>
            <X size={14} aria-hidden="true" />
          </button>
        </div>
      )}
      {reading && (
        <Reader
          paper={reading}
          approved={flow.stages.find((s) => s.id === reading)?.state === 'done'}
          onGoOn={canAsk ? () => onAsk(NEXT[reading]) : null}
          onClose={() => setReading(null)}
        />
      )}
    </div>
  );
}

interface ActionsProps extends Pick<Props, 'canAsk' | 'onAsk' | 'onReview'> {
  stage: Stage;
  onRead: (paper: Paper) => void;
}

function Fab({ of: { name, old, looser, unchecked, open } }: { of: NonNullable<Stage['fab']> }) {
  return (
    <>
      {looser.length > 0 && (
        <>
          <p>To make the board with {name}, these rules have to change:</p>
          <ul>
            {looser.map((why) => (
              <li key={why}>{why}</li>
            ))}
          </ul>
        </>
      )}
      {old && <p>The fab may have changed its limits since they were checked.</p>}
      <details>
        <summary>Not checked by DRC</summary>
        {unchecked.length > 0 && <p>Compare these yourself, in “Project settings” under “Limits”: {unchecked.join(', ')}.</p>}
        {open.length > 0 && <p>Not confirmed, so ask the fab: {open.join(', ').toLowerCase()}.</p>}
      </details>
    </>
  );
}

function Actions({ stage: { id, state, fab, sheet }, canAsk, onAsk, onRead, onReview }: ActionsProps) {
  const [problem, setProblem] = useState<string | null>(null);
  const { asks } = ABOUT[id];
  const ask = (label: string, prompt: string) => (
    <button type="button" className="button" disabled={!canAsk} onClick={() => onAsk(prompt)}>
      {label}
    </button>
  );
  if (isPaper(id)) {
    if (state === 'open') return ask(asks.label, asks.prompt);
    return (
      <button type="button" className={state === 'done' ? 'button' : 'button main'} onClick={() => onRead(id)}>
        {state === 'done' ? 'Read it' : 'Read and approve'}
      </button>
    );
  }
  if (id === 'schematic' || id === 'board') {
    const name = id === 'board' ? 'DRC' : 'ERC';
    const check = () => runCheck(id).then(() => setProblem(null), () => setProblem(`${name} could not be started.`));
    return (
      <>
        {problem && <span role="alert">{problem}</span>}
        <button type="button" className="button" disabled={state === 'running'} onClick={() => void check()}>
          Run {name}
        </button>
        {state === 'open' && ask(asks.label, fab?.ask ? `${asks.prompt}\n\n${fab.ask}` : asks.prompt)}
        {state === 'bad' && !fab?.passed && ask('Ask for repairs', `Repair what ${name} finds in the ${id}.`)}
        {state !== 'open' && fab?.ask && ask('Ask for the fab’s rules', `${fab.ask}\nThen run DRC and tell me what it finds.`)}
      </>
    );
  }
  return (
    <>
      {id === 'review' &&
        state === 'bad' &&
        ask('Ask for repairs', 'Repair what the review found where there is one right answer, and ask me about the rest.')}
      {ask(asks.label, asks.prompt)}
      {sheet === 'missing' && ask('Ask for a bring-up sheet', 'Write the bring-up sheet for the first board.')}
      {sheet === 'older' && ask('Ask to check the bring-up sheet', 'Check docs/bring-up.md against the design as it is now, and correct it.')}
      {id === 'review' && (
        <button type="button" className="button" disabled={!canAsk} title="Reads a copy of the design and changes nothing" onClick={onReview}>
          Second opinion
        </button>
      )}
    </>
  );
}

interface ReaderProps {
  paper: Paper;
  approved: boolean;
  /** Has the assistant go on, if it can be asked. */
  onGoOn: (() => void) | null;
  onClose: () => void;
}

/** Shows a text, which is what the user then approves. */
function Reader({ paper, approved, onGoOn, onClose }: ReaderProps) {
  const [read, setRead] = useState<PaperText | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const load = () => readPaper(paper).then(setRead, (e: Error) => setProblem(e.message));
  useEffect(() => void load(), [paper]);
  const approve = (hash: string | null, next?: () => void) =>
    approvePaper(paper, hash).then(
      () => {
        next?.();
        onClose();
      },
      (e: Error) => {
        setProblem(e.message);
        // The next look is at the text as it is now.
        void load();
      },
    );
  return (
    <Dialog title={paper === 'brief' ? 'Brief' : 'Parts'} className="reader" onClose={onClose}>
      <div className="scroll" tabIndex={0}>
        {read && <Answer text={read.text} />}
      </div>
      {problem && (
        <p className="quiet bad" role="alert">
          {problem}
        </p>
      )}
      <div className="buttons">
        {approved ? (
          <button type="button" className="button" onClick={() => void approve(null)}>
            Take the approval back
          </button>
        ) : (
          <>
            <button type="button" className="button" disabled={!read} onClick={() => read && void approve(read.hash)}>
              Approve
            </button>
            {onGoOn && (
              <button type="button" className="button main" disabled={!read} onClick={() => read && void approve(read.hash, onGoOn)}>
                Approve and go on
              </button>
            )}
          </>
        )}
      </div>
    </Dialog>
  );
}
