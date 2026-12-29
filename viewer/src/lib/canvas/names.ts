import type { Point } from "./geometry";

export interface Named extends Point {
  id: string;
  /** Of its symbol. */
  radius: number;
  /** Of its whole name, in pixels at the size that it is read at. */
  width: number;
  /** It has more room than the rest, and the same size at any zoom. */
  first: boolean;
}

/** Height of a name, in pixels. */
const HEIGHT = 14;
/** Below this zoom, names get smaller with the drawing: they would not fit. */
export const LEGIBLE = 0.9;
/** How large a name is written at this zoom, of the size that it is read at. */
export const nameScale = (zoom: number, first: boolean) => (first ? 1 : Math.min(1, zoom / LEGIBLE));
/** Room that a name has whatever is around it: what nodes leave between them, and what the first ones ask for. */
const LEAST = 32;
const LEAST_FIRST = 48;
/** What is left to a name beside one of the first: a letter or two. */
const SCRAP = 14;

/**
 * Widest that each name can be at this zoom without touching another one, nor
 * another symbol if it can be helped, in the units of the drawing: nodes do not
 * make room for names, so what does not fit is cut. The first of the list
 * choose first.
 */
export function widthsOfNames(nodes: readonly Named[], zoom: number): Map<string, number> {
  const names = nodes.map(({ id, x, y, radius, width, first }) => {
    const size = first ? zoom : Math.max(zoom, LEGIBLE);
    const whole = width / size;
    const least = Math.min(whole, first ? LEAST_FIRST / zoom : LEAST);
    return { id, x, y, radius, first, top: y + radius, bottom: y + radius + HEIGHT / size, whole, least, room: least };
  });
  // From above to below: a name only looks at what is around its height.
  const rows = [...names].sort((a, b) => a.top - b.top);
  const tallest = Math.max(0, ...names.map(({ top, bottom, radius }) => Math.max(bottom - top, 2 * radius)));
  const rowOf = (height: number) => {
    let [low, high] = [0, rows.length];
    while (low < high) {
      const middle = (low + high) >> 1;
      if ((rows[middle]?.top ?? Infinity) < height) low = middle + 1;
      else high = middle;
    }
    return low;
  };
  for (const name of names) {
    let room = name.whole;
    let besideFirst = name.whole;
    for (let row = rowOf(name.top - tallest); row < rows.length; row++) {
      const other = rows[row];
      if (!other || other.top > name.bottom + tallest) break;
      if (other === name) continue;
      const away = 2 * Math.abs(other.x - name.x);
      if (other.top < name.bottom && name.top < other.bottom) {
        room = Math.min(room, away - other.room);
        if (other.first && !name.first) besideFirst = Math.min(besideFirst, away - other.room);
      }
      if (other.y - other.radius < name.bottom && name.top < other.top) room = Math.min(room, away - 2 * other.radius);
    }
    name.room = Math.max(Math.min(SCRAP, name.whole), Math.min(besideFirst, Math.max(name.least, room)));
  }
  return new Map(names.map(({ id, room }) => [id, room]));
}
