/*
 * Where pieces go on the board: rows that run down one column. A piece marked
 * `right` sits beside the one before it when there is room, or under it when
 * the row is tall and there is room there. Pieces already placed never move
 * while a lesson plays.
 */
import { box, overlaps, pad, type Box } from './geometry';
import type { Place } from '../ops';

export const ROW_GAP = 34;
/** Between two lines of writing. */
export const LINE_GAP = 12;
export const SIDE_GAP = 44;
const STACK_GAP = 16;
/** Narrower than this, a piece beside another would be squeezed: it goes below. */
export const LEAST_SIDE = 190;

interface Row {
  y: number;
  h: number;
  /** Pieces side by side, each with what is stacked under it. */
  columns: Box[][];
}

export class Flow {
  private row: Row | null = null;
  private extras: Box[] = [];

  constructor(
    readonly width: number,
    private top = 0,
  ) {}

  /** The lowest point anything reaches. */
  get bottom(): number {
    return Math.max(this.top, this.row ? this.row.y + this.row.h : 0, ...this.extras.map((e) => e.y + e.h));
  }

  /** How wide a piece may be, for a piece that can fit itself to the space. */
  room(place: Place | undefined): number {
    if (place !== 'right' || !this.row) return this.width;
    const left = this.width - this.edge() - SIDE_GAP;
    return left >= LEAST_SIDE ? left : this.width;
  }

  private edge(): number {
    return this.row ? Math.max(...this.row.columns.flat().map((b) => b.x + b.w)) : 0;
  }

  add(w: number, h: number, place: Place | undefined, gap = ROW_GAP): Box {
    const row = this.row;
    if (place === 'right' && row) {
      const column = row.columns.at(-1)!;
      const last = column.at(-1)!;
      // Beside a tall piece, short ones stack up instead of running off to the right.
      if (row.columns.length > 1) {
        const under = box(last.x, last.y + last.h + STACK_GAP, w, h);
        if (under.y + h <= row.y + row.h + 4 && under.x + w <= this.width && this.clear(under)) {
          column.push(under);
          return under;
        }
      }
      const x = this.edge() + SIDE_GAP;
      if (x + w <= this.width + 0.5) {
        // A line of writing beside something tall sits toward its middle, not at its top.
        const first = row.columns.length === 1 && h < row.h * 0.5 ? Math.min(row.h * 0.2, 60) : 0;
        const beside = box(x, row.y + first, w, h);
        if (this.clear(beside)) {
          row.columns.push([beside]);
          row.h = Math.max(row.h, first + h);
          return beside;
        }
      }
    }
    const y = this.bottom === 0 ? 0 : this.bottom + gap;
    const at = box(0, y, w, h);
    this.row = { y, h, columns: [[at]] };
    return at;
  }

  /** Something drawn beside the pieces (a note): later pieces keep clear of it. */
  keep(b: Box): void {
    this.extras.push(b);
  }

  /** What was drawn beside a piece went with it. */
  forget(gone: readonly Box[]): void {
    this.extras = this.extras.filter((e) => !gone.includes(e));
  }

  /** A piece was erased: when it stood alone at the end of the board, the next one takes its place. */
  free(b: Box): void {
    const row = this.row;
    if (!row || row.columns.length !== 1 || row.columns[0]!.length !== 1 || row.columns[0]![0]!.y !== b.y) return;
    this.row = null;
    this.top = Math.max(0, b.y - ROW_GAP);
  }

  private clear(b: Box): boolean {
    return !this.extras.some((e) => overlaps(pad(e, 6), b));
  }
}
