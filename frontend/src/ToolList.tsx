import { CircleAlert, CircleCheck, CircleDashed, ExternalLink, LoaderCircle, RefreshCw } from 'lucide-react';
import { useId, useState, type FormEvent, type ReactNode } from 'react';
import { changeSettings, checkTools, installTool, setLive, type Client, type Settings, type Tools } from './api';
import { KICAD_10_LIMITS, stateOf, TOOLS, type Tool } from './tools';

interface Props {
  tools: Tools;
  settings: Settings;
}

const messageOf = (error: unknown) => (error instanceof Error ? error.message : String(error));

/** The programs that Tamra works with, and how to get the ones that are missing. */
export function ToolList({ tools, settings }: Props) {
  const [refused, setRefused] = useState<string | null>(null);
  return (
    <div className="tool-list">
      <ul>
        {TOOLS.map((tool) => (
          <Item key={tool.id} tool={tool} tools={tools} settings={settings} />
        ))}
      </ul>
      <div className="again">
        <button
          type="button"
          className="button"
          disabled={tools.checking}
          onClick={() => checkTools().then(() => setRefused(null), (e) => setRefused(messageOf(e)))}
        >
          <RefreshCw size={16} aria-hidden="true" />
          {tools.checking ? 'Checking…' : 'Check again'}
        </button>
        {refused && (
          <span className="quiet bad" role="alert">
            {refused}
          </span>
        )}
      </div>
    </div>
  );
}

const Out = ({ to, className, children }: { to: string; className?: string; children: ReactNode }) => (
  <a href={to} className={className} target="_blank" rel="noopener noreferrer">
    {children}
  </a>
);

function Item({ tool, tools, settings }: { tool: Tool } & Props) {
  const { id, name, need, what } = tool;
  const found = tools[id];
  const [open, setOpen] = useState(false);
  const panel = useId();
  const install = tools.install?.tool === id ? tools.install : null;
  const running = install?.state === 'running';
  const Icon = running || found.state === 'searching' ? LoaderCircle : found.state === 'ready' ? CircleCheck : need === 'Required' ? CircleAlert : CircleDashed;
  const kicad = id === 'kicad';
  const partial = found.state === 'ready' && found.partial;
  const label = kicad
    ? 'Locate…'
    : id === 'pcbparts'
      ? 'Connect…'
      : found.state === 'ready'
        ? 'Update…'
        : 'Install…';
  return (
    <li data-state={running ? 'searching' : partial ? 'partial' : found.state} data-need={need}>
      <Icon size={20} className="state" aria-hidden="true" />
      <div>
        <strong>{name}</strong> <span className="need">{need}</span>
        <p>{what}</p>
      </div>
      <div className="now">
        <span title={found.state === 'ready' ? (found.path ?? undefined) : undefined}>
          {running ? 'Installing…' : stateOf(id, found)}
        </span>
        {kicad && (found.state === 'missing' || partial) && (
          <Out to="https://www.kicad.org/download/" className={partial ? 'button' : 'button main'}>
            Get KiCad 11
            <ExternalLink size={14} aria-hidden="true" />
          </Out>
        )}
        {!running && !(id === 'pcbparts' && found.state === 'ready') && found.state !== 'searching' && (
          <button type="button" className="button" aria-expanded={open} aria-controls={panel} onClick={() => setOpen(!open)}>
            {label}
          </button>
        )}
      </div>
      <div className="more" id={panel}>
        {partial && <p className="warn">{KICAD_10_LIMITS}</p>}
        {open && !running && (kicad ? <KicadPlace settings={settings} /> : <Install tool={tool} tools={tools} onStarted={() => setOpen(false)} />)}
        {id === 'kicadAi' && found.state === 'ready' && <Live on={tools.live} />}
        {install && <Progress install={install} />}
      </div>
    </li>
  );
}

/** For a KiCad that is not where Tamra looks. */
function KicadPlace({ settings }: { settings: Settings }) {
  const [path, setPath] = useState(settings.kicadCli ?? '');
  const [answer, setAnswer] = useState<{ good: boolean; text: string } | null>(null);
  const save = (e: FormEvent) => {
    e.preventDefault();
    changeSettings({ kicadCli: path }).then(
      () => setAnswer({ good: true, text: 'Saved. A project that is open keeps the KiCad it was opened with.' }),
      (error) => setAnswer({ good: false, text: messageOf(error) }),
    );
  };
  return (
    <form onSubmit={save}>
      <label>
        Folder that KiCad is installed in, or its kicad-cli program. Leave it empty to let Tamra search.
        <input type="text" className="field" spellCheck={false} value={path} onChange={(e) => setPath(e.target.value)} />
      </label>
      <button type="submit" className="button">
        Save
      </button>
      {answer && (
        <p className={answer.good ? '' : 'bad'} role={answer.good ? 'status' : 'alert'}>
          {answer.text}
        </p>
      )}
    </form>
  );
}

const CLIENTS: { id: Client; name: string }[] = [
  { id: 'claudeCode', name: 'Claude Code' },
  { id: 'claudeDesktop', name: 'Claude Desktop' },
];

/** Says what an installation does before it is started. */
const EFFECTS = {
  kicadAi: [
    'Downloads the newest thingsvu-tools from GitHub and checks its checksum.',
    'Puts kicad-ai-mcp in your user folder, and its plugin into KiCad 11 if you have it.',
    'Has it show its changes in Tamra. You can turn that off here later.',
  ],
  freerouting: [
    'Uses the Freerouting on this computer if there is one. Otherwise downloads it from GitHub and checks its checksum.',
    'Also downloads a Java runtime if one is needed.',
    'Routes a small test board to see that it works. All of this can take a few minutes.',
  ],
  pcbparts: [
    'Adds the address of the online service pcbparts.dev to Claude Code. Nothing is installed.',
    'The values and packages that your assistant searches for are sent to that service.',
  ],
} as const;

const BY_HAND = {
  kicadAi: 'https://github.com/bkrajendra/thingsvu-tools#readme',
  freerouting: 'https://github.com/bkrajendra/thingsvu-tools#readme',
  pcbparts: 'https://github.com/Averyy/pcbparts-mcp#readme',
} as const;

function Install({ tool, tools, onStarted }: { tool: Tool; tools: Tools; onStarted: () => void }) {
  const [without, setWithout] = useState<Client[]>([]);
  const [refused, setRefused] = useState<string | null>(null);
  if (tool.id === 'kicad') return null;
  const { id } = tool;
  const { assistants } = tools;
  const clients = CLIENTS.map((c) => c.id).filter((c) => assistants[c] && !without.includes(c));
  const blocked =
    tools.install?.state === 'running'
      ? 'Another installation is running.'
      : id === 'freerouting' && tools.kicadAi.state !== 'ready'
        ? 'Only kicad-ai-mcp uses it, so install that first.'
        : id === 'pcbparts' && !assistants.claudeCode
          ? 'Claude Code was not found on this computer.'
          : null;
  const start = () =>
    installTool(id === 'kicadAi' ? { tool: id, clients } : { tool: id }).then(onStarted, (e) => setRefused(messageOf(e)));
  return (
    <>
      <ul className="effects">
        {EFFECTS[id].map((text) => (
          <li key={text}>{text}</li>
        ))}
      </ul>
      {id === 'kicadAi' && (
        <fieldset>
          <legend>Add it to</legend>
          {CLIENTS.map((c) => (
            <label key={c.id}>
              <input
                type="checkbox"
                disabled={!assistants[c.id]}
                checked={clients.includes(c.id)}
                onChange={(e) => setWithout(e.target.checked ? without.filter((w) => w !== c.id) : [...without, c.id])}
              />
              {c.name}
              {!assistants[c.id] && ' (not found)'}
            </label>
          ))}
        </fieldset>
      )}
      {id === 'pcbparts' && (
        <p>In Claude Desktop, add https://pcbparts.dev/mcp yourself under Settings, Connectors, Add custom connector.</p>
      )}
      <div className="start">
        <button type="button" className="button main" disabled={blocked !== null} onClick={start}>
          {id === 'pcbparts' ? 'Add to Claude Code' : tools[id].state === 'ready' ? 'Update' : 'Install'}
        </button>
        <Out to={BY_HAND[id]}>Set it up by hand</Out>
      </div>
      {(refused ?? blocked) && <p className={refused ? 'bad' : ''}>{refused ?? blocked}</p>}
    </>
  );
}

function Live({ on }: { on: boolean }) {
  const [answer, setAnswer] = useState<{ good: boolean; text: string } | null>(null);
  const change = (next: boolean) =>
    setLive(next).then(
      () => setAnswer({ good: true, text: 'Restart your assistant for this to take effect.' }),
      (e) => setAnswer({ good: false, text: messageOf(e) }),
    );
  return (
    <>
      <label>
        <input type="checkbox" checked={on} onChange={(e) => void change(e.target.checked)} />
        Show its changes in Tamra at once
      </label>
      {answer && (
        <p className={answer.good ? '' : 'bad'} role={answer.good ? 'status' : 'alert'}>
          {answer.text}
        </p>
      )}
    </>
  );
}

function Progress({ install }: { install: NonNullable<Tools['install']> }) {
  const { state, log, message } = install;
  return (
    <div className="progress">
      <p role={state === 'failed' ? 'alert' : 'status'} className={state === 'failed' ? 'bad' : ''}>
        {state === 'running' && (log.at(-1) ?? 'Starting…')}
        {state === 'failed' && `This did not work. ${message}`}
        {state === 'done' && 'Done. Restart your AI assistant so that it finds the new tools.'}
      </p>
      {log.length > 0 && (
        <details>
          <summary>What the installer wrote</summary>
          <pre tabIndex={0}>{log.join('\n')}</pre>
        </details>
      )}
    </div>
  );
}
