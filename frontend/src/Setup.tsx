import { Check, LoaderCircle } from 'lucide-react';
import type { Settings, Tools } from './api';
import { Logo } from './Logo';
import { ChatSetup } from './Providers';
import { ToolList } from './ToolList';
import { shortVersion, TOOLS } from './tools';

/** What is shown while the tools are looked for. `tools` is missing until the server has answered. */
export function Splash({ tools }: { tools: Tools | null }) {
  const left = tools && TOOLS.find(({ id }) => tools[id].state === 'searching');
  const found = TOOLS.flatMap(({ id, name }) => {
    const tool = tools?.[id];
    return tool?.state === 'ready' ? [[name, tool.version && shortVersion(tool.version)].filter(Boolean).join(' ')] : [];
  });
  return (
    <main className="splash">
      <Logo size={96} />
      <h1>Tamra</h1>
      <p role="status">
        {(left || !tools) && <LoaderCircle size={16} className="turning" aria-hidden="true" />}
        {left ? `Looking for ${left.name}…` : tools ? 'Ready' : 'Starting…'}
      </p>
      <ul>
        {found.map((text) => (
          <li key={text}>
            <Check size={14} aria-hidden="true" />
            {text}
          </li>
        ))}
      </ul>
    </main>
  );
}

interface Props {
  tools: Tools;
  settings: Settings;
  onDone: () => void;
}

/** What is shown at the first start. */
export function Setup({ tools, settings, onDone }: Props) {
  const ready = tools.kicad.state === 'ready';
  return (
    <main className="welcome setup">
      <section className="card" aria-labelledby="setup-heading">
        <div className="brand">
          <Logo size={48} />
          <div>
            <h1 id="setup-heading">Welcome to Tamra</h1>
            <p>
              {ready
                ? 'KiCad is here, so Tamra can show your designs. The rest is for working with an AI assistant.'
                : 'Tamra needs KiCad to show your designs. The rest is for working with an AI assistant.'}
            </p>
          </div>
        </div>
        <ToolList tools={tools} settings={settings} />
        <ChatSetup />
        <div className="finish">
          <span className="quiet">You can come back to this in the settings.</span>
          <button type="button" className={ready ? 'button main' : 'button'} onClick={onDone}>
            {ready ? 'Continue' : 'Skip for now'}
          </button>
        </div>
      </section>
    </main>
  );
}
