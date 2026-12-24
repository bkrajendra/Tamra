import { useState, type ReactNode } from 'react';
import type { BoardDetails, Layer, Part, SchematicDetails, Section, Sheet } from './api';
import { mm, partName, Rows } from './facts';
import { isSelected, type Selection } from './selection';
import { children } from './SheetList';

/** What to say where there are no details to show. */
function missing(section: Section<unknown>, failed: boolean): string {
  if (failed || (section.status.state === 'ready' && !section.details)) return 'The properties could not be read.';
  if (section.status.state === 'ready' || section.status.state === 'rendering') return 'Reading…';
  return 'Nothing to show.';
}

interface FindProps<T> {
  /** What is being looked for, such as "part". */
  thing: string;
  hint: string;
  items: T[];
  /** The texts an item is found by. */
  texts: (item: T) => string[];
  row: (item: T) => ReactNode;
}

/** A list with a box to search it. */
function Find<T>({ thing, hint, items, texts, row }: FindProps<T>) {
  const [filter, setFilter] = useState('');
  const wanted = filter.trim().toLowerCase();
  const found = wanted ? items.filter((i) => texts(i).some((t) => t.toLowerCase().includes(wanted))) : items;
  if (items.length === 0) return <p className="quiet">No {thing}s.</p>;
  return (
    <>
      <input
        type="search"
        className="filter"
        placeholder={`Find a ${thing}`}
        aria-label={`Find a ${thing} by ${hint}`}
        value={filter}
        onChange={(e) => setFilter(e.target.value)}
      />
      {found.length === 0 && <p className="quiet">No {thing} matches.</p>}
      <ul>{found.map(row)}</ul>
    </>
  );
}

interface Picking {
  selection: Selection | null;
  onPart: (part: Part) => void;
  onNet: (name: string) => void;
}

function Parts({ parts, selection, onPart }: { parts: Part[] } & Picking) {
  return (
    <Find
      thing="part"
      hint="reference, value, library or field"
      items={parts}
      texts={(p) => [p.reference, p.value, p.library, ...Object.values(p.fields)]}
      row={(p) => (
        <li key={p.id}>
          <button type="button" className="row" aria-pressed={isSelected(p, selection)} onClick={() => onPart(p)}>
            <span>{partName(p)}</span>
            <span className="number">{p.value}</span>
          </button>
        </li>
      )}
    />
  );
}

function Nets({ nets, selection, onNet }: { nets: string[] } & Picking) {
  if (nets.length === 0) return null;
  return (
    <details>
      <summary>Nets ({nets.length})</summary>
      <Find
        thing="net"
        hint="name"
        items={nets}
        texts={(name) => [name]}
        row={(name) => (
          <li key={name}>
            <button
              type="button"
              className="row"
              aria-pressed={selection?.kind === 'net' && selection.name === name}
              onClick={() => onNet(name)}
            >
              {name}
            </button>
          </li>
        )}
      />
    </details>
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

interface SheetProps extends Picking {
  read: { details: SchematicDetails | null; failed: boolean };
  section: Section<Sheet>;
  sheet: Sheet | undefined;
  onSheet: (id: string) => void;
}

export function SheetProperties({ read: { details, failed }, section, sheet, onSheet, ...picking }: SheetProps) {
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
      <Parts key={sheet.id} parts={held.parts} {...picking} />
      <Nets nets={details.nets} {...picking} />
    </Panel>
  );
}

interface BoardProps extends Picking {
  read: { details: BoardDetails | null; failed: boolean };
  section: Section<Layer>;
}

export function BoardProperties({ read: { details, failed }, section, ...picking }: BoardProps) {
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
          ['Nets', details.nets.length],
          ['Tracks', details.tracks.length],
          ['Vias', details.vias.length],
          ['Zones', details.zones],
        ]}
      />
      <h2>Parts ({details.parts.length})</h2>
      <Parts parts={details.parts} {...picking} />
      <Nets nets={details.nets} {...picking} />
    </Panel>
  );
}
