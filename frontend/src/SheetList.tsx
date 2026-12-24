import { useRef } from 'react';
import type { Sheet } from './api';

/** The sheets above `sheet`, from the first down. A sheet's id begins with those of the ones above. */
export const ancestors = (sheets: Sheet[], sheet: Sheet) =>
  sheets.filter((s) => s.id !== sheet.id && sheet.id.startsWith(`${s.id}/`));

/** The sheets directly on `sheet`. */
export const children = (sheets: Sheet[], sheet: Sheet) =>
  sheets.filter((s) => s.depth === sheet.depth + 1 && s.id.startsWith(`${sheet.id}/`));

interface Props {
  sheets: Sheet[];
  current: Sheet | undefined;
  onSheet: (id: string) => void;
}

/** The schematic's sheets, each below the one it is on. The up and down arrows go through them. */
export function Sheets({ sheets, current, onSheet }: Props) {
  const list = useRef<HTMLUListElement>(null);
  return (
    <ul
      ref={list}
      onKeyDown={(e) => {
        const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
        const next = sheets[sheets.findIndex((s) => s.id === current?.id) + (step ?? 0)];
        if (!step) return;
        e.preventDefault();
        if (!next) return;
        onSheet(next.id);
        list.current?.querySelectorAll('button')[sheets.indexOf(next)]?.focus();
      }}
    >
      {sheets.map((s) => (
        <li key={s.id}>
          <button
            type="button"
            className="row"
            aria-current={s.id === current?.id ? 'page' : undefined}
            style={{ paddingInlineStart: 12 + s.depth * 14 }}
            title={s.file}
            onClick={() => onSheet(s.id)}
          >
            <span>{s.name}</span>
            <span className="number">{s.page}</span>
          </button>
        </li>
      ))}
    </ul>
  );
}
