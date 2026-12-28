import { ArrowUp, ChevronRight, CircleAlert, CircleCheck, LoaderCircle, Plus, Square, Trash2, X } from 'lucide-react';
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from 'react';
import {
  answerApproval,
  deleteConversation,
  interrupt,
  readConversations,
  sendPrompt,
  startConversation,
  type Access,
  type AgentStatus,
  type Conversation,
  type Item,
  type Plan,
  type Tool,
} from './agent';
import { Answer } from './Answer';
import type { Flow, Tools } from './api';
import { withAttached, type Attachment } from './attach';
import { readCookie, writeCookie } from './cookie';
import { PlanView } from './Plan';
import { ProviderList, useProviders } from './Providers';
import { Stages } from './Stages';
import { Unsaved } from './Unsaved';
import { useTalk } from './useTalk';

const messageOf = (error: unknown) => (error instanceof Error ? error.message : String(error));

const ACCESS: { id: Access; label: string; title: string }[] = [
  { id: 'ask', label: 'Ask before changes', title: 'Reads and plans freely, and waits for you before each change' },
  {
    id: 'edit',
    label: 'Edit the design',
    title: 'Makes a checkpoint, then changes and saves the design without asking. Waits for you before anything else',
  },
  { id: 'look', label: 'Only look', title: 'Can read and check the project, and change nothing' },
];

const WIDTH_COOKIE = 'tamra_chat';
const NARROWEST = 300;
const WIDEST = 720;
const within = (width: number) => Math.min(WIDEST, Math.max(NARROWEST, width));

/** How wide the chat is, as the user left it. */
export const savedChatWidth = () => within(Number(readCookie(WIDTH_COOKIE)) || 380);

interface Props {
  /** The conversation whose program runs, if one does. */
  status: AgentStatus | null;
  tools: Tools;
  flow?: Flow;
  /** What a message could be about: what is picked and what is on screen. */
  offers: Attachment[];
  width: number;
  onWidth: (width: number) => void;
  onSettings: () => void;
  onClose: () => void;
  /** Asked at once in a new conversation, or left in the field when nobody is there to ask. */
  begin?: string | null;
  onBegun?: () => void;
}

export function Chat({ status, tools, flow, offers, width, onWidth, onSettings, onClose, begin = null, onBegun }: Props) {
  const list = useProviders(true);
  const provider = list.providers?.find((p) => p.state === 'ready') ?? list.providers?.find((p) => p.state === 'unknown');
  const [conversations, setConversations] = useState<Conversation[] | null>(null);
  /** `null` for one that starts with the next prompt. */
  const [current, setCurrent] = useState<string | null>(null);
  const [access, setAccess] = useState<Access>('ask');
  /** What the user types. */
  const [text, setText] = useState('');
  const [attached, setAttached] = useState<Attachment[]>([]);
  const [problem, setProblem] = useState<string | null>(null);
  /** What waits until the user agrees to lose changes. */
  const [losing, setLosing] = useState<((lose: boolean) => void) | null>(null);
  const talk = useTalk(current);
  const conversation = conversations?.find((c) => c.id === current);
  const mine = status !== null && status.conversation === current ? status.state : 'ended';
  const busy = mine === 'starting' || mine === 'working' || mine === 'waiting';

  const refresh = useCallback(() => readConversations().then(setConversations, (e) => setProblem(messageOf(e))), []);
  useEffect(() => {
    readConversations().then(
      (all) => {
        setConversations(all);
        // The one that was used last.
        setCurrent(all[0]?.id ?? null);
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
  const send = async (text: string) => {
    setProblem(null);
    // The program of another conversation ends.
    const discard = status !== null && status.conversation !== current;
    if (discard && !(await mayLose())) return false;
    try {
      let id = current;
      if (id === null) {
        if (!provider) return false;
        const made = await startConversation(provider.id, access);
        setConversations((all) => [made, ...(all ?? [])]);
        id = made.id;
        setCurrent(id);
        // Chosen for one conversation, not for the next.
        setAccess('ask');
      }
      await sendPrompt(id, crypto.randomUUID(), text, discard);
      void refresh();
      return true;
    } catch (e) {
      setProblem(messageOf(e));
      return false;
    }
  };
  const providers = list.providers ?? (list.problem === null ? null : []);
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

  const who = [talk.model ?? provider?.name, talk.account ?? provider?.account].filter(Boolean).join(' · ');
  const usable = provider !== undefined || current !== null;
  return (
    <section className="card chat" aria-label="Chat">
      <Edge width={width} onWidth={onWidth} />
      <div className="heading">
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
        <button type="button" className="icon" aria-label="New conversation" title="New conversation" onClick={() => setCurrent(null)}>
          <Plus size={18} aria-hidden="true" />
        </button>
        {current !== null && <Remove key={current} disabled={busy} onRemove={() => void remove()} />}
        <button type="button" className="icon" aria-label="Hide the chat" title="Hide the chat" onClick={onClose}>
          <X size={18} aria-hidden="true" />
        </button>
      </div>

      {flow && <Stages flow={flow} canAsk={usable && !busy} onAsk={(prompt) => void send(prompt)} />}

      <Items key={current} items={talk.items} working={busy && mine !== 'waiting'} starting={mine === 'starting'}>
        {(request, allow, reason) => current !== null && act(answerApproval(current, request, allow, reason))}
      </Items>
      {talk.items.length === 0 && (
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
      {losing && <Unsaved files={unsaved} onAnswer={losing} />}
      <Prompt
        text={text}
        onText={setText}
        attached={attached}
        onAttached={setAttached}
        offers={offers}
        disabled={!usable}
        busy={busy}
        onSend={send}
        onStop={() => current !== null && act(interrupt(current))}
      >
        {current === null ? (
          <select
            className="plain"
            aria-label="What it may do"
            title={ACCESS.find((a) => a.id === access)?.title}
            value={access}
            onChange={(e) => setAccess(e.target.value as Access)}
          >
            {ACCESS.map(({ id, label }) => (
              <option key={id} value={id}>
                {label}
              </option>
            ))}
          </select>
        ) : (
          <span title={ACCESS.find((a) => a.id === conversation?.access)?.title}>
            {ACCESS.find((a) => a.id === conversation?.access)?.label}
          </span>
        )}
        <span className="who" title={who}>
          {who}
        </span>
      </Prompt>
    </section>
  );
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
        title="Deletes what Tamra kept. Claude Code keeps its own history."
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
  working: boolean;
  starting: boolean;
  children: (request: string, allow: boolean, reason?: string) => void;
}

function Items({ items, working, starting, children: onAnswer }: ItemsProps) {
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
      {items.map((item) => (
        <One key={item.key} item={item} onAnswer={onAnswer} />
      ))}
      {working && (
        <p className="working" role="status">
          <LoaderCircle size={14} className="turning" aria-hidden="true" />
          {starting ? 'Starting…' : 'Working…'}
        </p>
      )}
    </div>
  );
}

function One({ item, onAnswer }: { item: Item; onAnswer: ItemsProps['children'] }) {
  switch (item.kind) {
    case 'prompt':
      return <div className="prompt">{item.text}</div>;
    case 'text':
      return <Answer text={item.text} />;
    case 'tool':
      return <ToolLine {...item} />;
    case 'approval':
      return item.state === 'waiting' ? (
        <Approval tool={item.tool} plan={item.plan} onAnswer={(allow, reason) => onAnswer(item.key.slice(1), allow, reason)} />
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
    case 'note':
      return (
        <p className={item.bad ? 'note bad' : 'note'} role={item.bad ? 'alert' : undefined}>
          {item.text}
        </p>
      );
  }
}

const SETTLED = {
  allowed: 'You allowed this',
  denied: 'You did not allow this',
  expired: 'Not allowed, because nobody answered',
  withdrawn: 'No longer needed',
} as const;

const fileName = (path: string) => path.split(/[\\/]/).at(-1) ?? path;

function inputOf(tool: Tool, key: string): string | null {
  const value = typeof tool.input === 'object' && tool.input !== null ? (tool.input as Record<string, unknown>)[key] : null;
  return typeof value === 'string' ? value : null;
}

/** A tool call in a few words. */
function nameOf(tool: Tool): string {
  if (typeof tool.kind === 'object') return tool.name.replaceAll('_', ' ');
  const files = tool.files.map(fileName).filter((f) => f !== '.');
  switch (tool.kind) {
    case 'read': {
      const pattern = inputOf(tool, 'pattern');
      return pattern ? `Search ${pattern}` : `Read ${files.join(', ')}`;
    }
    case 'write':
      return `Write ${files.join(', ')}`;
    case 'shell':
      return inputOf(tool, 'description') ?? 'Run a command';
    case 'other':
      return tool.name;
  }
}

/** What a tool works with, for people. */
function Input({ tool }: { tool: Tool }) {
  const [command, content, before, next] = ['command', 'content', 'old_string', 'new_string'].map((k) => inputOf(tool, k));
  if (tool.kind === 'shell' && command) return <pre tabIndex={0}>{command}</pre>;
  if (tool.kind === 'write' && content !== null) {
    return (
      <>
        <p className="path">{tool.files.join(', ')}</p>
        <pre tabIndex={0}>{content}</pre>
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
  onAnswer: (allow: boolean, reason?: string) => void;
}

function Approval({ tool, plan, onAnswer }: ApprovalProps) {
  const [reason, setReason] = useState('');
  const isMcp = typeof tool.kind === 'object';
  return (
    <div className="approval" role="group" aria-label="Waiting for you">
      <strong>{plan ? 'Make this change?' : `${nameOf(tool)}?`}</strong>
      {typeof tool.kind === 'object' && (
        <p className="path">{[...tool.files.map(fileName), plan?.tool.replaceAll('_', ' ') ?? tool.kind.mcp].join(' · ')}</p>
      )}
      {isMcp && tool.name.endsWith('_apply_plan') && !plan && (
        <p className="bad">Tamra did not see what this plan changes. If you are not sure, deny it and ask for a new plan.</p>
      )}
      {plan ? <PlanView plan={plan} input={tool.input} /> : <Input tool={tool} />}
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
          Allow once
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
  disabled: boolean;
  busy: boolean;
  /** Tells whether it was taken. */
  onSend: (text: string) => Promise<boolean>;
  onStop: () => void;
  children: React.ReactNode;
}

function Prompt({ text, onText, attached, onAttached, offers, disabled, busy, onSend, onStop, children }: PromptProps) {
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
      {!disabled && <Attached attached={attached} onAttached={onAttached} offers={offers} />}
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
function Attached({ attached, onAttached, offers }: Pick<PromptProps, 'attached' | 'onAttached' | 'offers'>) {
  const [open, setOpen] = useState<string | null>(null);
  const left = offers.filter((offer) => !attached.some((a) => a.key === offer.key));
  if (attached.length + left.length === 0) return null;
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
    </div>
  );
}
