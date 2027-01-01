import type { ReviewFinding, ReviewPlace } from './agent';
import type { Finding, Part, Sheet } from './api';
import { mm, partName } from './facts';
import { isSelected, partsOf, type Documents, type Selection } from './selection';

/** Something in the project that a message is about. */
export interface Attachment {
  key: string;
  label: string;
  /** What the assistant gets, word for word. */
  text: string;
}

const MOST_PINS = 40;

const at = (part: Part) => `${mm(part.atMm[0])}, ${mm(part.atMm[1])} mm`;

function ofPart(selection: Extract<Selection, { kind: 'part' }>, net: string | null, { schematic, board }: Documents, sheets: Sheet[]) {
  const symbols = partsOf(schematic).filter(({ part }) => isSelected(part, selection));
  const footprints = board?.parts.filter((p) => isSelected(p, selection)) ?? [];
  const part = symbols[0]?.part ?? footprints[0];
  if (!part) return null;
  const pin = [...symbols.map((s) => s.part), ...footprints].flatMap((p) => p.pins).find((p) => p.number === selection.pin);
  const name = part.reference || 'a part without a reference';
  const places = [
    ...symbols.map((s) => `${partName(s.part)} is on sheet ${sheets.find((on) => on.id === s.sheet)?.name ?? '?'} at ${at(s.part)}`),
    ...footprints.map((p) => `its footprint ${p.library} is on the ${p.layer === 'B.Cu' ? 'back' : 'front'} of the board at ${at(p)}`),
  ];
  const which = pin ? `Pin ${[pin.number, pin.name].filter(Boolean).join(' ')} of ${name}` : `Part ${name}`;
  const about = [part.value, part.library, pin && (net ? `net ${net}` : 'no net')].filter(Boolean).join(', ');
  return {
    key: `part ${selection.keys.join()} ${selection.pin}`,
    label: pin ? `${name} pin ${pin.number}` : `${name} ${part.value}`,
    text: `${which} (${about}): ${places.join('; ')}.`,
  };
}

function ofNet(name: string, { schematic, board }: Documents): Attachment {
  const pinsIn = (parts: Part[], nets: string[] = []) => {
    const index = nets.indexOf(name);
    return parts.flatMap((part) => part.pins.filter((p) => p.net === index && index >= 0).map((p) => `${part.reference}.${p.number}`));
  };
  const inSchematic = pinsIn(partsOf(schematic).map((s) => s.part), schematic?.nets);
  const pins = [...new Set(inSchematic.length > 0 ? inSchematic : pinsIn(board?.parts ?? [], board?.nets))];
  const more = pins.length > MOST_PINS ? ` and ${pins.length - MOST_PINS} more` : '';
  return {
    key: `net ${name}`,
    label: `Net ${name}`,
    text: `Net ${name}, which connects ${pins.slice(0, MOST_PINS).join(', ') || 'no pins'}${more}.`,
  };
}

export const ofSelection = (selection: Selection, net: string | null, documents: Documents, sheets: Sheet[]): Attachment | null =>
  selection.kind === 'net' ? ofNet(selection.name, documents) : ofPart(selection, net, documents, sheets);

export function ofFinding(finding: Finding, check: 'ERC' | 'DRC', sheets: Sheet[]): Attachment {
  const sheet = sheets.find((s) => s.id === finding.sheet);
  const items = finding.items.map((i) => i.text + (i.atMm ? ` at ${mm(i.atMm[0])}, ${mm(i.atMm[1])} mm` : ''));
  const text = `${check} ${finding.severity} ${finding.rule}${sheet ? ` on sheet ${sheet.name}` : ''}: ${finding.message}. ${items.join('; ')}`;
  return { key: text, label: `${check}: ${finding.message}`, text: text.trim() };
}

export const placeName = (place: ReviewPlace) =>
  'net' in place ? `net ${place.net}` : 'pin' in place ? `${place.part} pin ${place.pin}` : place.part;

export function ofReview({ severity, title, detail, places, evidence, check }: ReviewFinding): Attachment {
  const lines = [
    `A review of the saved design says (${severity} be fixed, not confirmed): ${title}`,
    detail,
    places.length > 0 && `Places: ${places.map(placeName).join(', ')}`,
    evidence ? `Source: ${evidence}` : 'The reviewer gave no source.',
    check && `To check it: ${check}`,
  ];
  const text = lines.filter(Boolean).join('. ').replace(/\s+/g, ' ').replaceAll('..', '.');
  return { key: text, label: `Review: ${title}`, text };
}

export const ofSheet = (sheet: Sheet): Attachment => ({
  key: `sheet ${sheet.id}`,
  label: `Sheet ${sheet.name}`,
  text: `Sheet ${sheet.name} (path ${sheet.path}, file ${sheet.file}).`,
});

/** The message as it is sent and shown. */
export const withAttached = (text: string, attached: Attachment[]) =>
  attached.length === 0 ? text : `${text.trim()}\n\nThis is about:\n${attached.map((a) => `- ${a.text}`).join('\n')}`;
