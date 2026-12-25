import { ArrowRight, Cpu, Spline, Waypoints, X } from 'lucide-react';
import type { ReactNode } from 'react';
import type { Part, Pin, Sheet } from './api';
import { facts, mm, partName, Rows, type Row } from './facts';
import { trackLength } from './geometry';
import { isSelected, netBoxOnBoard, netBoxOnSheet, partBox, partsOf, selectPart, type Documents, type Selection } from './selection';
import type { Show } from './Workspace';

interface Props {
  selection: Selection;
  net: string | null;
  view: 'schematic' | 'board';
  documents: Documents;
  sheets: Sheet[];
  onSelect: (selection: Selection | null) => void;
  onShow: Show;
}

/** What is known of the picked part or net, and the way to it in the other view. */
export function Selected(props: Props) {
  const { selection, onSelect } = props;
  const title = selection.kind === 'net' ? `Net ${selection.name}` : partTitle(props);
  return (
    <section className="card selected" aria-labelledby="selected-heading">
      <div className="heading">
        <h2 id="selected-heading">
          {selection.kind === 'net' ? <Waypoints size={18} aria-hidden="true" /> : <Cpu size={18} aria-hidden="true" />}
          {title}
        </h2>
        <button type="button" className="icon" aria-label="Clear the selection" title="Clear (Esc)" onClick={() => onSelect(null)}>
          <X size={16} aria-hidden="true" />
        </button>
      </div>
      {selection.kind === 'net' ? <NetFacts {...props} name={selection.name} /> : <PartFacts {...props} />}
    </section>
  );
}

const found = ({ selection, documents }: Props) => ({
  symbols: partsOf(documents.schematic).filter(({ part }) => isSelected(part, selection)),
  footprints: documents.board?.parts.filter((p) => isSelected(p, selection)) ?? [],
});

function partTitle(props: Props): string {
  const { symbols, footprints } = found(props);
  const part = props.view === 'board' ? (footprints[0] ?? symbols[0]?.part) : (symbols[0]?.part ?? footprints[0]);
  return part ? `${part.reference || 'No reference'} ${part.value}` : 'Part';
}

function Jump({ children, onClick }: { children: ReactNode; onClick: () => void }) {
  return (
    <li>
      <button type="button" className="row" onClick={onClick}>
        {children}
      </button>
    </li>
  );
}

/** Goes to the picked part or net in one of the views. */
function Go({ to, children, onClick }: { to: 'schematic' | 'board'; children: ReactNode; onClick: () => void }) {
  const Icon = to === 'board' ? Cpu : Spline;
  return (
    <li>
      <button type="button" className="button go" onClick={onClick}>
        <Icon size={16} aria-hidden="true" />
        <span>{children}</span>
        <ArrowRight size={16} aria-hidden="true" />
      </button>
    </li>
  );
}

function PartFacts(props: Props) {
  const { selection, net, view, documents, sheets, onSelect, onShow } = props;
  const { symbols, footprints } = found(props);
  if (symbols.length + footprints.length === 0) return <p className="quiet">It is no longer in the project.</p>;
  const symbolParts = symbols.map((s) => s.part);
  const [here, there] = view === 'board' ? [footprints, symbolParts] : [symbolParts, footprints];
  const parts = here.length > 0 ? here : there;
  const nets = (parts === footprints ? documents.board : documents.schematic)?.nets ?? [];
  const pins = parts.flatMap((p) => p.pins);
  const number = selection.kind === 'part' ? selection.pin : null;
  const pin = pins.find((p) => p.number === number);
  const nameOf = (id: string) => sheets.find((s) => s.id === id)?.name ?? 'another sheet';
  return (
    <>
      {pin && <Rows rows={pinFacts(pin, net)} />}
      {parts[0] && <Rows rows={facts(parts[0])} />}
      <ul className="ways">
        {symbols.map(({ sheet, part }) => (
          <Go key={sheet + part.id} to="schematic" onClick={() => onShow({ view: 'schematic', sheet, box: partBox(part), room: 5 })}>
            Show {partName(part)} on sheet {nameOf(sheet)}
          </Go>
        ))}
        {footprints.length === 1 &&
          footprints.map((part) => (
            <Go key={part.id} to="board" onClick={() => onShow({ view: 'board', box: partBox(part), room: 5 })}>
              Show {partName(part)} on the PCB
            </Go>
          ))}
      </ul>
      {footprints.length > 1 && <p className="quiet">More than one footprint is linked to this symbol.</p>}
      {footprints.length === 0 && documents.board && <p className="quiet">No footprint on the PCB is linked to it.</p>}
      {symbols.length === 0 && documents.schematic && <p className="quiet">No symbol in the schematic is linked to it.</p>}
      {pins.length > 0 && (
        <details open={pins.length <= 16}>
          <summary>
            {parts === footprints ? 'Pads' : 'Pins'} ({pins.length})
          </summary>
          <ul>
            {parts.flatMap((part) =>
              part.pins.map((p, i) => (
                <li key={`${part.id} ${i}`} className="pin">
                  <button
                    type="button"
                    aria-pressed={p.number !== '' && p.number === number}
                    onClick={() => onSelect(selectPart(part, p))}
                  >
                    {[p.number, p.name].filter(Boolean).join(' ') || 'No number'}
                  </button>
                  <NetButton name={p.net === null ? undefined : nets[p.net]} onSelect={onSelect} />
                </li>
              )),
            )}
          </ul>
        </details>
      )}
    </>
  );
}

function NetButton({ name, onSelect }: { name: string | undefined; onSelect: Props['onSelect'] }) {
  if (name === undefined) return <span className="number">No net</span>;
  return (
    <button type="button" className="number" title={`Pick net ${name}`} onClick={() => onSelect({ kind: 'net', name })}>
      {name}
    </button>
  );
}

function pinFacts(pin: Pin, net: string | null): Row[] {
  return [
    [pin.pad ? 'Pad' : 'Pin', [pin.number, pin.name].filter(Boolean).join(' ')],
    ['Net', net ?? 'None known'],
    ['Pad size', pin.pad && `${mm(pin.pad.sizeMm[0])} × ${mm(pin.pad.sizeMm[1])} mm`],
    ['Pad layers', pin.pad && pin.pad.layers.join(', ')],
  ];
}

function NetFacts({ name, documents: { schematic, board }, sheets, onSelect, onShow }: Props & { name: string }) {
  const onBoard = board?.nets.indexOf(name) ?? -1;
  const inSchematic = schematic?.nets.indexOf(name) ?? -1;
  const tracks = board?.tracks.filter((t) => t.net === onBoard) ?? [];
  const connected = (parts: Part[], net: number) =>
    parts.flatMap((part) => part.pins.filter((p) => p.net === net).map((pin) => ({ part, pin })));
  const pads = board ? connected(board.parts, onBoard) : [];
  const pins = schematic && inSchematic >= 0 ? connected(partsOf(schematic).map((p) => p.part), inSchematic) : pads;
  const on = sheets.flatMap((sheet) => {
    const held = schematic?.sheets[sheet.id];
    const box = held && inSchematic >= 0 ? netBoxOnSheet(held, inSchematic) : null;
    return box ? [{ sheet, box }] : [];
  });
  return (
    <>
      {board && onBoard >= 0 && (
        <Rows
          rows={[
            ['Pads', pads.length],
            ['Track length', `${mm(tracks.reduce((sum, t) => sum + trackLength(t), 0))} mm`],
            ['Vias', board.vias.filter((v) => v.net === onBoard).length],
            ['Layers', [...new Set(tracks.map((t) => t.layer))].join(', ')],
          ]}
        />
      )}
      <ul className="ways">
        {on.map(({ sheet, box }) => (
          <Go key={sheet.id} to="schematic" onClick={() => onShow({ view: 'schematic', sheet: sheet.id, box, room: 1.4 })}>
            Show on sheet {sheet.name}
          </Go>
        ))}
        {board && onBoard >= 0 && (
          <Go to="board" onClick={() => onShow({ view: 'board', box: netBoxOnBoard(board, onBoard), room: 1.4 })}>
            Show on the PCB
          </Go>
        )}
      </ul>
      {schematic && on.length === 0 && <p className="quiet">The schematic has no net of this name.</p>}
      {board && onBoard < 0 && <p className="quiet">The PCB has no net of this name.</p>}
      <details open={pins.length <= 16}>
        <summary>Pins ({pins.length})</summary>
        <ul>
          {pins.map(({ part, pin }, i) => (
            <Jump key={i} onClick={() => onSelect(selectPart(part, pin))}>
              {part.reference} pin {[pin.number, pin.name].filter(Boolean).join(' ')}
            </Jump>
          ))}
        </ul>
      </details>
    </>
  );
}
