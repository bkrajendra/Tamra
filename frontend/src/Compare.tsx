import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import {
  pastAsset,
  readChanges,
  readDrawings,
  type Changes,
  type Connections,
  type CopperChange,
  type Drawings,
  type PartChange,
  type Place,
  type Property,
} from './agent';
import type { Layer, Project, ViewBox } from './api';
import { Canvas, type Camera, type Focus, type Picture } from './Canvas';
import type { Controls } from './controls';
import { Dialog } from './Dialog';

type Side = 'before' | 'after' | 'both';

/** Something of the list that was clicked: where it is, and in which state. */
interface Mark {
  place: Place;
  side: 'before' | 'after';
}

/** What can be drawn: a sheet, or some layers of the board. */
interface View {
  id: string;
  name: string;
  layers: string[] | null;
  changed: boolean;
}

const PX_PER_MM = 96 / 25.4;
const SIDES: [Side, string][] = [
  ['before', 'Before'],
  ['after', 'After'],
  ['both', 'Both'],
];
const NOTHING = () => {};

interface Props {
  /** Where its two states are kept, such as `agent/history/5`. */
  of: string;
  title?: string;
  onClose: () => void;
}

/** What changed: the lists first, and the drawings before and after beside them. */
export function Compare({ of, title = 'What changed', onClose }: Props) {
  const [changes, setChanges] = useState<Changes | null>(null);
  const [drawings, setDrawings] = useState<Drawings | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [undrawn, setUndrawn] = useState<string | null>(null);
  const [mark, setMark] = useState<Mark | null>(null);
  useEffect(() => {
    let current = true;
    const messageOf = (e: unknown) => (e instanceof Error ? e.message : String(e));
    const draw = () =>
      readDrawings(of).then(
        (all) => current && setDrawings(all),
        (e) => current && setUndrawn(messageOf(e)),
      );
    readChanges(of).then(
      (all) => {
        if (!current) return;
        setChanges(all);
        void draw();
      },
      (e) => current && setProblem(messageOf(e)),
    );
    return () => {
      current = false;
    };
  }, [of]);
  return (
    <Dialog title={title} className="compare" onClose={onClose}>
      {problem ? (
        <p className="bad" role="alert">
          {problem}
        </p>
      ) : !changes ? (
        <p role="status">Comparing the design before and after…</p>
      ) : (
        <div className="compare-body">
          <div className="compare-lists">
            <Lists changes={changes} mark={mark} onMark={setMark} />
          </div>
          {drawings ? (
            <Drawn of={of} drawings={drawings} mark={mark} />
          ) : (
            <p className="compare-wait" role={undrawn ? 'alert' : 'status'}>
              {undrawn ?? 'KiCad is drawing both…'}
            </p>
          )}
        </div>
      )}
    </Dialog>
  );
}

interface ListsProps {
  changes: Changes;
  mark: Mark | null;
  onMark: (mark: Mark) => void;
}

function Lists({ changes, mark, onMark }: ListsProps) {
  const { schematic, board, settings, problems } = changes;
  const nameOf = (sheet: string) => changes.sheets[sheet] ?? 'a sheet';
  const go = (place: Place, side: Mark['side'], children: ReactNode) => (
    <button
      type="button"
      className="plain"
      aria-pressed={mark?.place === place}
      onClick={() => onMark({ place, side })}
      title="Show it in the drawing"
    >
      {children}
    </button>
  );
  const same = schematic?.connections && isEmpty(schematic.connections) && schematic.parts.length === 0;
  return (
    <>
      {problems.map((text) => (
        <p key={text} className="warn">
          {text}
        </p>
      ))}
      {!schematic && !board && settings.length === 0 && problems.length === 0 && (
        <p>The design is the same. Only other files changed, such as notes.</p>
      )}
      {schematic && (
        <section>
          <h3>Schematic</h3>
          {same && <p>The circuit is the same. It is only drawn differently.</p>}
          {schematic.connections ? (
            <ConnectionList of={schematic.connections} go={go} />
          ) : (
            <p className="warn">The connections could not be compared, because KiCad gave no netlist.</p>
          )}
          <PartList parts={schematic.parts} go={go} />
          {schematic.sheetsAdded.length > 0 && <p>New sheets: {schematic.sheetsAdded.map(nameOf).join(', ')}</p>}
          {schematic.sheetsRemoved.length > 0 && <p>Removed sheets: {schematic.sheetsRemoved.map(nameOf).join(', ')}</p>}
          {schematic.drawing.length > 0 && (
            <details>
              <summary>Drawing only</summary>
              <ul>
                {schematic.drawing.map((d) => (
                  <li key={d.sheet}>
                    <b>{nameOf(d.sheet)}</b>{' '}
                    {[
                      d.symbols.length > 0 && `moved ${d.symbols.join(', ')}`,
                      d.wires > 0 && count(d.wires, 'wire'),
                      d.labels > 0 && count(d.labels, 'label'),
                      ...d.page.map(words),
                    ]
                      .filter(Boolean)
                      .join('; ')}
                  </li>
                ))}
              </ul>
            </details>
          )}
        </section>
      )}
      {board && (
        <section>
          <h3>Board</h3>
          <Properties all={board.board} />
          <ConnectionList of={board.connections} go={go} />
          <PartList parts={board.parts} go={go} />
          {board.moved.length > 0 && (
            <>
              <h4>Moved parts</h4>
              <ul>
                {board.moved.map((m) => (
                  <li key={m.id}>
                    {go(
                      m.place,
                      'after',
                      <>
                        <b>{m.reference}</b>{' '}
                        {[
                          m.distanceMm >= 0.01 && `${round(m.distanceMm)} mm`,
                          Math.abs(m.turnedDeg) > 0.01 && `turned ${round(m.turnedDeg)}°`,
                          m.side && `now on ${m.side === 'B.Cu' ? 'the back' : 'the front'}`,
                        ]
                          .filter(Boolean)
                          .join(', ')}
                      </>,
                    )}
                  </li>
                ))}
              </ul>
            </>
          )}
          {board.copper.length > 0 && (
            <>
              <h4>Copper by net</h4>
              <ul>
                {board.copper.map((c) => (
                  <li key={c.net}>
                    <b>{c.net || 'No net'}</b> {copperWords(c)}
                  </li>
                ))}
              </ul>
            </>
          )}
        </section>
      )}
      {settings.length > 0 && (
        <section>
          <h3>Rules and settings</h3>
          <Properties all={settings.map((s) => ({ ...s, property: settingName(s.property) }))} />
        </section>
      )}
    </>
  );
}

type Go = (place: Place, side: Mark['side'], children: ReactNode) => ReactNode;

function ConnectionList({ of, go }: { of: Connections; go: Go }) {
  if (isEmpty(of)) return null;
  const net = (name: string | null) => (name === null ? 'nothing' : name);
  return (
    <>
      <h4>Connections</h4>
      <ul>
        {of.pins.map((p) => (
          <li key={`${p.part}/${p.number}`}>
            {go(
              p.place,
              'after',
              <>
                <b>
                  {p.reference}.{p.number}
                </b>
                {p.name && ` (${p.name})`} {net(p.before)} → {net(p.after)}
              </>,
            )}
          </li>
        ))}
        {of.renamed.map((r) => (
          <li key={`renamed ${r.before}`}>
            Net <b>{r.before}</b> is now <b>{r.after}</b>
          </li>
        ))}
        {of.added.map((n) => (
          <li key={`added ${n.name}`}>
            New net <b>{n.name}</b>: {some(n.pins)}
          </li>
        ))}
        {of.removed.map((n) => (
          <li key={`removed ${n.name}`}>
            Net <b>{n.name}</b> is gone: {some(n.pins)}
          </li>
        ))}
      </ul>
    </>
  );
}

function PartList({ parts, go }: { parts: PartChange[]; go: Go }) {
  if (parts.length === 0) return null;
  return (
    <>
      <h4>Parts</h4>
      <ul>
        {parts.map((p) => (
          <li key={p.id}>
            {go(
              p.place,
              p.what === 'removed' ? 'before' : 'after',
              <>
                <b>{p.reference}</b>{' '}
                {p.what === 'added' ? `added, ${p.value}` : p.what === 'removed' ? `removed, ${p.value}` : p.changes?.map(words).join('; ')}
              </>,
            )}
          </li>
        ))}
      </ul>
    </>
  );
}

function Properties({ all }: { all: Property[] }) {
  if (all.length === 0) return null;
  return (
    <ul>
      {all.map((c) => (
        <li key={c.property}>{words(c)}</li>
      ))}
    </ul>
  );
}

interface DrawnProps {
  of: string;
  drawings: Drawings;
  mark: Mark | null;
}

function Drawn({ of, drawings, mark }: DrawnProps) {
  const views = useMemo(() => viewsOf(drawings), [drawings]);
  const [chosen, setChosen] = useState<string | null>(null);
  const [side, setSide] = useState<Side>('after');
  const [split, setSplit] = useState(50);
  const [camera, setCamera] = useState<Camera | undefined>();
  const [focus, setFocus] = useState<Focus | null>(null);
  const controls = useRef<Controls>(null);
  const [seen, setSeen] = useState(mark);
  const onFocused = useCallback(() => setFocus(null), []);
  if (mark !== seen) {
    // A click in the list shows the place, in the state that has it.
    setSeen(mark);
    if (mark) {
      const [x, y] = mark.place.atMm;
      setChosen(mark.place.sheet ?? (mark.place.layer === 'B.Cu' ? 'back' : 'front'));
      setSide(side === 'both' ? 'both' : mark.side);
      setFocus({ box: [x - 8, y - 8, x + 8, y + 8], room: 3 });
    }
  }
  const view = views.find((v) => v.id === chosen) ?? views.find((v) => v.changed) ?? views[0];
  if (!view) return <p className="compare-wait">There is nothing to draw.</p>;
  const [before, after] = [picturesOf(of, drawings.before, view), picturesOf(of, drawings.after, view)];
  // Where a state does not have it, the other one is all there is to see.
  const shown: Side = !before.area ? 'after' : !after.area ? 'before' : side;
  const main = shown === 'after' ? after : before;
  const circle = mark && (mark.place.sheet ?? (mark.place.layer === 'B.Cu' ? 'back' : 'front')) === view.id && (
    <circle className="compare-mark" cx={mark.place.atMm[0]} cy={mark.place.atMm[1]} r={6} />
  );
  const canvas = { className: view.layers ? 'board' : 'schematic', onPick: NOTHING, onOpen: NOTHING, tool: 'pan' as const, grid: false };
  return (
    <div className="compare-drawing">
      <div className="compare-bar">
        <select aria-label="What to draw" value={view.id} onChange={(e) => (setChosen(e.target.value), setCamera(undefined))}>
          {views.map((v) => (
            <option key={v.id} value={v.id}>
              {v.name}
              {v.changed ? ' (changed)' : ''}
            </option>
          ))}
        </select>
        <div className="segments" role="group" aria-label="State">
          {SIDES.map(([id, name]) => (
            <button
              key={id}
              type="button"
              aria-pressed={shown === id}
              disabled={(id !== 'after' && !before.area) || (id !== 'before' && !after.area)}
              onClick={() => setSide(id)}
            >
              {name}
            </button>
          ))}
        </div>
        <button type="button" className="button" onClick={() => controls.current?.fit()}>
          Fit
        </button>
      </div>
      <div className="compare-stage">
        <Canvas
          {...canvas}
          key={view.id}
          pictures={main.pictures}
          area={main.area}
          label={`${view.name}, ${shown === 'after' ? 'after' : 'before'}`}
          overlay={shown === mark?.side || shown === 'both' ? circle : null}
          focus={focus}
          onFocused={onFocused}
          camera={camera}
          onCamera={setCamera}
          controls={controls}
        />
        {shown === 'both' && camera && before.area && after.area && (
          <div className="compare-over" style={{ clipPath: `inset(0 0 0 ${split}%)` }} inert>
            <Canvas
              {...canvas}
              pictures={after.pictures}
              area={after.area}
              label={`${view.name}, after`}
              overlay={circle}
              focus={null}
              onFocused={NOTHING}
              camera={beside(camera, before.area, after.area)}
              onCamera={NOTHING}
              controls={null}
            />
          </div>
        )}
        {shown === 'both' && <div className="compare-line" style={{ left: `${split}%` }} />}
      </div>
      {shown === 'both' && (
        <label className="compare-split">
          Before
          <input type="range" min={0} max={100} value={split} aria-label="Where before ends and after begins" onChange={(e) => setSplit(Number(e.target.value))} />
          After
        </label>
      )}
    </div>
  );
}

/** The camera that shows the second area at the same places as `camera` does the first. */
function beside(camera: Camera, first: ViewBox, second: ViewBox): Camera {
  const px = PX_PER_MM * camera.scale;
  return { scale: camera.scale, x: camera.x + (second[0] - first[0]) * px, y: camera.y + (second[1] - first[1]) * px };
}

/** The sheets, both sides of the board, and each of its layers. */
function viewsOf({ before, after }: Drawings): View[] {
  const states = [before, after].filter((p) => p !== null);
  const sheets = new Map(states.flatMap((p) => p.schematic.items).map((s) => [s.id, s.name]));
  const layers = new Map(states.flatMap((p) => p.board.items).map((l) => [l.id, l.name]));
  const assetOf = (project: Project | null, id: string) =>
    (project?.schematic.items.find((s) => s.id === id) ?? project?.board.items.find((l) => l.id === id))?.asset;
  const differs = (id: string) => assetOf(before, id) !== assetOf(after, id);
  const board = (id: string, name: string, wanted: string[]): View => {
    const there = wanted.filter((l) => layers.has(l));
    return { id, name, layers: there, changed: there.some(differs) };
  };
  return [
    ...[...sheets].map(([id, name]) => ({ id, name: `Sheet ${name}`, layers: null, changed: differs(id) })),
    ...(layers.size > 0
      ? [
          board('front', 'Board, front', ['F.Cu', 'F.Mask', 'F.SilkS', 'Edge.Cuts']),
          board('back', 'Board, back', ['B.Cu', 'B.Mask', 'B.SilkS', 'Edge.Cuts']),
          ...[...layers].filter(([id]) => id !== 'Edge.Cuts').map(([id, name]) => ({
            ...board(id, `Layer ${name}`, [id, 'Edge.Cuts']),
            // KiCad draws the drilled holes on every layer, so a moved part changes all of them.
            changed: false,
          })),
        ]
      : []),
  ];
}

function picturesOf(of: string, project: Project | null, view: View): { pictures: Picture[]; area: ViewBox | null } {
  const items = view.layers
    ? view.layers.map((id) => project?.board.items.find((l: Layer) => l.id === id))
    : [project?.schematic.items.find((s) => s.id === view.id)];
  const drawn = items.filter((i) => i !== undefined).filter((i) => i.asset !== null);
  return {
    pictures: drawn.map((i) => ({ id: i.id, src: pastAsset(of, i.asset ?? ''), label: i.name })),
    area: drawn[0]?.viewBox ?? null,
  };
}

/** `board.design_settings.rules.min_track_width` as people would say it. */
const settingName = (place: string) => place.replace(/^board\.design_settings\.(rules\.)?/, '').replace(/[._]+/g, ' ');
const isEmpty = (c: Connections) => c.pins.length + c.added.length + c.removed.length + c.renamed.length === 0;
const round = (value: number) => Number(value.toFixed(2)).toString();
const count = (n: number, what: string) => `${n} ${what}${n === 1 ? '' : 's'}`;
const some = (pins: string[]) => (pins.length > 8 ? `${pins.slice(0, 8).join(', ')} and ${pins.length - 8} more` : pins.join(', '));
const words = (c: Property) => `${c.property}: ${c.before ?? 'none'} → ${c.after ?? 'none'}`;

function copperWords(c: CopperChange): string {
  const both = (added: number, removed: number, what: string) =>
    added + removed > 0 && [added > 0 && `${added} new`, removed > 0 && `${removed} gone`].filter(Boolean).join(' and ') + ` ${what}`;
  const from = (a: number, b: number, unit: string) => Math.abs(a - b) >= 0.01 && `${round(a)} → ${round(b)} ${unit}`;
  return [
    both(c.tracksAdded, c.tracksRemoved, 'tracks'),
    both(c.viasAdded, c.viasRemoved, 'vias'),
    from(c.lengthBeforeMm, c.lengthAfterMm, 'mm long'),
    from(c.areaBeforeMm2, c.areaAfterMm2, 'mm² filled'),
  ]
    .filter(Boolean)
    .join(', ');
}
