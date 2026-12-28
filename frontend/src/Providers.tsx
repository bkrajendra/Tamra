import { Check, CircleAlert, CircleCheck, CircleDashed, Copy, ExternalLink, RefreshCw } from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import { readProviders, signIn, type Provider } from './agent';
import { changeSettings, type Host } from './api';
import { stateOf as stateOfTool, TOOLS } from './tools';

const messageOf = (error: unknown) => (error instanceof Error ? error.message : String(error));

/** The programs to talk to. Asked for again when the user comes back to the page, maybe from signing in. */
export function useProviders(wanted: boolean) {
  const [providers, setProviders] = useState<Provider[] | null>(null);
  const [checking, setChecking] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const check = useCallback(() => {
    setChecking(true);
    readProviders()
      .then(
        (found) => {
          setProviders(found);
          setProblem(null);
        },
        (e) => setProblem(messageOf(e)),
      )
      .finally(() => setChecking(false));
  }, []);
  const settled = providers?.some((p) => p.state === 'ready') ?? false;
  useEffect(() => {
    if (wanted) check();
  }, [wanted, check]);
  useEffect(() => {
    if (!wanted || settled) return;
    window.addEventListener('focus', check);
    return () => window.removeEventListener('focus', check);
  }, [wanted, settled, check]);
  return { providers, checking, problem, check };
}

function stateOf({ state, version, account }: Provider): string {
  switch (state) {
    case 'missing':
      return 'Not found';
    case 'signedOut':
      return 'Not signed in';
    case 'unknown':
      return version ?? 'Sign-in unknown';
    case 'ready':
      return [version, account].filter(Boolean).join(' · ') || 'Ready';
  }
}

const ICONS = { missing: CircleDashed, signedOut: CircleAlert, unknown: CircleAlert, ready: CircleCheck };

/** Each program with its state, and the way to install it or sign in. */
export function ProviderList({ providers, checking, problem, check }: ReturnType<typeof useProviders>) {
  return (
    <div className="tool-list">
      <ul>
        {(providers ?? []).map((provider) => (
          <Item key={provider.id} provider={provider} />
        ))}
      </ul>
      {providers?.length === 0 && <p>This Tamra knows no program to talk to.</p>}
      <div className="again">
        <button type="button" className="button" disabled={checking} onClick={check}>
          <RefreshCw size={16} aria-hidden="true" />
          {checking ? 'Checking…' : 'Check again'}
        </button>
        {problem && (
          <span className="quiet bad" role="alert">
            {problem}
          </span>
        )}
      </div>
    </div>
  );
}

function Item({ provider }: { provider: Provider }) {
  const { id, name, state, home, signIn: command } = provider;
  const [answer, setAnswer] = useState<{ good: boolean; text: string } | null>(null);
  const Icon = ICONS[state];
  const start = () =>
    signIn(id).then(
      () => setAnswer({ good: true, text: 'Finish signing in in the terminal window, then come back here.' }),
      (e) => setAnswer({ good: false, text: messageOf(e) }),
    );
  return (
    <li data-state={state === 'ready' ? 'ready' : 'partial'}>
      <Icon size={20} className="state" aria-hidden="true" />
      <div>
        <strong>{name}</strong>
        <p>Runs on this computer with your own account</p>
      </div>
      <div className="now">
        <span>{stateOf(provider)}</span>
        {state === 'missing' && (
          <a className="button main" href={home} target="_blank" rel="noopener noreferrer">
            Get it
            <ExternalLink size={14} aria-hidden="true" />
          </a>
        )}
        {(state === 'signedOut' || state === 'unknown') && (
          <button type="button" className="button main" onClick={() => void start()}>
            Sign in…
          </button>
        )}
      </div>
      <div className="more">
        {state === 'signedOut' && (
          <p>
            Opens a terminal window that runs <code>{command}</code>. Tamra sees neither your password nor any code.
            {id === 'claude' && ' The sign-in of the Claude desktop app does not count here.'}
            {id === 'codex' && ' The sign-in of the Codex app counts here too.'}
          </p>
        )}
        {answer && state !== 'ready' && (
          <p className={answer.good ? '' : 'bad'} role={answer.good ? 'status' : 'alert'}>
            {answer.text}
          </p>
        )}
      </div>
    </li>
  );
}

/** The part of the settings about the chat. */
export function ChatSettings({ host }: { host: Host }) {
  const { settings } = host;
  const list = useProviders(settings.chat);
  return (
    <section className="update-settings">
      <label>
        <input
          type="checkbox"
          checked={settings.chat}
          onChange={(e) => void changeSettings({ chat: e.target.checked }).catch(() => {})}
        />
        Show the chat beside an open project
      </label>
      <p className="quiet-text">
        You type in Tamra, and Claude Code or Codex on this computer does the work. It asks before each change unless you allow more. Prompts and what
        it reads of the project go to the maker of the assistant that you choose.
      </p>
      {settings.chat && (
        <>
          <ProviderList {...list} />
          {list.providers && <CopyReport text={reportOf(host, list.providers)} />}
        </>
      )}
    </section>
  );
}

/** For a bug report. Holds no prompts, no account names and no address of a project. */
function reportOf({ version, build, tools }: Host, providers: Provider[]): string {
  const lines = [`Tamra ${version}${build ? ` (${build.slice(0, 7)})` : ''}`, `Browser: ${navigator.userAgent}`];
  for (const { id, name } of TOOLS) lines.push(`${name}: ${stateOfTool(id, tools[id])}`);
  for (const { name, state, version: its, account, program, problem } of providers) {
    lines.push(`${name}: ${[state, its, account, program].filter(Boolean).join(', ')}`);
    if (problem) lines.push(`  Last error: ${problem}`);
  }
  return lines.join('\n');
}

function CopyReport({ text }: { text: string }) {
  const [copied, setCopied] = useState(false);
  const copy = async () => {
    await navigator.clipboard.writeText(text);
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1500);
  };
  return (
    <details className="report">
      <summary>Details for a bug report</summary>
      <pre tabIndex={0}>{text}</pre>
      <button type="button" className="button" onClick={() => void copy().catch(() => {})}>
        {copied ? <Check size={16} aria-hidden="true" /> : <Copy size={16} aria-hidden="true" />}
        {copied ? 'Copied' : 'Copy'}
      </button>
    </details>
  );
}

/** The part of the first start about the assistants. None of them is needed. */
export function ChatSetup() {
  const list = useProviders(true);
  return (
    <section aria-labelledby="assistants-heading">
      <h2 id="assistants-heading">AI assistants</h2>
      <p className="quiet">To design by chat, you need one of these and kicad-ai-mcp. Without them, Tamra shows your designs.</p>
      <ProviderList {...list} />
    </section>
  );
}
