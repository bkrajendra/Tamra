import type { ReactNode } from 'react';
import type { Part } from './api';

export type Row = [name: string, value: ReactNode];

export const mm = (value: number) => Number(value.toFixed(3)).toString();

const unitLetter = (unit: number) => (unit <= 26 ? String.fromCharCode(64 + unit) : ` unit ${unit}`);

export const partName = (part: Part) =>
  (part.reference || 'No reference') + (part.unit === null ? '' : unitLetter(part.unit));

/** Leaves out the rows without a value. */
export function Rows({ rows }: { rows: Row[] }) {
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

export function facts(part: Part): Row[] {
  return [
    ['Side', part.layer === null ? null : part.layer === 'B.Cu' ? 'Back' : 'Front'],
    [part.layer === null ? 'Symbol' : 'Footprint', part.library],
    ['Position', `${mm(part.atMm[0])}, ${mm(part.atMm[1])} mm`],
    ['Rotation', `${mm(part.rotationDeg)}°`],
    ['Fitted', part.notFitted ? 'No' : null],
    ...Object.entries(part.fields),
  ];
}
