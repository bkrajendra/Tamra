import { useEffect, useState, type ReactNode } from 'react';
import {
  readDetails,
  type BoardDetails,
  type Layer,
  type Part,
  type SchematicDetails,
  type Section,
  type Sheet,
} from './api';
import { children } from './SheetList';

const RETRY_MS = 2000;

type Row = [name: string, value: ReactNode];

/** What the document held when its drawings were made. The last known stays until newer is read. */
function useDetails<T>(id: string | null): { details: T | null; failed: boolean } {
  const [read, setRead] = useState<{ id: string; details: T | null } | null>(null);
  useEffect(() => {
    if (!id) return;
    let done = false;
    let timer: number | undefined;
    const load = () =>
      readDetails<T>(id)
        .then((details) => !done && setRead({ id, details }))
        .catch(() => {
          if (done) return;
          setRead({ id, details: null });
          timer = window.setTimeout(load, RETRY_MS);
        });
    void load();
    return () => {
      done = true;
      window.clearTimeout(timer);
    };
  }, [id]);
  if (!id) return { details: null, failed: false };
  return { details: read?.details ?? null, failed: read?.id === id && read.details === null };
}

/** What to say where there are no details to show. */
function missing(section: Section<unknown>, failed: boolean): string {
  if (failed || (section.status.state === 'ready' && !section.details)) return 'The properties could not be read.';
  if (section.status.state === 'ready' || section.status.state === 'rendering') return 'Reading…';
  return 'Nothing to show.';
}

const mm = (value: number) => Number(value.toFixed(3)).toString();

function Rows({ rows }: { rows: Row[] }) {
  return (
    <dl>
      {rows
        .filter(([, value]) => value !== '' && value !== null)
        .map(([name, value]) => (
          <div key={name}>
            <dt>{name}</dt>
            <dd>{value}</dd>
          </div>
        ))}
    </dl>
  );
}

function facts(part: Part): Row[] {
  return [
    ['Side', part.layer === null ? null : part.layer === 'B.Cu' ? 'Back' : 'Front'],
    [part.layer === null ? 'Symbol' : 'Footprint', part.library],
    ['Position', `${mm(part.atMm[0])}, ${mm(part.atMm[1])} mm`],
    ['Rotation', `${mm(part.rotationDeg)}°`],
    ['Fitted', part.notFitted ? 'No' : null],
    ...Object.entries(part.fields),
  ];
}

const unitLetter = (unit: number) => (unit <= 26 ? String.fromCharCode(64 + unit) : ` unit ${unit}`);

function Parts({ parts }: { parts: Part[] }) {
  const [filter, setFilter] = useState('');
  const wanted = filter.trim().toLowerCase();
  const found = wanted
    ? parts.filter((p) => [p.reference, p.value, p.library, ...Object.values(p.fields)].some((text) => text.toLowerCase().includes(wanted)))
    : parts;
  if (parts.length === 0) return <p className="quiet">No parts.</p>;
  return (
    <>
      <input
        type="search"
        className="filter"
        placeholder="Find a part"
        aria-label="Find a part by reference, value, library or field"
        value={filter}
        onChange={(e) => setFilter(e.target.value)}
      />
      {found.length === 0 && <p className="quiet">No part matches.</p>}
      <ul>
        {found.map((p) => (
          <li key={p.id}>
            <details className="part">
              <summary>
                <span>
                  {p.reference || 'No reference'}
                  {p.unit !== null && unitLetter(p.unit)}
                </span>
                <span className="number">{p.value}</span>
              </summary>
              <Rows rows={facts(p)} />
            </details>
          </li>
        ))}
      </ul>
    </>
  );
}

function Panel({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="properties" aria-labelledby="properties-heading">
      <h2 id="properties-heading">{title}</h2>
      {children}
    </section>
  );
}

interface SheetProps {
  section: Section<Sheet>;
  sheet: Sheet | undefined;
  onSheet: (id: string) => void;
}

export function SheetProperties({ section, sheet, onSheet }: SheetProps) {
  const { details, failed } = useDetails<SchematicDetails>(section.details);
  const held = sheet && details?.sheets[sheet.id];
  if (!sheet || !held) {
    return (
      <Panel title="Sheet">
        <p className="quiet">{missing(section, failed)}</p>
      </Panel>
    );
  }
  const below = children(section.items, sheet);
  return (
    <Panel title={`Sheet ${sheet.name}`}>
      <Rows
        rows={[
          ['Title', held.title],
          ['Revision', held.revision],
          ['Date', held.date],
          ['Company', held.company],
          ['Comments', held.comments.join('\n')],
          ['File', sheet.file],
          ['Page', sheet.page],
          ['Paper', held.paper],
        ]}
      />
      {below.length > 0 && (
        <>
          <h2>Sheets on this sheet ({below.length})</h2>
          <ul>
            {below.map((s) => (
              <li key={s.id}>
                <button type="button" className="row" onClick={() => onSheet(s.id)}>
                  <span>{s.name}</span>
                  <span className="number">{s.page}</span>
                </button>
              </li>
            ))}
          </ul>
        </>
      )}
      <h2>Parts ({held.parts.length})</h2>
      <Parts key={sheet.id} parts={held.parts} />
    </Panel>
  );
}

export function BoardProperties({ section }: { section: Section<Layer> }) {
  const { details, failed } = useDetails<BoardDetails>(section.details);
  if (!details) {
    return (
      <Panel title="Board">
        <p className="quiet">{missing(section, failed)}</p>
      </Panel>
    );
  }
  return (
    <Panel title="Board">
      <Rows
        rows={[
          ['Size', details.sizeMm ? `${mm(details.sizeMm[0])} × ${mm(details.sizeMm[1])} mm` : 'No outline'],
          ['Thickness', details.thicknessMm === null ? null : `${mm(details.thicknessMm)} mm`],
          ['Copper layers', details.copperLayers],
          ['Nets', details.nets],
          ['Tracks', details.tracks],
          ['Vias', details.vias],
          ['Zones', details.zones],
        ]}
      />
      <h2>Parts ({details.parts.length})</h2>
      <Parts parts={details.parts} />
    </Panel>
  );
}
