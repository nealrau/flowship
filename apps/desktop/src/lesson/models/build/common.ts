import { BufferAttribute, BufferGeometry, type Object3D, Vector3 } from 'three';
import { type Ink, uniform } from '../kit';
import type { Step } from '../view';

/** Grows from its own origin. The object's full size is 1. */
export const grow = (o: Object3D, at: number): Step => ({
  at,
  set(s) {
    o.visible = s > 0.001;
    o.scale.setScalar(Math.max(1e-3, s));
  },
});

/** Grows along its own y, as a stick does out of an atom. */
export const extend = (o: Object3D, at: number): Step => ({
  at,
  set(s) {
    o.visible = s > 0.001;
    o.scale.y = Math.max(1e-3, s);
  },
});

/** Comes in like ink soaking into paper. For lines, letters and see-through things. */
export const fade = (ink: Ink, at: number): Step => ({
  at,
  set(s) {
    uniform(ink, 'uShow').value = s;
  },
});

/** Many copies of one small shape in a single geometry. */
export function scatter(shape: BufferGeometry, at: readonly Vector3[], size: number): BufferGeometry {
  const p = shape.getAttribute('position'), n = shape.getAttribute('normal'), index = shape.index!;
  const position = new Float32Array(p.count * 3 * at.length), normal = new Float32Array(p.count * 3 * at.length);
  const all: number[] = [];
  at.forEach((c, k) => {
    const base = p.count * k;
    for (let i = 0; i < p.count; i++) {
      position.set([c.x + p.getX(i) * size, c.y + p.getY(i) * size, c.z + p.getZ(i) * size], (base + i) * 3);
      normal.set([n.getX(i), n.getY(i), n.getZ(i)], (base + i) * 3);
    }
    for (let i = 0; i < index.count; i++) all.push(base + index.getX(i));
  });
  const g = new BufferGeometry();
  g.setAttribute('position', new BufferAttribute(position, 3));
  g.setAttribute('normal', new BufferAttribute(normal, 3));
  g.setIndex(all);
  return g;
}

/** A circle in the xz plane. */
export const circle = (r: number, steps = 96, y = 0): Vector3[] => Array.from({ length: steps + 1 }, (_, i) => new Vector3(r * Math.cos((i / steps) * 2 * Math.PI), y, r * Math.sin((i / steps) * 2 * Math.PI)));

/** A number a model sent, or the usual one, kept in a range that can be shown. */
export function num(v: unknown, usual: number, min: number, max: number): number {
  const n = typeof v === 'string' ? Number(v) : v;
  return typeof n === 'number' && Number.isFinite(n) ? Math.min(max, Math.max(min, n)) : usual;
}

/** 3 figures at most, no trailing zeros: "2.84", "109.5", "0.05". */
export function show(n: number): string {
  if (!Number.isFinite(n)) return String(n);
  const s = Number(Math.abs(n) >= 100 ? n.toFixed(Math.abs(n) >= 1000 ? 0 : 1) : n.toPrecision(3));
  return String(Math.abs(s) < 1e-12 ? 0 : s);
}
