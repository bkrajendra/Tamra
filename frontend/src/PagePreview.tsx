import { useMemo } from 'react';
import type { PageSettings } from './api';
import { CUSTOM, sizeOf } from './pages';

type Node = string | Node[];

/** KiCad's files are lists of words and further lists. */
function parse(text: string): Node[] {
  const open: Node[][] = [[]];
  for (const [word] of text.matchAll(/"(?:\\.|[^"\\])*"|[()]|[^\s()"]+/g)) {
    if (word === '(') open.push([]);
    else if (word === ')') {
      const done = open.pop()!;
      open.at(-1)?.push(done);
    } else open.at(-1)?.push(word.startsWith('"') ? word.slice(1, -1) : word);
  }
  return open[0]?.[0] as Node[];
}

const child = (node: Node[], name: string) => node.find((n): n is Node[] => Array.isArray(n) && n[0] === name);
const numberIn = (node: Node[], name: string, otherwise: number) => Number(child(node, name)?.[1] ?? otherwise);

interface Props {
  settings: PageSettings;
  /** The text of a drawing sheet. */
  template: string;
  /** What it stands for, unless something beside it says that. */
  label?: string;
}

/** The page with its frame and title block, near enough to choose one. The drawing itself comes from KiCad. */
export function PagePreview({ settings, template, label }: Props) {
  const sheet = useMemo(() => parse(template), [template]);
  const [width, height] = sizeOf(settings.paper);
  const setup = child(sheet, 'setup') ?? [];
  const [left, right, top, bottom] = ['left', 'right', 'top', 'bottom'].map((side) => numberIn(setup, `${side}_margin`, 10)) as [number, number, number, number];
  const values: Record<string, string> = {
    TITLE: settings.title,
    COMPANY: settings.company,
    REVISION: settings.revision,
    ISSUE_DATE: settings.date,
    PAPER: settings.paper.size === CUSTOM ? 'User' : settings.paper.size,
    SHEETNAME: 'Sheet',
    SHEETPATH: '/',
    FILENAME: '',
    '#': '1',
    '##': '1',
    ...Object.fromEntries(settings.comments.map((text, i) => [`COMMENT${i + 1}`, text])),
  };
  /** Places count from a corner within the margins, the lower right one if none is named. */
  const place = (at: Node[] | undefined, dx = 0, dy = 0): [number, number] => {
    const [x, y, corner = 'rbcorner'] = [Number(at?.[1]) + dx, Number(at?.[2]) + dy, at?.[3] as string | undefined];
    return [corner.startsWith('l') ? left + x : width - right - x, corner[1] === 't' ? top + y : height - bottom - y];
  };
  const items = sheet.flatMap((item, i) => {
    if (!Array.isArray(item)) return [];
    const [kind] = item;
    if (kind === 'tbtext') {
      const text = String(item[1]).replace(/\$\{([^}]+)\}/g, (_, name: string) => values[name] ?? '');
      const [x, y] = place(child(item, 'pos'));
      const font = child(item, 'font') ?? [];
      const wanted = numberIn(font, 'size', 1.5);
      const most = numberIn(item, 'maxlen', Infinity);
      const size = Math.min(wanted, most / (text.length * 0.85 || 1));
      return [
        <text key={i} x={x} y={y + size * 0.5} fontSize={size * 1.35} fontWeight={font.includes('bold') ? 700 : 400}>
          {text}
        </text>,
      ];
    }
    if (kind !== 'line' && kind !== 'rect') return [];
    return Array.from({ length: numberIn(item, 'repeat', 1) }, (_, n) => {
      const [dx, dy] = [n * numberIn(item, 'incrx', 0), n * numberIn(item, 'incry', 0)];
      const [x1, y1] = place(child(item, 'start'), dx, dy);
      const [x2, y2] = place(child(item, 'end'), dx, dy);
      // KiCad leaves out what falls outside the margins.
      if (n > 0 && (Math.min(x1, x2) < left || Math.max(x1, x2) > width - right || Math.min(y1, y2) < top || Math.max(y1, y2) > height - bottom)) return null;
      return kind === 'line' ? (
        <line key={`${i} ${n}`} {...{ x1, y1, x2, y2 }} />
      ) : (
        <rect key={i} x={Math.min(x1, x2)} y={Math.min(y1, y2)} width={Math.abs(x2 - x1)} height={Math.abs(y2 - y1)} />
      );
    });
  });
  return (
    <svg className="page-preview" viewBox={`0 0 ${width} ${height}`} {...(label ? { role: 'img', 'aria-label': label } : { 'aria-hidden': true })}>
      {items}
    </svg>
  );
}
