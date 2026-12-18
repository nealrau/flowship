/*
 * The look: matte color under one soft light, quiet ink outlines, letters and
 * lines that keep their width. Five small shaders, written here so they compile
 * fast and every model shares them. Colors are display values, passed through
 * as they are.
 *
 * Each material knows how far it is dimmed toward the paper (uDim), how much of
 * it is shown while the model is being built (uShow), and whether it is only
 * there when asked for (uRest).
 */
import { BackSide, BufferAttribute, BufferGeometry, CanvasTexture, Color, CylinderGeometry, DoubleSide, FrontSide, GreaterDepth, LinearMipmapLinearFilter, LinearSRGBColorSpace, Mesh, type Object3D, ShaderMaterial, SphereGeometry, Vector2, Vector3 } from 'three';
import { INK, PAPER, lightness, type Paint } from './paint';

export type Ink = ShaderMaterial;

const FADE = /* glsl */ `
uniform vec3 uPaper; uniform float uDim, uShow, uRest, uOpacity;
vec3 dimmed(vec3 c) { return mix(c, uPaper, 0.8 * uDim); }
float shown() { return uOpacity * uShow * uRest; }
`;

const SOLID_V = /* glsl */ `
attribute float tone;
varying vec3 vNormal; varying vec3 vEye; varying float vTone; varying vec3 vAt;
void main() {
  vec4 p = modelViewMatrix * vec4(position, 1.0);
  vNormal = normalMatrix * normal; vEye = -p.xyz; vTone = tone; vAt = position;
  gl_Position = projectionMatrix * p;
}`;

/* Light wraps far round the form and the dark side stays the same hue, as in a printed plate. */
const SOLID_F = /* glsl */ `
${FADE}
uniform vec3 uColor, uColor2, uColor3, uLight, uInk; uniform float uGlow, uCut, uRim;
varying vec3 vNormal; varying vec3 vEye; varying float vTone; varying vec3 vAt;
void main() {
#ifdef TONES
  if (length(vAt.xz) > uCut) discard;
  vec3 base = vTone < 0.5 ? mix(uColor, uColor2, vTone * 2.0) : mix(uColor2, uColor3, vTone * 2.0 - 1.0);
#else
  vec3 base = uColor;
#endif
  vec3 n = normalize(vNormal);
  if (!gl_FrontFacing) n = -n;
  vec3 eye = normalize(vEye);
  float light = smoothstep(-0.65, 1.0, dot(n, normalize(uLight)));
  float edge = pow(1.0 - clamp(dot(n, eye), 0.0, 1.0), 2.5);
  vec3 shade = base * base * 0.28 + base * 0.44;
  vec3 c = mix(shade, mix(base, vec3(1.0), 0.09), light);
  c = mix(c, base, uGlow);
  float a = shown();
#ifdef CLEAR
  a *= mix(0.8, 2.4, edge);
  // Pixels from the rim, worked out from how fast the form turns away: a line of ink there and nowhere else.
  float turned = clamp(dot(n, eye), 0.0, 1.0);
  float rim = (1.0 - smoothstep(0.6, 1.7, turned / max(1e-5, 2.0 * fwidth(turned)))) * uRim;
  c = mix(c, uInk, rim);
  a = mix(a, 0.8 * shown() / max(uOpacity, 1e-3), rim);
#endif
  gl_FragColor = vec4(dimmed(c), clamp(a, 0.0, 1.0));
}`;

const OUTLINE_V = /* glsl */ `
uniform vec2 uSize; uniform float uWidth;
varying float vAlong;
void main() {
  vAlong = 0.0;
  vec4 p = projectionMatrix * modelViewMatrix * vec4(position, 1.0);
  vec2 n = (normalMatrix * normal).xy;
  p.xy += (length(n) > 1e-4 ? normalize(n) : vec2(0.0)) * uWidth * 2.0 / uSize * p.w;
  gl_Position = p;
}`;

const PLAIN_F = /* glsl */ `
${FADE}
uniform vec3 uColor; uniform float uDash;
varying float vAlong;
void main() {
  if (uDash > 0.0 && fract(vAlong / uDash) > 0.55) discard;
  gl_FragColor = vec4(dimmed(uColor), shown());
}`;

/* A line is a thin ribbon turned to the viewer: the same width in pixels near and far. */
const LINE_V = /* glsl */ `
attribute vec3 other; attribute vec3 corner; attribute float along;
uniform vec2 uSize; uniform float uWidth, uBias;
varying float vAlong;
void main() {
  vec4 a = projectionMatrix * modelViewMatrix * vec4(position, 1.0);
  vec4 b = projectionMatrix * modelViewMatrix * vec4(other, 1.0);
  vec2 d = (b.xy / b.w - a.xy / a.w) * uSize * corner.x;
  d = length(d) > 1e-5 ? normalize(d) : vec2(1.0, 0.0);
  vec2 off = vec2(-d.y, d.x) * corner.y * uWidth * 0.5 - d * corner.x * corner.z * uWidth * 0.4;
  a.xy += off * 2.0 / uSize * a.w;
  a.z -= uBias * a.w;
  vAlong = along;
  gl_Position = a;
}`;

const LETTER_V = /* glsl */ `
uniform float uLift, uTall; uniform vec2 uShape;
varying vec2 vUv;
void main() {
  vec4 p = modelViewMatrix * vec4(0.0, 0.0, 0.0, 1.0);
  float s = length(modelViewMatrix[0].xyz);
  p.xyz += normalize(-p.xyz) * uLift * s;
  p.xy += position.xy * uShape * uTall * s;
  vUv = uv;
  gl_Position = projectionMatrix * p;
}`;

const LETTER_F = /* glsl */ `
${FADE}
uniform vec3 uColor; uniform sampler2D uMap;
varying vec2 vUv;
void main() {
  float a = texture2D(uMap, vUv).a * shown();
  if (a < 0.01) discard;
  gl_FragColor = vec4(dimmed(uColor), a);
}`;

/** From over the viewer's left shoulder. */
export const LIGHT = new Vector3(-0.5, 0.75, 0.62).normalize();

export const raw = (hex: number): Color => new Color().setHex(hex, LinearSRGBColorSpace);

export interface SolidOptions {
  opacity?: number;
  /** Seen from inside too (a sheet, a surface). */
  sheet?: boolean;
  /** Gives its own light (the Sun). */
  glow?: number;
  /** Two more colors, for a surface that is colored by its `tone` attribute from 0 to 1. */
  tones?: [Paint, Paint];
}

export class Kit {
  dark: boolean;
  font = 'system-ui, sans-serif';
  readonly inks: Ink[] = [];
  private readonly toned: { uniform: { value: Color }; paint: Paint }[] = [];
  private readonly things = new Set<{ dispose(): void }>();
  private readonly size = { value: new Vector2(1, 1) };
  private readonly paper = { value: raw(PAPER[0]) };
  private readonly shapes = new Map<string, BufferGeometry>();

  constructor(dark: boolean) {
    this.dark = dark;
    this.toned.push({ uniform: this.paper, paint: PAPER });
  }

  /** Only there when asked for (0), or always (1); `uRest` follows from here. */
  rest(ink: Ink, amount: 0 | 1): void {
    ink.userData.rest = amount;
    uniform(ink, 'uRest').value = amount;
    ink.visible = amount > 0;
  }

  private color(paint: Paint): { value: Color } {
    const uniform = { value: raw(paint[this.dark ? 1 : 0]) };
    this.toned.push({ uniform, paint });
    return uniform;
  }

  private ink(paint: Paint, vertexShader: string, fragmentShader: string, uniforms: Record<string, { value: unknown }>, more: ConstructorParameters<typeof ShaderMaterial>[0] = {}): Ink {
    const m = new ShaderMaterial({
      vertexShader,
      fragmentShader,
      uniforms: { uColor: this.color(paint), uPaper: this.paper, uSize: this.size, uDim: { value: 0 }, uShow: { value: 1 }, uRest: { value: 1 }, uOpacity: { value: 1 }, ...uniforms },
      ...more,
    });
    this.inks.push(m);
    this.things.add(m);
    return m;
  }

  solid(paint: Paint, { opacity = 1, sheet = false, glow = 0, tones }: SolidOptions = {}): Ink {
    const clear = opacity < 1;
    return this.ink(
      paint,
      SOLID_V,
      SOLID_F,
      { uOpacity: { value: opacity }, uLight: { value: LIGHT.clone() }, uGlow: { value: glow }, uCut: { value: 1e9 }, uRim: { value: clear ? 1 : 0 }, uInk: clear ? this.color(INK) : { value: new Color() }, uColor2: tones ? this.color(tones[0]) : { value: new Color() }, uColor3: tones ? this.color(tones[1]) : { value: new Color() } },
      { transparent: clear, depthWrite: !clear, polygonOffset: true, polygonOffsetFactor: 1, polygonOffsetUnits: 2, side: sheet ? DoubleSide : FrontSide, defines: { ...(clear && { CLEAR: 1 }), ...(tones && { TONES: 1 }) } },
    );
  }

  outline(width = 1.1, paint: Paint = INK): Ink {
    return this.ink(paint, OUTLINE_V, PLAIN_F, { uWidth: { value: width }, uDash: { value: 0 }, uOpacity: { value: 0.82 } }, { side: BackSide, transparent: true });
  }

  /** `hidden`: only where something stands in front, dashed, the way a textbook shows a back edge. */
  line(paint: Paint, width = 1.4, { dash = 0, opacity = 1, hidden = false, bias = 0.00002 } = {}): Ink {
    return this.ink(paint, LINE_V, PLAIN_F, { uWidth: { value: width }, uDash: { value: dash }, uOpacity: { value: opacity }, uBias: { value: bias } }, { transparent: true, depthWrite: false, side: DoubleSide, ...(hidden && { depthFunc: GreaterDepth }) });
  }

  /** Text that faces the viewer, `tall` in the model's units, standing `lift` in front of its place. */
  letter(text: string, paint: Paint, tall: number, lift: number): Mesh<BufferGeometry, Ink> {
    const { map, wide } = this.texture(text);
    const m = this.ink(paint, LETTER_V, LETTER_F, { uMap: { value: map }, uLift: { value: lift }, uTall: { value: tall }, uShape: { value: new Vector2(wide, 1) } }, { transparent: true, depthWrite: false });
    const mesh = new Mesh(this.shape('card', card), m);
    mesh.renderOrder = 2;
    mesh.frustumCulled = false;
    return mesh;
  }

  private readonly letters = new Map<string, { map: CanvasTexture; wide: number }>();
  private texture(text: string): { map: CanvasTexture; wide: number } {
    let made = this.letters.get(text);
    if (!made) {
      const canvas = document.createElement('canvas');
      const ctx = canvas.getContext('2d')!;
      const font = `600 88px ${this.font}`;
      ctx.font = font;
      canvas.width = Math.max(64, Math.ceil(ctx.measureText(text).width) + 16);
      canvas.height = 128;
      ctx.font = font;
      ctx.textAlign = 'center';
      ctx.textBaseline = 'alphabetic';
      ctx.fillText(text, canvas.width / 2, 96);
      const map = new CanvasTexture(canvas);
      map.minFilter = LinearMipmapLinearFilter;
      map.anisotropy = 4;
      made = { map, wide: canvas.width / canvas.height };
      this.letters.set(text, made);
      this.things.add(map);
    }
    return made;
  }

  /** A geometry made once for this model. */
  shape(name: string, make: () => BufferGeometry): BufferGeometry {
    let g = this.shapes.get(name);
    if (!g) {
      g = make();
      this.shapes.set(name, g);
      this.things.add(g);
    }
    return g;
  }

  keep<T extends { dispose(): void }>(thing: T): T {
    this.things.add(thing);
    return thing;
  }

  ball(): BufferGeometry {
    return this.shape('ball', () => new SphereGeometry(1, 44, 30));
  }

  /** A stick of radius 1 and length 1, standing on its base. */
  stick(): BufferGeometry {
    return this.shape('stick', () => new CylinderGeometry(1, 1, 1, 22, 1, true).translate(0, 0.5, 0));
  }

  /** A mesh with its ink outline. The outline is a child, so it moves and grows with the mesh. */
  mesh(geometry: BufferGeometry, ink: Ink, outline?: Ink | null, hull: BufferGeometry = geometry): Mesh<BufferGeometry, Ink> {
    const mesh = new Mesh(geometry, ink);
    if (outline) {
      const back = new Mesh(hull, outline);
      back.userData.ghost = true;
      mesh.add(back);
    }
    return mesh;
  }

  /** Lines between pairs of points, or through a run of points. `butt`: pairs that join end to end, as in a net. */
  lines(points: readonly Vector3[], ink: Ink, run = false, butt = run): Mesh<BufferGeometry, Ink> {
    const mesh = new Mesh(this.keep(ribbon(points, run, butt)), ink);
    mesh.frustumCulled = false;
    mesh.userData.ghost = true;
    return mesh;
  }

  resize(width: number, height: number): void {
    this.size.value.set(Math.max(1, width), Math.max(1, height));
  }

  theme(dark: boolean): void {
    this.dark = dark;
    for (const t of this.toned) t.uniform.value.setHex(t.paint[dark ? 1 : 0], LinearSRGBColorSpace);
  }

  /** Ink or paper, whichever reads on this color in both themes. */
  on(paint: Paint): Paint {
    const read = (dark: 0 | 1) => (lightness(paint[dark]) > 0.56 ? INK[0] : 0xfbf8f1);
    return [read(0), read(1)];
  }

  dispose(): void {
    for (const t of this.things) t.dispose();
    this.things.clear();
    this.shapes.clear();
    this.letters.clear();
    this.inks.length = 0;
    this.toned.length = 0;
  }
}

export const uniform = (m: Ink, name: string): { value: number } => m.uniforms[name] as { value: number };

function card(): BufferGeometry {
  const g = new BufferGeometry();
  g.setAttribute('position', new BufferAttribute(new Float32Array([-0.5, -0.5, 0, 0.5, -0.5, 0, 0.5, 0.5, 0, -0.5, 0.5, 0]), 3));
  g.setAttribute('uv', new BufferAttribute(new Float32Array([0, 0, 1, 0, 1, 1, 0, 1]), 2));
  g.setIndex([0, 1, 2, 0, 2, 3]);
  return g;
}

/** Four corners a segment. `run`: one line through all the points; otherwise each pair is a segment. */
export function ribbon(points: readonly Vector3[], run: boolean, butt = run): BufferGeometry {
  const pairs: [Vector3, Vector3][] = [];
  if (run) for (let i = 0; i + 1 < points.length; i++) pairs.push([points[i]!, points[i + 1]!]);
  else for (let i = 0; i + 1 < points.length; i += 2) pairs.push([points[i]!, points[i + 1]!]);
  const n = pairs.length;
  const position = new Float32Array(n * 12), other = new Float32Array(n * 12), corner = new Float32Array(n * 12), along = new Float32Array(n * 4);
  const index: number[] = [];
  let far = 0;
  pairs.forEach(([a, b], i) => {
    if (!run) far = 0;
    const next = far + a.distanceTo(b);
    for (let k = 0; k < 4; k++) {
      const end = k > 1;
      (end ? b : a).toArray(position, i * 12 + k * 3);
      (end ? a : b).toArray(other, i * 12 + k * 3);
      // Open ends are drawn a little long, so corners close; joined ones would show the overlap.
      corner.set([end ? -1 : 1, k % 2 ? 1 : -1, butt ? 0 : 1], i * 12 + k * 3);
      along[i * 4 + k] = end ? next : far;
    }
    far = next;
    index.push(i * 4, i * 4 + 1, i * 4 + 2, i * 4 + 2, i * 4 + 1, i * 4 + 3);
  });
  const g = new BufferGeometry();
  g.setAttribute('position', new BufferAttribute(position, 3));
  g.setAttribute('other', new BufferAttribute(other, 3));
  g.setAttribute('corner', new BufferAttribute(corner, 3));
  g.setAttribute('along', new BufferAttribute(along, 1));
  g.setIndex(index);
  return g;
}

/** The same shape with one shared normal at each corner, so its outline has no gaps. */
export function hull(g: BufferGeometry): BufferGeometry {
  const p = g.getAttribute('position'), n = g.getAttribute('normal');
  const sums = new Map<string, Vector3>();
  const key = (i: number) => `${Math.round(p.getX(i) * 1e3)},${Math.round(p.getY(i) * 1e3)},${Math.round(p.getZ(i) * 1e3)}`;
  const seen = new Set<string>();
  for (let i = 0; i < p.count; i++) {
    const k = key(i);
    const face = `${k}|${n.getX(i).toFixed(2)},${n.getY(i).toFixed(2)},${n.getZ(i).toFixed(2)}`;
    if (seen.has(face)) continue;
    seen.add(face);
    const s = sums.get(k) ?? new Vector3();
    sums.set(k, s.add(new Vector3(n.getX(i), n.getY(i), n.getZ(i))));
  }
  const normal = new Float32Array(p.count * 3);
  for (let i = 0; i < p.count; i++) sums.get(key(i))!.clone().normalize().toArray(normal, i * 3);
  const out = new BufferGeometry();
  out.setAttribute('position', p);
  out.setAttribute('normal', new BufferAttribute(normal, 3));
  if (g.index) out.setIndex(g.index);
  return out;
}

const UP = new Vector3(0, 1, 0);

/** Lays a thing that stands along y from `a` to `b`, with the given thickness. */
export function between(o: Object3D, a: Vector3, b: Vector3, thick: number): void {
  const d = new Vector3().subVectors(b, a);
  const l = d.length();
  o.position.copy(a);
  o.quaternion.setFromUnitVectors(UP, l > 1e-9 ? d.divideScalar(l) : UP);
  o.scale.set(thick, Math.max(1e-4, l), thick);
}

/** An arrow that can be pointed again and again: a shaft and a head. */
export class Arrow {
  readonly shaft: Mesh;
  readonly head: Mesh;
  constructor(kit: Kit, parent: Object3D, ink: Ink, outline: Ink | null, private readonly thick: number) {
    this.shaft = kit.mesh(kit.stick(), ink, outline);
    const cone = kit.shape('cone', () => new CylinderGeometry(0, 1, 1, 22).translate(0, 0.5, 0));
    this.head = kit.mesh(cone, ink, outline, kit.shape('cone hull', () => hull(cone)));
    parent.add(this.shaft, this.head);
  }
  set(a: Vector3, b: Vector3): void {
    const l = a.distanceTo(b);
    const shown = l > this.thick * 2;
    this.shaft.visible = this.head.visible = shown;
    if (!shown) return;
    const tip = Math.min(this.thick * 6, l * 0.5);
    const neck = new Vector3().lerpVectors(b, a, tip / l);
    between(this.shaft, a, neck, this.thick);
    between(this.head, neck, b, this.thick * 2.6);
  }
}
