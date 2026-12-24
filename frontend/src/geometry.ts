import type { Pin, Point, Track } from './api';

/** Left, top, right, bottom. */
export type Box = [number, number, number, number];

export function boxOf(points: Point[]): Box | null {
  if (points.length === 0) return null;
  const box: Box = [Infinity, Infinity, -Infinity, -Infinity];
  for (const [x, y] of points) {
    box[0] = Math.min(box[0], x);
    box[1] = Math.min(box[1], y);
    box[2] = Math.max(box[2], x);
    box[3] = Math.max(box[3], y);
  }
  return box;
}

const near = (a: Point, b: Point) => Math.hypot(a[0] - b[0], a[1] - b[1]);

export function distanceToLine(p: Point, a: Point, b: Point): number {
  const [dx, dy] = [b[0] - a[0], b[1] - a[1]];
  const length = dx * dx + dy * dy;
  const along = length === 0 ? 0 : ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / length;
  const t = Math.min(1, Math.max(0, along));
  return near(p, [a[0] + t * dx, a[1] + t * dy]);
}

export function inside(p: Point, corners: Point[]): boolean {
  let is = false;
  let [px, py] = corners.at(-1) ?? [0, 0];
  for (const [x, y] of corners) {
    if (y > p[1] !== py > p[1] && p[0] < ((px - x) * (p[1] - y)) / (py - y) + x) is = !is;
    [px, py] = [x, y];
  }
  return is;
}

export function area(corners: Point[]): number {
  let twice = 0;
  let [px, py] = corners.at(-1) ?? [0, 0];
  for (const [x, y] of corners) {
    twice += px * y - x * py;
    [px, py] = [x, y];
  }
  return Math.abs(twice) / 2;
}

/** How far `p` is outside the pad; 0 in it. Pads are taken as rectangles, with round corners where they have them. */
export function distanceToPad(p: Point, pin: Pin): number {
  if (!pin.pad) return near(p, pin.atMm);
  const turn = (pin.pad.rotationDeg * Math.PI) / 180;
  const [dx, dy] = [p[0] - pin.atMm[0], p[1] - pin.atMm[1]];
  const corner = pin.pad.cornerMm;
  const x = Math.abs(dx * Math.cos(turn) - dy * Math.sin(turn)) - pin.pad.sizeMm[0] / 2 + corner;
  const y = Math.abs(dx * Math.sin(turn) + dy * Math.cos(turn)) - pin.pad.sizeMm[1] / 2 + corner;
  return Math.max(0, Math.hypot(Math.max(0, x), Math.max(0, y)) - corner);
}

interface Arc {
  centre: Point;
  radius: number;
  /** Clockwise on screen. */
  sweep: boolean;
  large: boolean;
}

/** The arc from `a` through `b` to `c`, or null where they are on a line. */
function arc(a: Point, b: Point, c: Point): Arc | null {
  const cross = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
  const [ab, bc, ca] = [near(a, b), near(b, c), near(c, a)];
  if (Math.abs(cross) < 1e-9) return null;
  const [toB, toC] = [ab * ab, ca * ca];
  const centre: Point = [
    a[0] + ((c[1] - a[1]) * toB - (b[1] - a[1]) * toC) / (2 * cross),
    a[1] + ((b[0] - a[0]) * toC - (c[0] - a[0]) * toB) / (2 * cross),
  ];
  // The angle at `b` is less than a right one when the arc is more than half a circle.
  return { centre, radius: (ab * bc * ca) / (2 * Math.abs(cross)), sweep: cross > 0, large: ab * ab + bc * bc > ca * ca };
}

export function trackPath({ points }: Track): string {
  const [a, b, c] = points;
  if (!a || !b) return '';
  const bend = c && arc(a, b, c);
  if (c && bend) return `M${a}A${bend.radius} ${bend.radius} 0 ${Number(bend.large)} ${Number(bend.sweep)} ${c}`;
  return `M${points.join('L')}`;
}

export function trackLength({ points }: Track): number {
  const [a, b, c] = points;
  if (!a || !b) return 0;
  if (!c) return near(a, b);
  const bend = arc(a, b, c);
  if (!bend) return near(a, c);
  const angle = 2 * Math.asin(Math.min(1, near(a, c) / (2 * bend.radius)));
  return bend.radius * (bend.large ? 2 * Math.PI - angle : angle);
}

const crossing = (a: Point, b: Point, c: Point) => (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);

export function distanceToTrack(p: Point, { points, widthMm }: Track): number {
  const [a, b, c] = points;
  if (!a || !b) return Infinity;
  const end = c ?? b;
  const bend = c && arc(a, b, c);
  let least: number;
  if (!bend) {
    least = distanceToLine(p, a, end);
  } else {
    const { centre, radius } = bend;
    const out = near(p, centre);
    const on: Point = out === 0 ? b : [0, 1].map((i) => centre[i]! + ((p[i]! - centre[i]!) * radius) / out) as Point;
    // The arc is what lies on the same side of its ends as its middle.
    const along = crossing(a, end, on) * crossing(a, end, b) >= 0;
    least = along ? Math.abs(out - radius) : Math.min(near(p, a), near(p, end));
  }
  return Math.max(0, least - widthMm / 2);
}
