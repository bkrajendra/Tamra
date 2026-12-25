import { ChevronDown, ChevronRight, File, Folder } from 'lucide-react';
import { useRef, useState } from 'react';
import type { Sheet } from './api';

/** The sheets above `sheet`, from the first down. A sheet's id begins with those of the ones above. */
export const ancestors = (sheets: Sheet[], sheet: Sheet) =>
  sheets.filter((s) => s.id !== sheet.id && sheet.id.startsWith(`${s.id}/`));

/** The sheets directly on `sheet`. */
export const children = (sheets: Sheet[], sheet: Sheet) =>
  sheets.filter((s) => s.depth === sheet.depth + 1 && s.id.startsWith(`${sheet.id}/`));

interface Props {
  project: string;
  sheets: Sheet[];
  current: Sheet | undefined;
  filter: string;
  onSheet: (id: string) => void;
}

/** The schematic's sheets, each below the one it is on. The up and down arrows go through them. */
export function Sheets({ project, sheets, current, filter, onSheet }: Props) {
  const list = useRef<HTMLUListElement>(null);
  const [open, setOpen] = useState(true);
  const wanted = filter.trim().toLowerCase();
  const found = wanted ? sheets.filter((s) => [s.name, s.file].some((t) => t.toLowerCase().includes(wanted))) : sheets;
  const Arrow = open ? ChevronDown : ChevronRight;
  return (
    <>
      <button type="button" className="row folder" aria-expanded={open} onClick={() => setOpen(!open)}>
        <Arrow size={16} aria-hidden="true" />
        <Folder size={16} aria-hidden="true" />
        <span>{project}</span>
      </button>
      {open && (
        <ul
          ref={list}
          onKeyDown={(e) => {
            const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
            const next = found[found.findIndex((s) => s.id === current?.id) + (step ?? 0)];
            if (!step) return;
            e.preventDefault();
            if (!next) return;
            onSheet(next.id);
            list.current?.querySelectorAll('button')[found.indexOf(next)]?.focus();
          }}
        >
          {found.map((s) => (
            <li key={s.id}>
              <button
                type="button"
                className="row"
                aria-current={s.id === current?.id ? 'page' : undefined}
                style={{ paddingInlineStart: 30 + (wanted ? 0 : s.depth * 14) }}
                title={s.file}
                onClick={() => onSheet(s.id)}
              >
                <File size={16} aria-hidden="true" />
                <span className="page">{s.page}</span>
                <span>{s.name}</span>
              </button>
            </li>
          ))}
        </ul>
      )}
      {found.length === 0 && <p className="quiet">No sheet matches.</p>}
    </>
  );
}
