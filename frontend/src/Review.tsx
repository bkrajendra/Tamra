import { LoaderCircle, Trash2 } from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import {
  answerApproval,
  deleteConversation,
  interrupt,
  judge,
  readConversations,
  readModels,
  readReviews,
  startReview,
  type AgentStatus,
  type Model,
  type Review,
  type ReviewFinding,
  type ReviewPlace,
} from './agent';
import { Answer } from './Answer';
import { Approval } from './Approval';
import { placeName } from './attach';
import { Dialog } from './Dialog';
import { useProviders } from './Providers';
import { nameOf } from './questions';
import { Took } from './Usage';
import { useTalk } from './useTalk';

const messageOf = (error: unknown) => (error instanceof Error ? error.message : String(error));

const SEVERITY = {
  must: { label: 'Must be fixed', shownAs: 'error' },
  should: { label: 'Should be fixed', shownAs: 'warning' },
  could: { label: 'Could be better', shownAs: undefined },
} as const;
const ORDER = Object.keys(SEVERITY);

const whenOf = (ms: number) => new Date(ms).toLocaleString([], { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' });

/** The answer without the part that is for Tamra. */
const withoutBlock = (text: string) => text.replace(/```findings[\s\S]*?(\n```|$)/g, '').trim();

/** The reviews of the project, the newest first. Read again when one ends or the design changes. */
function useReviews(running: string | null, design: string) {
  const [reviews, setReviews] = useState<Review[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const refresh = useCallback(
    () =>
      readReviews().then(
        (all) => {
          setReviews(all.toSorted((a, b) => b.created - a.created));
          setProblem(null);
        },
        (e) => setProblem(messageOf(e)),
      ),
    [],
  );
  useEffect(() => void refresh(), [running, design, refresh]);
  return { reviews, problem, refresh };
}

interface Props {
  /** The review that runs, if one does. */
  status: AgentStatus | null;
  /** Changes when the design does. */
  design: string;
  onStart: () => void;
  onGo: (places: ReviewPlace[]) => void;
  onFix: (finding: ReviewFinding) => void;
}

/** What a second assistant found in the design. It says nothing about ERC and DRC. */
export function ReviewCard({ status, design, onStart, onGo, onFix }: Props) {
  const running = status?.conversation ?? null;
  const { reviews, problem, refresh } = useReviews(running, design);
  const [picked, setPicked] = useState<string | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const review = reviews?.find((r) => r.id === (running ?? picked)) ?? reviews?.[0];
  const talk = useTalk(running ?? review?.id ?? null);
  const act = (work: Promise<unknown>) => void work.then(() => setFailed(null), (e) => setFailed(messageOf(e)));
  const waiting = talk.items.find((i) => i.kind === 'approval' && i.state === 'waiting');
  const last = talk.items.findLast((i) => i.kind === 'tool');
  const notes = talk.items.flatMap((i) => (i.kind === 'note' ? [i] : []));
  const said = withoutBlock(talk.items.flatMap((i) => (i.kind === 'text' ? [i.text] : [])).join('\n\n'));
  const found = running === null ? talk.found : null;
  const open = (found?.findings ?? []).map((finding, n) => ({ finding, n, reason: talk.judged[n] }));
  const sorted = open.toSorted((a, b) => ORDER.indexOf(a.finding.severity) - ORDER.indexOf(b.finding.severity));
  const left = sorted.filter((f) => f.reason === undefined);
  const settled = sorted.filter((f) => f.reason !== undefined);
  const one = ({ finding, n, reason }: (typeof sorted)[number]) => (
    <One
      key={`${review?.id} ${n}`}
      finding={finding}
      reason={reason}
      onGo={() => onGo(finding.places)}
      onFix={() => onFix(finding)}
      onJudge={(why) => review && act(judge(review.id, n, why))}
    />
  );
  return (
    <section className="card review" aria-labelledby="review-heading">
      <div className="heading">
        <h2 id="review-heading">Review</h2>
        {running !== null ? (
          <button type="button" className="button" onClick={() => act(interrupt(running))}>
            Stop
          </button>
        ) : (
          <>
            {review && (
              <button
                type="button"
                className="icon"
                aria-label="Delete this review"
                title="Delete this review"
                onClick={() => act(deleteConversation(review.id).then(refresh))}
              >
                <Trash2 size={16} aria-hidden="true" />
              </button>
            )}
            <button type="button" className="button" onClick={onStart}>
              {review ? 'Review again' : 'Start'}
            </button>
          </>
        )}
      </div>
      {running === null && reviews && reviews.length > 1 && (
        <select className="select" aria-label="Which review" value={review?.id} onChange={(e) => setPicked(e.target.value)}>
          {reviews.map((r) => (
            <option key={r.id} value={r.id}>
              {whenOf(r.created)}
              {r.outdated ? ', out of date' : ''}
            </option>
          ))}
        </select>
      )}
      {(failed ?? problem) && (
        <p className="quiet bad" role="alert">
          {failed ?? problem}
        </p>
      )}
      {!review && running === null && (
        <p className="quiet">It reads a copy of the saved design and compares it with the brief and the datasheets. It changes nothing.</p>
      )}
      {running !== null && !waiting && (
        <p className="quiet working" role="status">
          <LoaderCircle size={14} className="turning" aria-hidden="true" />
          {last?.kind === 'tool' ? nameOf(last.tool) : 'Starting…'}
        </p>
      )}
      {running !== null && waiting?.kind === 'approval' && (
        <Approval
          key={waiting.key}
          tool={waiting.tool}
          plan={waiting.plan}
          noWayBack={waiting.noWayBack}
          onAnswer={(allow, reason) => act(answerApproval(running, waiting.key.slice(1), allow, reason))}
        />
      )}
      {review && running === null && (
        <>
          <p className={review.outdated ? 'quiet warn' : 'quiet'} role="status">
            {review.outdated && 'Out of date: the design changed after this review. '}
            {summary(found && left.length, settled.length)}
          </p>
          <ul>{left.map(one)}</ul>
          {settled.length > 0 && (
            <details>
              <summary>Not a problem ({settled.length})</summary>
              <ul>{settled.map(one)}</ul>
            </details>
          )}
          {found && found.notChecked.length > 0 && <Texts title="Not looked at" texts={found.notChecked} open />}
          {found && found.dropped.length > 0 && (
            <Texts title={`Left out, as the design has no such part, pin or net (${found.dropped.length})`} texts={found.dropped} />
          )}
        </>
      )}
      {running === null &&
        notes.map((note) => (
          <p key={note.key} className={note.bad ? 'quiet bad' : 'quiet'}>
            {note.text}
          </p>
        ))}
      {review && running === null && said && (
        <details key={review.id} open={!found}>
          <summary>What the reviewer wrote</summary>
          <div className="said">
            <Answer text={said} />
          </div>
        </details>
      )}
      {review && running === null && (
        <p className="quiet">
          <Took turns={talk.turns} /> {found && 'It can be wrong and can miss faults, so an engineer has to review the design too.'}
        </p>
      )}
    </section>
  );
}

function summary(left: number | null, settled: number): string {
  if (left === null) return 'This review has no list of findings.';
  if (left === 0) return settled > 0 ? 'No findings are left.' : 'The reviewer found nothing in what it looked at.';
  return left === 1 ? '1 finding.' : `${left} findings.`;
}

function Texts({ title, texts, open = false }: { title: string; texts: string[]; open?: boolean }) {
  return (
    <details open={open}>
      <summary>{title}</summary>
      <ul className="texts">
        {texts.map((text, i) => (
          <li key={i}>{text}</li>
        ))}
      </ul>
    </details>
  );
}

interface OneProps {
  finding: ReviewFinding;
  /** Why it is no problem, if the user said so. */
  reason: string | undefined;
  onGo: () => void;
  onFix: () => void;
  onJudge: (reason: string | null) => void;
}

function One({ finding, reason, onGo, onFix, onJudge }: OneProps) {
  const [asking, setAsking] = useState(false);
  const [why, setWhy] = useState('');
  const { label, shownAs } = SEVERITY[finding.severity];
  return (
    <li>
      <button type="button" className="entry" title={finding.places.length > 0 ? 'Show the place' : undefined} onClick={onGo}>
        <span className="what" data-severity={shownAs}>
          {finding.title}
        </span>
        <span className="number">{finding.evidence ? label : `${label}, suspected`}</span>
        {finding.places.length > 0 && <span className="objects">{finding.places.map(placeName).join(', ')}</span>}
      </button>
      <div className="finding">
        {finding.detail && <p>{finding.detail}</p>}
        <p>{finding.evidence ? `Source: ${finding.evidence}` : 'The reviewer gave no source, so this is only suspected.'}</p>
        {finding.check && <p>To check it: {finding.check}</p>}
        {reason !== undefined && <p>Not a problem: {reason}</p>}
        {asking ? (
          <form
            onSubmit={(e) => {
              e.preventDefault();
              if (!why.trim()) return;
              onJudge(why.trim());
              setAsking(false);
            }}
          >
            <input
              type="text"
              className="field"
              autoFocus
              maxLength={500}
              placeholder="Why is it not a problem?"
              aria-label="Why is it not a problem?"
              value={why}
              onChange={(e) => setWhy(e.target.value)}
            />
            <div className="buttons">
              <button type="button" className="button" onClick={() => setAsking(false)}>
                Cancel
              </button>
              <button type="submit" className="button main" disabled={!why.trim()}>
                Keep
              </button>
            </div>
          </form>
        ) : (
          <div className="buttons">
            {reason === undefined ? (
              <>
                <button type="button" className="button" onClick={() => setAsking(true)}>
                  Not a problem
                </button>
                <button type="button" className="button" title="Puts it into the chat, where you can add to it and send it" onClick={onFix}>
                  Fix this
                </button>
              </>
            ) : (
              <button type="button" className="button" onClick={() => onJudge(null)}>
                Take this back
              </button>
            )}
          </div>
        )}
      </div>
    </li>
  );
}

/** Chooses who reviews, and says what it takes before it starts. */
export function StartReview({ onStarted, onClose }: { onStarted: () => void; onClose: () => void }) {
  const list = useProviders(true);
  const able = list.providers?.filter((p) => p.state === 'ready' || p.state === 'unknown') ?? [];
  /** Who the user talked to last, and who so most likely made the design. */
  const [author, setAuthor] = useState<string | null>(null);
  const [chosen, setChosen] = useState<string | null>(null);
  const [models, setModels] = useState<Model[] | null>(null);
  const [model, setModel] = useState('');
  const [starting, setStarting] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => {
    readConversations().then(
      (all) => setAuthor(all[0]?.provider ?? null),
      () => {},
    );
  }, []);
  const ready = able.filter((p) => p.state === 'ready');
  const provider = able.find((p) => p.id === chosen) ?? ready.find((p) => p.id !== author) ?? ready[0] ?? able[0];
  const id = provider?.id;
  useEffect(() => {
    setModels(null);
    setModel('');
    if (!id) return;
    let done = false;
    readModels(id).then(
      (all) => !done && setModels(all),
      // The usual one needs no list.
      () => !done && setModels([]),
    );
    return () => {
      done = true;
    };
  }, [id]);
  const start = () => {
    if (!id) return;
    setStarting(true);
    startReview(id, model || null).then(onStarted, (e) => {
      setProblem(messageOf(e));
      setStarting(false);
    });
  };
  return (
    <Dialog title="Review the design" className="sure start-review" onClose={onClose}>
      <p>
        A second assistant reads a private copy of the saved design. It compares pins, footprints, supplies and interfaces with the
        datasheets, and the whole with your brief. It changes nothing, and asks you before it opens a web page.
      </p>
      {list.providers && able.length === 0 && <p className="bad">No assistant is ready. Set one up in the settings.</p>}
      {provider && (
        <>
          <label>
            Assistant
            <select className="select" value={provider.id} onChange={(e) => setChosen(e.target.value)}>
              {able.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name}
                </option>
              ))}
            </select>
          </label>
          <label>
            Model
            <select className="select" value={model} onChange={(e) => setModel(e.target.value)}>
              <option value="">{models === null ? 'The usual one (asking for others…)' : 'The usual one'}</option>
              {models
                ?.filter((m) => m.id !== 'default')
                .map((m) => (
                  <option key={m.id} value={m.id}>
                    {m.name}
                  </option>
                ))}
            </select>
          </label>
          {provider.id === author && <p>Another assistant or model than the one that made the design is better, as two seldom make the same mistake.</p>}
          <p>
            <strong>This uses your {provider.name} plan.</strong> The chat waits until the review is done or stopped.
          </p>
        </>
      )}
      {(problem ?? list.problem) && (
        <p className="bad" role="alert">
          {problem ?? list.problem}
        </p>
      )}
      <div className="buttons">
        <button type="button" className="button" onClick={onClose}>
          Cancel
        </button>
        <button type="button" className="button main" disabled={!provider || starting} onClick={start}>
          {starting ? 'Starting…' : 'Start the review'}
        </button>
      </div>
    </Dialog>
  );
}
