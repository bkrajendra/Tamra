import { Box, ChevronDown, Cpu, FileText, Funnel, Layers as LayersIcon, Search, Waypoints } from 'lucide-react';
import { useState, type ReactNode } from 'react';
import { makeScene, type BoardDetails, type Layer, type Part, type Project, type SchematicDetails, type Section, type Sheet, type SheetPage } from './api';
import { fieldNames } from './pages';
import { mm, packageOf, partName, Rows } from './facts';
import { MenuButton } from './Menu';
import { isSelected, type Selection } from './selection';
import { children } from './SheetList';

/** What to say where there are no details to show. */
function missing(section: Section<unknown>, failed: boolean): string {
  if (failed || (section.status.state === 'ready' && !section.details)) return 'The properties could not be read.';
  if (section.status.state === 'ready' || section.status.state === 'rendering') return 'Reading…';
  return 'Nothing to show.';
}

interface CardProps {
  title: string;
  icon: ReactNode;
  children: ReactNode;
  /** Whether it can be folded, and is so at first. */
  folded?: boolean;
}

/** A part of the side panel with a title. */
export function Card({ title, icon, children, folded }: CardProps) {
  const heading = (
    <h2>
      {icon}
      {title}
    </h2>
  );
  if (folded === undefined) {
    return (
      <section className="card" aria-label={title}>
        <div className="heading">{heading}</div>
        {children}
      </section>
    );
  }
  return (
    <details className="card" open={!folded}>
      <summary className="heading">
        {heading}
        <ChevronDown size={18} aria-hidden="true" />
      </summary>
      {children}
    </details>
  );
}

interface SearchProps {
  id?: string;
  thing: string;
  hint: string;
  value: string;
  onValue: (value: string) => void;
}

function SearchBox({ id, thing, hint, value, onValue }: SearchProps) {
  return (
    <label className="search">
      <Search size={16} aria-hidden="true" />
      <input
        id={id}
        type="search"
        placeholder={`Find a ${thing}…`}
        aria-label={`Find a ${thing} by ${hint}`}
        value={value}
        onChange={(e) => onValue(e.target.value)}
      />
    </label>
  );
}

const matches = (filter: string, texts: string[]) => {
  const wanted = filter.trim().toLowerCase();
  return !wanted || texts.some((t) => t.toLowerCase().includes(wanted));
};

interface Picking {
  selection: Selection | null;
  onPart: (part: Part) => void;
  onNet: (name: string) => void;
}

const FILTERS: { label: string; board: boolean; has: (part: Part) => boolean }[] = [
  { label: 'All parts', board: false, has: () => true },
  { label: 'On the front', board: true, has: (p) => p.layer === 'F.Cu' },
  { label: 'On the back', board: true, has: (p) => p.layer === 'B.Cu' },
  { label: 'Not fitted', board: false, has: (p) => p.notFitted },
];

/** The id of the box that finds a part, for the commands that go there. */
export const FIND_PART = 'find-part';

function Parts({ parts, selection, onPart }: { parts: Part[] } & Picking) {
  const [text, setText] = useState('');
  const [only, setOnly] = useState(0);
  const kept = FILTERS[only]?.has ?? (() => true);
  const found = parts.filter(
    (p) => kept(p) && matches(text, [p.reference, p.value, p.library, ...Object.values(p.fields)]),
  );
  const onBoard = parts.some((p) => p.layer !== null);
  const count = found.length === parts.length ? parts.length : `${found.length} of ${parts.length}`;
  return (
    <Card title={`Parts (${count})`} icon={<Cpu size={18} aria-hidden="true" />}>
      <div className="find">
        <SearchBox id={FIND_PART} thing="part" hint="reference, value, library or field" value={text} onValue={setText} />
        <MenuButton
          end
          label={`Filter: ${FILTERS[only]?.label}`}
          className={only === 0 ? 'icon' : 'icon on'}
          items={FILTERS.flatMap((f, i) =>
            f.board && !onBoard ? [] : [{ label: f.label, checked: i === only, run: () => setOnly(i) }],
          )}
        >
          <Funnel size={18} aria-hidden="true" />
        </MenuButton>
      </div>
      {found.length === 0 ? (
        <p className="quiet">{parts.length === 0 ? 'No parts.' : 'No part matches.'}</p>
      ) : (
        <div className="table">
          <table>
            <thead>
              <tr>
                <th scope="col">Ref</th>
                <th scope="col">Value</th>
                <th scope="col">Package</th>
              </tr>
            </thead>
            <tbody>
              {found.map((p) => {
                const { short, full } = packageOf(p);
                return (
                  <tr key={p.id} data-picked={isSelected(p, selection)} onClick={() => onPart(p)}>
                    <td>
                      <button type="button" aria-pressed={isSelected(p, selection)}>
                        {partName(p)}
                      </button>
                    </td>
                    <td title={p.value}>{p.value}</td>
                    <td title={full}>{short}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}
    </Card>
  );
}

function Nets({ nets, selection, onNet }: { nets: string[] } & Picking) {
  const [text, setText] = useState('');
  if (nets.length === 0) return null;
  const found = nets.filter((name) => matches(text, [name]));
  return (
    <Card title={`Nets (${nets.length})`} icon={<Waypoints size={18} aria-hidden="true" />} folded>
      <div className="find">
        <SearchBox thing="net" hint="name" value={text} onValue={setText} />
      </div>
      {found.length === 0 && <p className="quiet">No net matches.</p>}
      <ul className="nets">
        {found.map((name) => (
          <li key={name}>
            <button
              type="button"
              className="row"
              aria-pressed={selection?.kind === 'net' && selection.name === name}
              onClick={() => onNet(name)}
            >
              <span>{name}</span>
            </button>
          </li>
        ))}
      </ul>
    </Card>
  );
}

interface SheetProps extends Picking {
  read: { details: SchematicDetails | null; failed: boolean };
  section: Section<Sheet>;
  sheet: Sheet | undefined;
  onSheet: (id: string) => void;
  /** Its page settings, where they can be changed. */
  page: SheetPage | null;
  onPage: (file: string) => void;
}

export function SheetProperties({ read: { details, failed }, section, sheet, onSheet, page, onPage, ...picking }: SheetProps) {
  const held = sheet && details?.sheets[sheet.id];
  const icon = <FileText size={18} aria-hidden="true" />;
  if (!sheet || !held) {
    return (
      <Card title="Sheet properties" icon={icon}>
        <p className="quiet">{missing(section, failed)}</p>
      </Card>
    );
  }
  const below = children(section.items, sheet);
  return (
    <>
      <Card title="Sheet properties" icon={icon}>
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
            ['Own settings', page?.own.length ? fieldNames(page.own) : null],
          ]}
        />
        {page && (
          <div className="page-actions">
            {page.behind && <p className="quiet">This sheet does not have the project's page settings yet.</p>}
            <button type="button" className="button" onClick={() => onPage(sheet.file)}>
              Page settings…
            </button>
          </div>
        )}
      </Card>
      {below.length > 0 && (
        <Card title={`Sheets on this sheet (${below.length})`} icon={<LayersIcon size={18} aria-hidden="true" />} folded={false}>
          <ul>
            {below.map((s) => (
              <li key={s.id}>
                <button type="button" className="row" onClick={() => onSheet(s.id)}>
                  <span className="page">{s.page}</span>
                  <span>{s.name}</span>
                </button>
              </li>
            ))}
          </ul>
        </Card>
      )}
      <Parts key={sheet.id} parts={held.parts} {...picking} />
      <Nets nets={details.nets} {...picking} />
    </>
  );
}

interface BoardProps extends Picking {
  read: { details: BoardDetails | null; failed: boolean };
  section: Section<Layer>;
  /** Comes after the board's figures. */
  children?: ReactNode;
}

export function BoardProperties({ read: { details, failed }, section, children, ...picking }: BoardProps) {
  const icon = <Cpu size={18} aria-hidden="true" />;
  if (!details) {
    return (
      <Card title="Board properties" icon={icon}>
        <p className="quiet">{missing(section, failed)}</p>
      </Card>
    );
  }
  return (
    <>
      <Card title="Board properties" icon={icon}>
        <Rows
          rows={[
            ['Size', details.sizeMm ? `${mm(details.sizeMm[0])} × ${mm(details.sizeMm[1])} mm` : 'No outline'],
            ['Thickness', details.thicknessMm === null ? null : `${mm(details.thicknessMm)} mm`],
            ['Copper layers', details.copperLayers],
            ['Finish', details.finish],
            ['Nets', details.nets.length],
            ['Tracks', details.tracks.length],
            ['Vias', details.vias.length],
            ['Zones', details.zones],
          ]}
        />
      </Card>
      {children}
      <Stackup layers={details.stackup} drawn={section.items} />
      <Parts parts={details.parts} {...picking} />
      <Nets nets={details.nets} {...picking} />
    </>
  );
}

const thickness = (value: number) => (value < 0.1 ? `${mm(value * 1000)} µm` : `${mm(value)} mm`);

function Stackup({ layers, drawn }: { layers: BoardDetails['stackup']; drawn: Layer[] }) {
  if (layers.length === 0) return null;
  const known = new Map(drawn.map((l) => [l.id, l]));
  return (
    <Card title="Board stackup" icon={<LayersIcon size={18} aria-hidden="true" />} folded={false}>
      <ol className="stackup">
        {layers.map(({ name, copper, thicknessMm }, i) => (
          <li key={i} data-copper={copper}>
            <span className="swatch" style={{ backgroundColor: known.get(name)?.color ?? undefined }} />
            <span>{known.get(name)?.name ?? name}</span>
            <span className="number">{thickness(thicknessMm)}</span>
          </li>
        ))}
      </ol>
    </Card>
  );
}

/** How the 3D view was made, and what is missing in it. */
export function SceneProperties({ project: { scene, exporter } }: { project: Project }) {
  const { shown, failed, making } = scene;
  const [refused, setRefused] = useState(false);
  const problem = refused ? 'The 3D export could not be started.' : failed?.message;
  const status = making ? 'Being made…' : !shown ? 'Not made' : shown.current ? 'Complete' : 'Out of date';
  const files = shown?.missingModels ?? [];
  return (
    <Card title="3D model" icon={<Box size={18} aria-hidden="true" />}>
      <Rows
        rows={[
          ['Source', exporter.state === 'available' ? `${exporter.name} (GLB)` : null],
          ['Status', status],
          ['Made in', shown && `${(shown.exportMs / 1000).toFixed(1)} s`],
          ['Missing', shown && (files.length === 0 ? 'None' : `${files.length} ${files.length === 1 ? 'model' : 'models'}`)],
        ]}
      />
      {problem && !making && (
        <p className="quiet bad" role="alert">
          {problem}
        </p>
      )}
      {files.length > 0 && (
        <details>
          <summary>Models KiCad did not find</summary>
          <ul className="missing">
            {files.map((file) => (
              <li key={file} title={file}>
                {file.split(/[\\/]/).at(-1)}
              </li>
            ))}
          </ul>
        </details>
      )}
      {shown && (
        <button
          type="button"
          className="button"
          disabled={making || exporter.state !== 'available'}
          onClick={() =>
            void makeScene().then(
              () => setRefused(false),
              () => setRefused(true),
            )
          }
        >
          Make again
        </button>
      )}
    </Card>
  );
}
