/* The math between the model and the canvas. Pure, so a pencil mark lands exactly where the part is drawn. */
import { PerspectiveCamera, Vector3 } from 'three';

/** A long lens: little distortion, like a drawing in a book. */
export const FOV = 18;
/** The eye sits a little above the table. */
export const EYE = 0.24;

export type Frame =
  /** Turns any way. */
  | { kind: 'ball'; r: number }
  /** Stands upright and turns about its axis. */
  | { kind: 'drum'; r: number; h: number }
  /** Mostly seen from the front. */
  | { kind: 'box'; x: number; y: number; z: number };

function corners(f: Frame): Vector3[] {
  const out: Vector3[] = [];
  if (f.kind === 'box') {
    for (const x of [-1, 1]) for (const y of [-1, 1]) for (const z of [-1, 1]) out.push(new Vector3(x * f.x, y * f.y, z * f.z));
    return out;
  }
  for (let i = 0; i < 24; i++) {
    const a = (i * Math.PI) / 12;
    if (f.kind === 'drum') for (const y of [-f.h, f.h]) out.push(new Vector3(f.r * Math.cos(a), y, f.r * Math.sin(a)));
    else for (let j = -2; j <= 2; j++) out.push(new Vector3(Math.cos(a) * Math.cos(j * 0.6), Math.sin(j * 0.6), Math.sin(a) * Math.cos(j * 0.6)).multiplyScalar(f.r));
  }
  if (f.kind === 'ball') out.push(new Vector3(0, f.r, 0), new Vector3(0, -f.r, 0));
  return out;
}

/**
 * Puts the camera where the whole frame fits inside the canvas, with `pad`
 * pixels free at the sides and at top and bottom. `tip`: how far the frame
 * leans toward the viewer. `floor`: the height of the table, if a shadow lies
 * on it. The lens is shifted so the picture sits in the middle.
 */
export function aim(camera: PerspectiveCamera, frame: Frame, width: number, height: number, pad: readonly [number, number], zoom = 1, tip = 0, floor?: number): void {
  camera.fov = FOV;
  camera.aspect = width / height;
  const f = 1 / Math.tan((FOV * Math.PI) / 360);
  const roomX = Math.max(0.3, 1 - (2 * pad[0]) / width), roomY = Math.max(0.3, 1 - (2 * pad[1]) / height);
  const cos = Math.cos(EYE), sin = Math.sin(EYE);
  const points = corners(frame);
  if (floor !== undefined) {
    const r = frame.kind === 'box' ? frame.z : frame.r * (frame.kind === 'ball' ? 0.62 : 0.8);
    for (const z of [-r, r]) points.push(new Vector3(0, floor, z));
  }
  if (frame.kind !== 'ball' && tip) for (const p of points) p.applyAxisAngle(AXIS, tip);
  const seen = points.map((p) => ({ side: Math.abs(p.x), up: p.y * cos - p.z * sin, depth: p.y * sin + p.z * cos }));
  const reach = Math.max(1e-6, ...points.map((p) => p.length()));
  const spread = (d: number) => {
    let x = 0, top = -Infinity, bottom = Infinity;
    for (const p of seen) {
      const k = f / (d - p.depth);
      x = Math.max(x, (p.side * k) / camera.aspect);
      top = Math.max(top, p.up * k);
      bottom = Math.min(bottom, p.up * k);
    }
    return { x, top, bottom };
  };
  let near = reach * 1.02, far = reach * 400;
  for (let i = 0; i < 40; i++) {
    const d = (near + far) / 2, s = spread(d);
    if (s.x > roomX || (s.top - s.bottom) / 2 > roomY) near = d;
    else far = d;
  }
  const s = spread(far);
  const d = far / zoom;
  camera.position.set(0, sin * d, cos * d);
  camera.lookAt(0, 0, 0);
  camera.near = Math.max(d * 0.02, d - reach * 1.7);
  camera.far = d + reach * 2.4;
  camera.updateProjectionMatrix();
  camera.projectionMatrix.elements[9]! += (s.top + s.bottom) / 2;
  camera.projectionMatrixInverse.copy(camera.projectionMatrix).invert();
  camera.updateMatrixWorld();
}

const AXIS = new Vector3(1, 0, 0);
const seen = new Vector3();

/** A sphere in the world, as a circle in CSS pixels. Null when it is behind the eye. */
export function project(camera: PerspectiveCamera, at: Vector3, radius: number, width: number, height: number): { x: number; y: number; r: number; depth: number } | null {
  seen.copy(at).applyMatrix4(camera.matrixWorldInverse);
  const depth = -seen.z;
  if (depth <= radius || depth <= 0) return null;
  const focal = height / 2 / Math.tan((camera.fov * Math.PI) / 360);
  seen.applyMatrix4(camera.projectionMatrix);
  return { x: ((1 + seen.x) * width) / 2, y: ((1 - seen.y) * height) / 2, r: (focal * radius) / Math.sqrt(depth * depth - radius * radius), depth };
}
