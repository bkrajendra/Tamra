import {
  ArrowUp,
  Check,
  ChevronDown,
  ChevronRight,
  CircleAlert,
  CircleCheck,
  CircleUserRound,
  Copy,
  LoaderCircle,
  Plus,
  ShieldCheck,
  Sparkles,
  Square,
  Trash2,
  X,
} from 'lucide-react';
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from 'react';
import {
  answerApproval,
  changeConversation,
  deleteConversation,
  interrupt,
  readConversations,
  readModels,
  Refused,
  sendPrompt,
  startConversation,
  type Access,
  type AgentStatus,
  type Conversation,
  type Item,
  type Kept,
  type Model,
  type Plan,
  type Tool,
} from './agent';
import { Answer } from './Answer';
import type { Flow, Stage, Tools } from './api';
import { Changed, stampOf, useGoBack, usePast } from './Changed';
import { withAttached, type Attachment } from './attach';
import { readCookie, writeCookie } from './cookie';
import { MenuButton, type MenuItem } from './Menu';
import { PlanView } from './Plan';
import { ProviderList, useProviders } from './Providers';
import { inputOf, nameOf, placeOf, questionOf } from './questions';
import { fullest, GoOn, limitWords, warningOf } from './Limits';
import { MissingSkills, NO_SKILLS, SkillsChip, SkillsLine, usePreview } from './Skills';
import { Stages } from './Stages';
import { Unsaved } from './Unsaved';
import { UsagePanel } from './Usage';
import { useTalk } from './useTalk';

const messageOf = (error: unknown) => (error instanceof Error ? error.message : String(error));

const ACCESS: { id: Access; label: string; title: string }[] = [
  { id: 'ask', label: 'Ask before changes', title: 'Reads and plans freely, and waits for you before each change' },
  {
    id: 'edit',
    label: 'Edit the design',
    title: 'Changes and saves the design without asking, and keeps it as it was before. Waits for you before anything else',
  },
  { id: 'look', label: 'Only look', title: 'Can read and check the project, and change nothing' },
];

const WIDTH_COOKIE = 'tamra_chat';
const NARROWEST = 300;
const WIDEST = 720;
const within = (width: number) => Math.min(WIDEST, Math.max(NARROWEST, width));

/** How wide the chat is, as the user left it. */
export const savedChatWidth = () => within(Number(readCookie(WIDTH_COOKIE)) || 380);

type Document = 'schematic' | 'board';

interface Props {
  /** The conversation whose program runs, if one does. */
  status: AgentStatus | null;
  tools: Tools;
  flow?: Flow;
  /** What a message could be about: what is picked and what is on screen. */
  offers: Attachment[];
  /** The document on screen. */
  view: Document;
  onView: (view: Document) => void;
  /** Whether the view goes along to where the assistant works, without asking. */
  follows: boolean;
  onFollows: (follows: boolean) => void;
  width: number;
  onWidth: (width: number) => void;
  onSettings: () => void;
  onClose: () => void;
  /** Asked at once in a new conversation, or left in the field when nobody is there to ask. */
  begin?: string | null;
  onBegun?: () => void;
}

export function Chat({ status, tools, flow, offers, view, onView, follows, onFollows, width, onWidth, onSettings, onClose, begin = null, onBegun }: Props) {
  const list = useProviders(true);
  const [conversations, setConversations] = useState<Conversation[] | null>(null);
  /** `null` for one that starts with the next prompt. */
  const [current, setCurrent] = useState<string | null>(null);
  const [access, setAccess] = useState<Access>('ask');
  /** Who the next conversation is with. `null` for the first that is ready. */
  const [assistant, setAssistant] = useState<string | null>(null);
  const providers = list.providers ?? (list.problem === null ? null : []);
  const able = [...(providers?.filter((p) => p.state === 'ready') ?? []), ...(providers?.filter((p) => p.state === 'unknown') ?? [])];
  const provider = able.find((p) => p.id === assistant) ?? able[0];
  /** For the next conversation. `null` for the provider's usual one. */
  const [model, setModel] = useState<string | null>(null);
  const [models, setModels] = useState<Model[] | null>(null);
  const [tab, setTab] = useState<'chat' | 'usage'>('chat');
  /** What the user types. */
  const [text, setText] = useState('');
  const [attached, setAttached] = useState<Attachment[]>([]);
  /** The stage that is open above the conversation. */
  const [stage, setStage] = useState<Stage['id'] | null>(null);
  /** The skills that the user added to the message, or took off. */
  const [skills, setSkills] = useState(NO_SKILLS);
  /** What waits until the user agrees to go on without a skill. */
  const [missing, setMissing] = useState<{ reasons: string; answer: (goOn: boolean) => void } | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  /** What waits until the user agrees to lose changes. */
  const [losing, setLosing] = useState<((lose: boolean) => void) | null>(null);
  /** A model belongs to the assistant that it was chosen for. */
  const nextModel = assistant === null || provider?.id === assistant ? model : null;
  const talk = useTalk(current);
  const wanted = { stage, ...skills };
  const preview = usePreview(text, current, wanted, `${talk.items.length} ${flow?.stages.map((s) => s.state)}`);
  const conversation = conversations?.find((c) => c.id === current);
  const mine = status !== null && status.conversation === current ? status.state : 'ended';
  const busy = mine === 'starting' || mine === 'working' || mine === 'waiting';

  /** The document that the running turn works on. */
  const place = busy ? workedOn(talk.items) : null;
  /** The document that the user did not want to see. */
  const [stayed, setStayed] = useState<Document | null>(null);
  useEffect(() => {
    setStayed(null);
    // Only when it moves on, so that the user can look elsewhere in the meantime.
    if (place !== null && follows) onView(place);
  }, [place]);
  useEffect(() => {
    if (mine === 'waiting') setTab('chat');
  }, [mine]);

  const refresh = useCallback(() => readConversations().then(setConversations, (e) => setProblem(messageOf(e))), []);
  useEffect(() => {
    readConversations().then(
      (all) => {
        setConversations(all);
        // The one that was used last.
        setCurrent(all[0]?.id ?? null);
        setAssistant(all[0]?.provider ?? null);
        setModel(all[0]?.model ?? null);
      },
      (e) => setProblem(messageOf(e)),
    );
  }, []);
  // Its title comes with the first prompt.
  useEffect(() => {
    if (conversation && !conversation.title && mine !== 'ended') void refresh();
  }, [conversation, mine, refresh]);

  const unsaved = status?.unsaved ?? [];
  /** Tells whether the work of the program may be lost, after asking if there is some. */
  const mayLose = async () => {
    if (unsaved.length === 0) return true;
    const agreed = await new Promise<boolean>((answer) => setLosing(() => answer));
    setLosing(null);
    return agreed;
  };
  const past = usePast(stampOf(current, talk.items));
  const { back, dialog } = useGoBack(past, mayLose, setProblem);
  const send = async (text: string) => {
    setProblem(null);
    // The program of another conversation ends.
    const discard = status !== null && status.conversation !== current;
    if (discard && !(await mayLose())) return false;
    try {
      let id = current;
      if (id === null) {
        if (!provider) return false;
        const made = await startConversation(provider.id, access, nextModel);
        setConversations((all) => [made, ...(all ?? [])]);
        id = made.id;
        setCurrent(id);
        // Chosen for one conversation, not for the next.
        setAccess('ask');
      }
      const prompt = crypto.randomUUID();
      try {
        await sendPrompt(id, prompt, text, wanted, discard);
      } catch (e) {
        if (!(e instanceof Refused) || e.code !== 'skills-missing') throw e;
        const reasons = e.message;
        const goOn = await new Promise<boolean>((answer) => setMissing({ reasons, answer }));
        setMissing(null);
        if (!goOn) return false;
        await sendPrompt(id, prompt, text, wanted, discard, true);
      }
      setSkills(NO_SKILLS);
      void refresh();
      return true;
    } catch (e) {
      setProblem(messageOf(e));
      return false;
    }
  };
  useEffect(() => {
    if (begin === null || conversations === null || providers === null) return;
    if (current !== null) {
      // Of an older project in the same place.
      setCurrent(null);
      return;
    }
    onBegun?.();
    if (provider?.state !== 'ready') setText(begin);
    else void send(begin).then((taken) => !taken && setText(begin));
    // Only once for what it begins with.
  }, [begin, conversations === null, providers === null, current]);
  const remove = async () => {
    if (current === null) return;
    const discard = status?.conversation === current;
    if (discard && !(await mayLose())) return;
    try {
      await deleteConversation(current, discard);
      setCurrent(null);
      await refresh();
    } catch (e) {
      setProblem(messageOf(e));
    }
  };
  const act = (work: Promise<void>) => void work.then(() => setProblem(null), (e) => setProblem(messageOf(e)));

  const work = conversation?.provider ?? provider?.id;
  useEffect(() => setModels(null), [work]);
  const loadModels = () => {
    if (models === null && work) readModels(work).then(setModels, (e) => setProblem(messageOf(e)));
  };
  const chosen = { access: conversation?.access ?? access, model: conversation ? conversation.model : nextModel };
  const change = (next: { access?: Access; model?: string }) => {
    // The next conversation begins with the model that was chosen last, but asks again.
    if (next.model) {
      setModel(next.model);
      setAssistant(work ?? null);
    }
    if (current === null) {
      if (next.access) setAccess(next.access);
      return;
    }
    changeConversation(current, next).then(
      (changed) => {
        setConversations((all) => all?.map((c) => (c.id === changed.id ? changed : c)) ?? null);
        setProblem(null);
      },
      (e) => setProblem(messageOf(e)),
    );
  };
  /** The one that runs when none was chosen, as far as it is known. */
  const usual = models?.find((m) => m.id === 'default' || m.id === talk.model)?.id;
  const modelItems: MenuItem[] = (models ?? []).map(({ id, name, about }) => ({
    label: name,
    title: about,
    checked: id === (chosen.model ?? usual),
    run: () => change({ model: id }),
  }));
  // A conversation stays with the assistant that it began with.
  const assistants: MenuItem[] =
    current === null && able.length > 1
      ? [
          { heading: 'Assistant' },
          ...able.map(({ id, name }) => ({
            label: name,
            checked: id === provider?.id,
            run: () => {
              if (id === provider?.id) return;
              setAssistant(id);
              setModel(null);
            },
          })),
          { heading: 'Model' },
        ]
      : [];
  const modelName =
    models?.find((m) => m.id === chosen.model && m.id !== 'default')?.name ??
    (chosen.model && chosen.model !== 'default' ? chosen.model : (talk.model ?? 'Default model'));
  const level = ACCESS.find((a) => a.id === chosen.access);

  const with_ = providers?.find((p) => p.id === work);
  const limit = fullest(talk.limits);
  const who = [with_?.name, talk.account ?? with_?.account, limit && limitWords(limit)].filter(Boolean).join(' · ');
  const usable = provider !== undefined || current !== null;
  return (
    <section className="card chat" aria-label="Chat">
      <Edge width={width} onWidth={onWidth} />
      <div className="heading">
        <MenuButton
          label={`Model: ${modelName}`}
          className="select model"
          items={[...assistants, ...(modelItems.length > 0 ? modelItems : [{ heading: 'Asking for the models…' }])]}
          onOpen={loadModels}
        >
          <Sparkles size={14} aria-hidden="true" />
          <span>{modelName}</span>
          <ChevronDown size={14} aria-hidden="true" />
        </MenuButton>
        <span className="space" />
        <button type="button" className="icon" aria-label="New conversation" title="New conversation" onClick={() => setCurrent(null)}>
          <Plus size={18} aria-hidden="true" />
        </button>
        {current !== null && <Remove key={current} disabled={busy} onRemove={() => void remove()} />}
        <button type="button" className="icon" aria-label="Hide the chat" title="Hide the chat" onClick={onClose}>
          <X size={18} aria-hidden="true" />
        </button>
      </div>
      <div className="which">
        <select
          className="select"
          aria-label="Conversation"
          value={current ?? ''}
          onChange={(e) => setCurrent(e.target.value || null)}
        >
          <option value="">New conversation</option>
          {conversations?.map((c) => (
            <option key={c.id} value={c.id}>
              {c.title || 'Conversation'}
            </option>
          ))}
        </select>
        <div className="switch" role="tablist" aria-label="What to show">
          {(['chat', 'usage'] as const).map((id) => (
            <button key={id} type="button" role="tab" aria-selected={tab === id} onClick={() => setTab(id)}>
              {id === 'chat' ? 'Chat' : 'Usage'}
            </button>
          ))}
        </div>
      </div>

      {tab === 'usage' && <UsagePanel talk={talk} />}
      {tab === 'chat' && flow && <Stages flow={flow} open={stage} onOpen={setStage} canAsk={usable && !busy} onAsk={(prompt) => void send(prompt)} warning={warningOf(limit)} />}

      {tab === 'chat' && (
        <Items key={current} items={talk.items} past={past} busy={status !== null && status.state !== 'ready'} onBack={back} working={busy && mine !== 'waiting'} starting={mine === 'starting'}>
          {(request, allow, reason) => current !== null && act(answerApproval(current, request, allow, reason))}
        </Items>
      )}
      {tab === 'chat' && talk.items.length === 0 && (
        <div className="hello">
          {usable ? (
            <>
              <p>Ask about this design, or say what to change.</p>
              {tools.kicadAi.state === 'missing' && (
                <p>
                  Without kicad-ai-mcp the assistant can read files and answer, but not change the design.{' '}
                  <button type="button" className="link" onClick={onSettings}>
                    Install it in the settings
                  </button>
                </p>
              )}
            </>
          ) : (
            list.providers && <ProviderList {...list} />
          )}
        </div>
      )}

      {problem && (
        <p className="quiet bad" role="alert">
          {problem}
        </p>
      )}
      {place !== null && place !== view && !follows && stayed !== place && (
        <div className="follow" role="status">
          <span>The assistant now works on the {place}.</span>
          <button type="button" className="button main" onClick={() => onView(place)}>
            Show the {place}
          </button>
          <button
            type="button"
            className="button"
            title="You can change this in the View menu"
            onClick={() => {
              onFollows(true);
              onView(place);
            }}
          >
            Always
          </button>
          <button type="button" className="icon" aria-label="Stay here" title="Stay here" onClick={() => setStayed(place)}>
            <X size={14} aria-hidden="true" />
          </button>
        </div>
      )}
      {unsaved.length > 0 && status?.conversation === current && (
        <p className="quiet unsaved" role="status">
          <span>Not saved yet: {unsaved.join(', ')}</span>
          <button
            type="button"
            className="button"
            disabled={busy}
            onClick={() => void send(`Save your changes to ${unsaved.join(', ')}.`)}
          >
            Save
          </button>
        </p>
      )}
      {talk.endedAt && <GoOn key={talk.endedAt.resetsAt} limit={talk.endedAt} disabled={busy} onGoOn={() => void send('Go on.')} />}
      {dialog}
      {missing && <MissingSkills reasons={missing.reasons} onAnswer={missing.answer} onSettings={onSettings} />}
      {losing && <Unsaved files={unsaved} onAnswer={losing} />}
      <Prompt
        text={text}
        onText={setText}
        attached={attached}
        onAttached={setAttached}
        offers={offers}
        skills={<SkillsChip preview={preview} chosen={skills} onChosen={setSkills} onSettings={onSettings} />}
        disabled={!usable}
        busy={busy}
        onSend={send}
        onStop={() => current !== null && act(interrupt(current))}
      >
        <MenuButton
          up
          label={`What it may do: ${level?.label}`}
          className="plain"
          items={ACCESS.map(({ id, label, title }) => ({ label, title, checked: id === chosen.access, run: () => change({ access: id }) }))}
        >
          <ShieldCheck size={14} aria-hidden="true" />
          {level?.label}
          <ChevronDown size={12} aria-hidden="true" />
        </MenuButton>
        <span className="who" title={who}>
          {limit ? `${limit.name}: ${limit.reached ? 'reached' : `${limit.used}%`}` : who}
        </span>
      </Prompt>
    </section>
  );
}

/** The document that the last plan, change or save of a turn was about. */
function workedOn(items: Item[]): Document | null {
  for (const item of items.toReversed()) {
    if (item.kind === 'prompt') return null;
    const place = item.kind === 'tool' ? placeOf(item.tool) : null;
    if (place) return place;
  }
  return null;
}

/** The left edge, which can be moved. */
function Edge({ width, onWidth }: { width: number; onWidth: (width: number) => void }) {
  const from = useRef<{ x: number; width: number }>(null);
  const change = (next: number) => {
    onWidth(within(next));
    writeCookie(WIDTH_COOKIE, String(within(next)));
  };
  return (
    <div
      className="edge"
      role="separator"
      tabIndex={0}
      aria-label="Width of the chat"
      aria-orientation="vertical"
      aria-valuenow={width}
      aria-valuemin={NARROWEST}
      aria-valuemax={WIDEST}
      onPointerDown={(e: PointerEvent<HTMLDivElement>) => {
        e.currentTarget.setPointerCapture(e.pointerId);
        from.current = { x: e.clientX, width };
      }}
      onPointerMove={(e) => from.current && change(from.current.width + from.current.x - e.clientX)}
      onPointerUp={() => (from.current = null)}
      onPointerCancel={() => (from.current = null)}
      onKeyDown={(e) => {
        const step = { ArrowLeft: 20, ArrowRight: -20 }[e.key];
        if (step) change(width + step);
      }}
    />
  );
}

/** Asks once more before it deletes. */
function Remove({ disabled, onRemove }: { disabled: boolean; onRemove: () => void }) {
  const [sure, setSure] = useState(false);
  if (sure) {
    return (
      <button
        type="button"
        className="button danger"
        autoFocus
        title="Deletes what Tamra kept. The assistant's program keeps its own history."
        onClick={onRemove}
        onBlur={() => setSure(false)}
      >
        Delete?
      </button>
    );
  }
  return (
    <button type="button" className="icon" disabled={disabled} aria-label="Delete" title="Delete" onClick={() => setSure(true)}>
      <Trash2 size={16} aria-hidden="true" />
    </button>
  );
}

interface ItemsProps {
  items: Item[];
  past: Kept[];
  /** Some assistant works on the project. */
  busy: boolean;
  onBack: (entry: number) => void;
  working: boolean;
  starting: boolean;
  children: (request: string, allow: boolean, reason?: string) => void;
}

function Items({ items, past, busy, onBack, working, starting, children: onAnswer }: ItemsProps) {
  const box = useRef<HTMLDivElement>(null);
  /** Whether the end is in sight, and so stays there. */
  const atEnd = useRef(true);
  useLayoutEffect(() => {
    if (atEnd.current && box.current) box.current.scrollTop = box.current.scrollHeight;
  }, [items, working]);
  if (items.length === 0) return null;
  return (
    <div
      ref={box}
      className="scroll talk"
      role="log"
      aria-label="Conversation"
      tabIndex={0}
      onScroll={({ currentTarget: t }) => (atEnd.current = t.scrollHeight - t.scrollTop - t.clientHeight < 40)}
    >
      {items.map((item) =>
        item.kind === 'changed' ? (
          <Changed key={item.key} item={item} past={past} busy={busy} onBack={onBack} />
        ) : (
          <One key={item.key} item={item} onAnswer={onAnswer} />
        ),
      )}
      {working && (
        <p className="working" role="status">
          <LoaderCircle size={14} className="turning" aria-hidden="true" />
          {starting ? 'Starting…' : 'Working…'}
        </p>
      )}
    </div>
  );
}

function One({ item, onAnswer }: { item: Exclude<Item, { kind: 'changed' }>; onAnswer: ItemsProps['children'] }) {
  switch (item.kind) {
    case 'prompt':
      return (
        <div className="prompt">
          <CircleUserRound size={18} aria-hidden="true" />
          <p>{item.text}</p>
          <time dateTime={new Date(item.time).toISOString()}>{whenOf(item.time)}</time>
        </div>
      );
    case 'skills':
      return <SkillsLine {...item} />;
    case 'text':
      return (
        <article className="said">
          <Answer text={item.text} />
          <CopyAnswer text={item.text} />
        </article>
      );
    case 'tool':
      return <ToolLine {...item} />;
    case 'approval':
      return item.state === 'waiting' ? (
        <Approval tool={item.tool} plan={item.plan} noWayBack={item.noWayBack} onAnswer={(allow, reason) => onAnswer(item.key.slice(1), allow, reason)} />
      ) : item.plan ? (
        <details className="settled">
          <summary>
            {SETTLED[item.state]}: {nameOf(item.tool)}
          </summary>
          <PlanView plan={item.plan} input={item.tool.input} />
        </details>
      ) : (
        <p className="settled">
          {SETTLED[item.state]}: {nameOf(item.tool)}
        </p>
      );
    case 'went': {
      const what = item.turns === 1 ? 'the last change' : `the last ${item.turns} changes`;
      return <p className="note">{item.again ? `You brought back ${what}.` : `You undid ${what}.`}</p>;
    }
    case 'note':
      return (
        <p className={item.bad ? 'note bad' : 'note'} role={item.bad ? 'alert' : undefined}>
          {item.text}
        </p>
      );
  }
}

function whenOf(ms: number): string {
  const at = new Date(ms);
  const time = at.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
  return at.toDateString() === new Date().toDateString() ? time : `${at.toLocaleDateString([], { day: 'numeric', month: 'short' })}, ${time}`;
}

function CopyAnswer({ text }: { text: string }) {
  const [copied, setCopied] = useState(false);
  const copy = async () => {
    await navigator.clipboard.writeText(text);
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1500);
  };
  return (
    <button type="button" className="icon" aria-label="Copy the answer" title="Copy the answer" onClick={() => void copy().catch(() => {})}>
      {copied ? <Check size={14} aria-hidden="true" /> : <Copy size={14} aria-hidden="true" />}
    </button>
  );
}

const SETTLED = {
  allowed: 'You allowed this',
  denied: 'You did not allow this',
  expired: 'Not allowed, because nobody answered',
  withdrawn: 'No longer needed',
} as const;

/** What a tool works with, for people. */
function Input({ tool }: { tool: Tool }) {
  const [command, content, diff, before, next] = ['command', 'content', 'diff', 'old_string', 'new_string'].map((k) => inputOf(tool, k));
  const written = content ?? diff;
  if (tool.kind === 'shell' && command) return <pre tabIndex={0}>{command}</pre>;
  if (tool.kind === 'write' && written !== null) {
    return (
      <>
        <p className="path">{tool.files.join(', ')}</p>
        <pre tabIndex={0}>{written}</pre>
      </>
    );
  }
  if (tool.kind === 'write' && before !== null && next !== null) {
    return (
      <>
        <p className="path">{tool.files.join(', ')}</p>
        <pre tabIndex={0} className="removed">{before}</pre>
        <pre tabIndex={0} className="added">{next}</pre>
      </>
    );
  }
  const text = JSON.stringify(tool.input, null, 2);
  return text === '{}' || text === 'null' || text === undefined ? null : <pre tabIndex={0}>{text}</pre>;
}

function ToolLine({ tool, ok, output }: Extract<Item, { kind: 'tool' }>) {
  const Icon = ok === null ? ChevronRight : ok ? CircleCheck : CircleAlert;
  return (
    <details className="tool-line" data-ok={ok}>
      <summary>
        <Icon size={14} aria-hidden="true" />
        <span>{nameOf(tool)}</span>
      </summary>
      <Input tool={tool} />
      {output && <pre tabIndex={0}>{output}</pre>}
    </details>
  );
}

interface ApprovalProps {
  tool: Tool;
  plan: Plan | undefined;
  noWayBack: string | undefined;
  onAnswer: (allow: boolean, reason?: string) => void;
}

function Approval({ tool, plan, noWayBack, onAnswer }: ApprovalProps) {
  const [reason, setReason] = useState('');
  const isMcp = typeof tool.kind === 'object';
  const question = questionOf(tool);
  // What a person has to judge stays in sight. The words for a machine do not.
  const input = <Input tool={tool} />;
  return (
    <div className="approval" role="group" aria-label="Waiting for you">
      <strong>{question.title}</strong>
      <p>{question.text}</p>
      {noWayBack && <p className="bad">There is no way back from this: Tamra could not keep the project as it is now. {noWayBack}</p>}
      {isMcp && tool.name.endsWith('_apply_plan') && !plan && (
        <p className="bad">Tamra did not see what this plan changes. If you are not sure, deny it and ask for a new plan.</p>
      )}
      {plan ? (
        <PlanView plan={plan} input={tool.input} />
      ) : isMcp ? (
        <details>
          <summary>Details</summary>
          <p className="path">{tool.name}</p>
          {input}
        </details>
      ) : (
        input
      )}
      <input
        type="text"
        className="field"
        placeholder="If not, why? (optional)"
        aria-label="Reason for not allowing it"
        value={reason}
        onChange={(e) => setReason(e.target.value)}
      />
      <div className="buttons">
        <button type="button" className="button" onClick={() => onAnswer(false, reason || undefined)}>
          Deny
        </button>
        <button type="button" className="button main" onClick={() => onAnswer(true)}>
          {question.yes}
        </button>
      </div>
    </div>
  );
}

interface PromptProps {
  text: string;
  onText: (text: string) => void;
  attached: Attachment[];
  onAttached: (attached: Attachment[]) => void;
  offers: Attachment[];
  /** What Tamra adds about skills. */
  skills: React.ReactNode;
  disabled: boolean;
  busy: boolean;
  /** Tells whether it was taken. */
  onSend: (text: string) => Promise<boolean>;
  onStop: () => void;
  children: React.ReactNode;
}

function Prompt({ text, onText, attached, onAttached, offers, skills, disabled, busy, onSend, onStop, children }: PromptProps) {
  const [sending, setSending] = useState(false);
  const send = async () => {
    if (disabled || busy || sending || !text.trim()) return;
    setSending(true);
    if (await onSend(withAttached(text, attached))) {
      onText('');
      onAttached([]);
    }
    setSending(false);
  };
  const onKeyDown = (e: KeyboardEvent) => {
    // An Enter that ends the choice of a character is not meant to send.
    if (e.key !== 'Enter' || e.shiftKey || e.nativeEvent.isComposing) return;
    e.preventDefault();
    void send();
  };
  return (
    <div className="ask">
      {!disabled && <Attached attached={attached} onAttached={onAttached} offers={offers}>{skills}</Attached>}
      <textarea
        rows={3}
        aria-label="Your message"
        placeholder={disabled ? 'Set up an assistant first' : 'Message (Shift+Enter for a new line)'}
        disabled={disabled}
        value={text}
        onChange={(e) => onText(e.target.value)}
        onKeyDown={onKeyDown}
      />
      <div className="under">
        {children}
        {busy ? (
          <button type="button" className="button main round" aria-label="Stop" title="Stop" onClick={onStop}>
            <Square size={14} aria-hidden="true" />
          </button>
        ) : (
          <button
            type="button"
            className="button main round"
            aria-label="Send"
            title="Send"
            disabled={disabled || sending || !text.trim()}
            onClick={() => void send()}
          >
            <ArrowUp size={16} aria-hidden="true" />
          </button>
        )}
      </div>
    </div>
  );
}

/** What the message is about, and what could be added to that. */
function Attached({ attached, onAttached, offers, children }: Pick<PromptProps, 'attached' | 'onAttached' | 'offers'> & { children: React.ReactNode }) {
  const [open, setOpen] = useState<string | null>(null);
  const left = offers.filter((offer) => !attached.some((a) => a.key === offer.key));
  const shown = attached.find((a) => a.key === open);
  return (
    <div className="attached" role="group" aria-label="What this is about">
      {attached.map((a) => (
        <span key={a.key} className="chip">
          <button type="button" title="Show what is sent" aria-expanded={a.key === open} onClick={() => setOpen(a.key === open ? null : a.key)}>
            {a.label}
          </button>
          <button type="button" aria-label={`Leave out ${a.label}`} onClick={() => onAttached(attached.filter((other) => other !== a))}>
            <X size={12} aria-hidden="true" />
          </button>
        </span>
      ))}
      {left.map((offer) => (
        <button key={offer.key} type="button" className="offer" title={`Add to the message: ${offer.text}`} onClick={() => onAttached([...attached, offer])}>
          <Plus size={12} aria-hidden="true" />
          <span>{offer.label}</span>
        </button>
      ))}
      {shown && <p>{shown.text}</p>}
      {children}
    </div>
  );
}
