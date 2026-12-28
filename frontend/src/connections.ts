/** The connections of a circuit, as the assistant writes them in a block of its own. crates/tamra/src/agent/guide.md tells it how. */
export interface Connections {
  title: string;
  parts: { ref: string; name: string }[];
  nets: { name: string; pins: Pin[] }[];
}

interface Pin {
  ref: string;
  /** Its number, and its name if there is one. */
  pin: string;
}

const isEntry = (value: unknown): value is Record<string, unknown> => typeof value === 'object' && value !== null && !Array.isArray(value);
const textOf = (value: unknown) => (typeof value === 'string' || typeof value === 'number' ? String(value).trim() : '');
const listOf = (value: unknown): unknown[] => (Array.isArray(value) ? value : []);

/** `null` for a text that is not finished or holds no connections. */
export function readConnections(text: string): Connections | null {
  let read: unknown;
  try {
    read = JSON.parse(text);
  } catch {
    return null;
  }
  if (!isEntry(read)) return null;
  const nets = listOf(read.nets)
    .filter(isEntry)
    .map((net) => ({
      name: textOf(net.name),
      pins: listOf(net.pins).flatMap((pin) => {
        const [, ref, rest] = /^([^.\s]+)\.(.+)$/.exec(textOf(pin)) ?? [];
        return ref && rest ? [{ ref, pin: rest.trim() }] : [];
      }),
    }))
    .filter((net) => net.name && net.pins.length > 0);
  if (nets.length === 0) return null;
  const names = new Map(listOf(read.parts).filter(isEntry).map((part) => [textOf(part.ref), textOf(part.name)]));
  const refs = new Set([...names.keys(), ...nets.flatMap((net) => net.pins.map((p) => p.ref))]);
  refs.delete('');
  return { title: textOf(read.title), parts: [...refs].map((ref) => ({ ref, name: names.get(ref) ?? '' })), nets };
}

/** Supplies go to nearly every part. As lines they would hide everything else, so they stand in the parts. */
const SUPPLY = /^[/+]*(\d+V\d*|\d*V(CC|DD|SS|EE|BUS|BAT|IN|OUT|SYS|REF)?\w*|[ADP]?GND\w*|VBAT\w*|\d+(\.\d+)?V)$/i;

/** Everything but plain characters as its code, so that no name can end a label or begin something else. */
const safe = (text: string) => text.replace(/[^\p{L}\p{N} .,+\-/~µ°±]/gu, (c) => `#${c.codePointAt(0)};`);
const label = (lines: string[]) => `"${lines.map(safe).join('<br/>')}"`;

/** The same as a Mermaid flowchart: a box for each part, and a line for the nets between two. */
export function toMermaid({ parts, nets }: Connections): string {
  const supplies = nets.filter((net) => SUPPLY.test(net.name));
  const signals = nets.filter((net) => !supplies.includes(net));
  const id = new Map(parts.map((part, i) => [part.ref, `p${i}`]));
  const lines = ['flowchart LR'];
  for (const part of parts) {
    const fed = supplies.flatMap((net) => {
      const pins = net.pins.filter((p) => p.ref === part.ref).map((p) => p.pin);
      return pins.length > 0 ? [`${net.name}: ${pins.join(', ')}`] : [];
    });
    lines.push(`  ${id.get(part.ref)}[${label([part.name ? `${part.ref} ${part.name}` : part.ref, ...fed])}]`);
  }
  /** The nets that join the same two parts share a line. */
  const pairs = new Map<string, string[]>();
  signals.forEach((net, i) => {
    const [a, b] = net.pins;
    if (net.pins.length === 2 && a && b && a.ref !== b.ref) {
      const turned = pairs.has(`${b.ref} ${a.ref}`);
      const [from, to] = turned ? [b, a] : [a, b];
      const key = `${from.ref} ${to.ref}`;
      pairs.set(key, [...(pairs.get(key) ?? []), `${from.pin} – ${net.name} – ${to.pin}`]);
      return;
    }
    lines.push(`  n${i}([${label([net.name])}])`);
    for (const pin of net.pins) lines.push(`  ${id.get(pin.ref)} ---|${label([pin.pin])}| n${i}`);
  });
  for (const [key, joined] of pairs) {
    const [from, to] = key.split(' ');
    lines.push(`  ${id.get(from ?? '')} ---|${label(joined)}| ${id.get(to ?? '')}`);
  }
  return lines.join('\n');
}
