// The names of the graph, over what Sigma draws: written by the browser, they
// have the font of the page and a halo with the shape of their letters.

import type Sigma from "sigma";
import { LEGIBLE, nameScale, widthsOfNames, type Named } from "../../lib/canvas/names";
import type { EdgeLook, NodeLook, Theme } from "./graph-style";

/** At which names are read, in pixels. */
const SIZE = 10.5;
const HALO = 0.5;
/** Room for a line and its halo, in times the size of its letters. */
const LINE = 2;
/** Between a name and the next one, in pixels. */
const APART = 12;
/** Without moving for this long, everything is still. */
const PAUSE = 150;
/** Side of a sheet of pictures, in pixels. */
const SHEET = 2048;

interface Written {
  text: string;
  ink: string;
  /** What is dimmed has none: it would cut the highlighted lines. */
  halo: boolean;
}
/** What is written of a name now, ready to be shown at each frame. */
interface Piece {
  text: string;
  /** Half its width with its halo, in times the size of its letters. */
  half: number;
  picture: Picture | null;
  ink: string;
  halo: boolean;
  em: number;
}
interface Picture {
  sheet: HTMLCanvasElement;
  x: number;
  y: number;
  width: number;
  height: number;
}

/**
 * Names written once and shown many times. There may be thousands, too many to
 * write them at each frame; besides, the browser only writes on whole pixels,
 * and they would tremble by the nodes that they go with.
 */
class Pictures {
  private sheets: HTMLCanvasElement[] = [];
  /** How many of them have something. */
  private used = 0;
  private readonly found = new Map<string, Picture>();
  private x = 0;
  private y = SHEET;
  em = 0;

  constructor(
    private readonly widthOf: (text: string, bold: boolean) => number,
    private readonly fontOf: (bold: boolean, size: number) => string,
    private readonly halo: string,
  ) {}

  /** Another size of letter, in pixels of the screen, asks for other pictures. */
  size(em: number): void {
    if (em === this.em) return;
    this.em = em;
    this.found.clear();
    // The sheets are used again: a browser takes long to give back their memory.
    [this.x, this.y] = [0, SHEET];
    this.used = 0;
  }

  of({ text, ink, halo }: Written): Picture | null {
    const key = `${halo ? "" : "-"}${ink} ${text}`;
    const known = this.found.get(key);
    if (known) return known;
    const { em } = this;
    const [width, height] = [
      Math.min(SHEET, Math.ceil((this.widthOf(text, false) / SIZE + 1) * em)),
      Math.ceil(LINE * em),
    ];
    if (this.x + width > SHEET) [this.x, this.y] = [0, this.y + height];
    if (this.y + height > SHEET) {
      [this.x, this.y] = [0, 0];
      this.used += 1;
      const sheet = this.sheets[this.used - 1] ?? document.createElement("canvas");
      this.sheets[this.used - 1] = sheet;
      // It also clears it.
      [sheet.width, sheet.height] = [SHEET, SHEET];
    }
    const sheet = this.sheets[this.used - 1];
    const pen = sheet?.getContext("2d");
    if (!sheet || !pen) return null;
    const picture = { sheet, x: this.x, y: this.y, width, height };
    pen.save();
    pen.beginPath();
    pen.rect(this.x, this.y, width, height);
    pen.clip();
    pen.font = this.fontOf(false, em);
    pen.textAlign = "center";
    pen.textBaseline = "top";
    pen.lineJoin = "round";
    pen.strokeStyle = this.halo;
    pen.lineWidth = HALO * em;
    const [middle, top] = [this.x + width / 2, this.y + em / 2];
    if (halo) pen.strokeText(text, middle, top);
    pen.fillStyle = ink;
    pen.fillText(text, middle, top);
    pen.restore();
    this.x += width;
    this.found.set(key, picture);
    return picture;
  }
}

export interface Names {
  /** What is read of a name now. */
  read: (id: string) => string;
  end: () => void;
}

export function writeNames(canvas: HTMLCanvasElement, sigma: Sigma<NodeLook, EdgeLook>, theme: Theme): Names {
  const pen = canvas.getContext("2d");
  const graph = sigma.getGraph();
  const fontOf = (bold: boolean, size: number) => `${bold ? 650 : 400} ${size}px ${theme.font}`;
  const widths = new Map<string, number>();
  function widthOf(text: string, bold: boolean): number {
    const key = `${bold ? "!" : " "}${text}`;
    let width = widths.get(key);
    if (width === undefined && pen) {
      pen.font = fontOf(bold, SIZE);
      width = pen.measureText(text).width;
      widths.set(key, width);
    }
    return width ?? 0;
  }
  /** As much of a name as there is room for. */
  function cut(text: string, bold: boolean, room: number): string {
    if (widthOf(text, bold) <= room) return text;
    let left = room - widthOf("…", bold);
    let letters = 0;
    for (const letter of text) {
      left -= widthOf(letter, bold);
      if (left < 0) break;
      letters += letter.length;
    }
    return `${text.slice(0, Math.max(1, letters))}…`;
  }
  const pictures = new Pictures(widthOf, fontOf, theme.surface);

  let pointed: string | null = null;
  let pieces = new Map<string, Piece>();
  let stale = true;
  /** There is something without a name. */
  let grown = true;
  let cutAt = 0;
  /** While anything moves, what is written of each name does not change. */
  let moving = 0;
  const zoomed = () => 1 / sigma.getCamera().getState().ratio;
  // By steps, and with the least zoom of each: with more, there is more room.
  const stepOf = (zoom: number) => 2 ** (Math.floor(4 * Math.log2(zoom)) / 4);
  function rest() {
    moving = 0;
    cutAll();
    draw();
  }
  function move() {
    clearTimeout(moving);
    moving = window.setTimeout(rest, PAUSE);
  }
  function change() {
    stale = true;
    move();
  }

  function cutAll() {
    const step = stepOf(zoomed());
    if (!stale && step === cutAt) return;
    [stale, cutAt] = [false, step];
    const nodes: Named[] = graph.mapNodes((id, { x, y, size, name, first, layer }) => ({
      id,
      x,
      y: -y,
      radius: size,
      width: widthOf(name, layer === "focus") + APART,
      first,
    }));
    // The selected one, what was opened, and then what holds more.
    const rank = ({ id, first }: Named) => (graph.getNodeAttribute(id, "layer") === "focus" ? 2 : first ? 1 : 0);
    nodes.sort((a, b) => rank(b) - rank(a) || b.radius - a.radius);
    const rooms = widthsOfNames(nodes, step);
    pieces = new Map(
      nodes.map(({ id, first }) => {
        const { name, layer } = graph.getNodeAttributes(id);
        const room = (rooms.get(id) ?? 0) * (first ? step : Math.max(step, LEGIBLE));
        const text = layer === "focus" ? name : cut(name, false, room);
        return [id, { text, half: (widthOf(text, false) / SIZE + 1) / 2, picture: null, ink: "", halo: true, em: 0 }];
      }),
    );
  }

  function draw() {
    if (!pen) return;
    const { width, height } = sigma.getDimensions();
    const ratio = window.devicePixelRatio;
    const [across, down] = [Math.round(width * ratio), Math.round(height * ratio)];
    if (canvas.width !== across || canvas.height !== down) [canvas.width, canvas.height] = [across, down];
    pen.setTransform(1, 0, 0, 1, 0, 0);
    pen.clearRect(0, 0, across, down);
    // Something new does not wait to have a name.
    if (grown) {
      [grown, stale] = [false, true];
      cutAll();
    }

    const zoom = zoomed();
    const origin = sigma.graphToViewport({ x: 0, y: 0 });
    const small = nameScale(zoom, false);
    // Pictures shrink well by less than half: they are not made for each zoom.
    if (moving === 0 || pictures.em === 0) pictures.size(SIZE * ratio * 2 ** (Math.ceil(2 * Math.log2(small)) / 2));
    const put = (id: string, { x, y, size, first, dimmed, strength, ...look }: NodeLook) => {
      const piece = pieces.get(id);
      if (!piece) return;
      const ink = dimmed ? theme.text : look.ink;
      const em = SIZE * (first ? 1 : small) * ratio;
      const [middle, top] = [(origin.x + x * zoom) * ratio, (origin.y - (y - size) * zoom + 2) * ratio];
      const half = piece.half * em;
      if (middle + half < 0 || middle - half > across || top + LINE * em < 0 || top > down) return;
      if (piece.em !== pictures.em || piece.ink !== ink || piece.halo === dimmed) {
        piece.picture = pictures.of({ text: piece.text, ink, halo: !dimmed });
        [piece.em, piece.ink, piece.halo] = [pictures.em, ink, !dimmed];
      }
      const { picture } = piece;
      if (!picture) return;
      const times = em / pictures.em;
      const [wide, high] = [picture.width * times, picture.height * times];
      let [left, above] = [middle - wide / 2, top - em / 2];
      if (moving === 0) [left, above] = [Math.round(left), Math.round(above)];
      pen.globalAlpha = dimmed ? strength : 1;
      pen.drawImage(picture.sheet, picture.x, picture.y, picture.width, picture.height, left, above, wide, high);
    };
    /** Whole and over a box, whatever it covers. */
    const putBoxed = (id: string) => {
      const { x, y, size, name, layer, ink, dimmed } = graph.getNodeAttributes(id);
      const bold = layer === "focus";
      const [middle, top] = [origin.x + x * zoom, origin.y - (y - size) * zoom + 3];
      const half = widthOf(name, bold) / 2;
      pen.setTransform(ratio, 0, 0, ratio, 0, 0);
      const faint = dimmed && id !== pointed;
      if (!faint) {
        pen.fillStyle = theme.surface;
        pen.beginPath();
        pen.roundRect(middle - half - 0.5 * SIZE, top - 0.2 * SIZE, 2 * half + SIZE, 1.45 * SIZE, 0.4 * SIZE);
        pen.fill();
      }
      pen.font = fontOf(bold, SIZE);
      pen.textAlign = "center";
      pen.textBaseline = "top";
      pen.fillStyle = faint ? ink : theme.text;
      pen.fillText(name, middle, top);
    };
    // What is dimmed goes below. Over the rest what was opened, then the selected one, and the one under the pointer.
    const lit: [string, NodeLook][] = [];
    const above: [string, NodeLook][] = [];
    let focus: string | null = null;
    graph.forEachNode((id, look) => {
      if (look.layer === "focus") focus = id;
      else if (id === pointed) return;
      else if (look.dimmed) put(id, look);
      else (look.first ? above : lit).push([id, look]);
    });
    for (const [id, look] of [...lit, ...above]) put(id, look);
    pen.globalAlpha = 1;
    if (focus !== null && focus !== pointed) putBoxed(focus);
    if (pointed !== null && graph.hasNode(pointed)) putBoxed(pointed);
  }

  sigma.on("enterNode", ({ node }) => (pointed = node));
  sigma.on("leaveNode", () => (pointed = null));
  sigma.on("afterRender", draw);
  sigma.getCamera().on("updated", move);
  const grow = () => {
    grown = true;
    change();
  };
  graph.on("nodeAdded", grow);
  const changes = ["nodeDropped", "nodeAttributesUpdated", "eachNodeAttributesUpdated"] as const;
  for (const event of changes) graph.on(event, change);
  return {
    read: (id) => (id === pointed ? graph.getNodeAttribute(id, "name") : (pieces.get(id)?.text ?? "")),
    end: () => {
      graph.off("nodeAdded", grow);
      for (const event of changes) graph.off(event, change);
      clearTimeout(moving);
    },
  };
}
