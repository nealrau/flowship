/*
 * The lesson protocol (docs/lessons.md): what Flow writes while it teaches,
 * one JSON object a line, and what the app sends the lesson window. The app
 * (src-tauri/src/lesson) reads the model's lines as they stream, drops any it
 * cannot read, and sends each one here at once; the page plays them.
 *
 * A `say` starts a beat. The visual ops after it, up to the next `say`, belong
 * to that beat: Flow draws them while it says the words.
 */

/** The pen colors. Each is a FlowShip token (docs/design/color.md); `yellow` is for highlights and fills only. */
export type Ink = 'ink' | 'blue' | 'green' | 'brown' | 'orange' | 'yellow';
export const INKS: readonly Ink[] = ['ink', 'blue', 'green', 'brown', 'orange', 'yellow'];
export const INK_VAR: Record<Ink, string> = {
  ink: 'var(--ink)',
  blue: 'var(--slate)',
  green: 'var(--moss)',
  brown: 'var(--sepia)',
  orange: 'var(--ember)',
  yellow: 'var(--mark)',
};

/** Where a new piece goes: under everything (the default), or beside the piece before it. */
export type Place = 'below' | 'right';

/** One shape in a sketch. Coordinates are in the sketch's own units (its `w` by `h`), origin top left. */
export type SketchShape = { id?: string; color?: Ink; width?: number } & (
  | { t: 'line'; p: number[] }
  | { t: 'arrow'; p: number[] }
  /** A smooth freehand curve through the points. */
  | { t: 'curve'; p: number[] }
  | { t: 'poly'; p: number[]; closed?: boolean; fill?: Ink }
  | { t: 'circle'; at: [number, number]; r: number; fill?: Ink }
  | { t: 'ellipse'; at: [number, number]; r: [number, number]; fill?: Ink }
  | { t: 'rect'; at: [number, number]; size: [number, number]; fill?: Ink }
  | { t: 'text'; at: [number, number]; text: string; size?: number }
);

/** A part of a free 3D scene. Units are the scene's own; the camera frames everything. */
export interface ScenePart {
  id: string;
  shape: 'sphere' | 'box' | 'cylinder' | 'cone' | 'torus' | 'tube' | 'plane';
  /** Its centre. For a tube: the first point. */
  at: [number, number, number];
  /** Sphere: radius. Box: [x, y, z]. Cylinder and cone: [radius, height]. Torus: [radius, thickness]. Tube: [radius]. Plane: [x, z]. */
  size: number | number[];
  /** Rotation in degrees about x, y, z. */
  rot?: [number, number, number];
  /** Tube only: the points it runs through, after `at`. */
  path?: [number, number, number][];
  /** A pen color or a hex color. */
  color?: string;
  /** 0 to 1; below 1 the part is see-through (a cell's membrane). */
  opacity?: number;
  label?: string;
}

/** A 3D model. The app builds its geometry; for molecules it comes from the electron count, not from the model's guess. */
export type ModelSpec =
  /** By formula and charge ("SO4", -2), or by atoms and bonds ([i, j, order]) for anything a formula leaves open. */
  | { kind: 'molecule'; name?: string; formula?: string; charge?: number; atoms?: string[]; bonds?: [number, number, number][] }
  /** Shells of electrons around a nucleus. */
  | { kind: 'atom'; element: string; charge?: number }
  | { kind: 'solid'; shape: 'cube' | 'box' | 'tetrahedron' | 'octahedron' | 'dodecahedron' | 'icosahedron' | 'sphere' | 'cylinder' | 'cone' | 'torus' | 'prism' | 'pyramid'; sides?: number; size?: number[]; labels?: boolean }
  /** z = fn(x, y). */
  | { kind: 'surface'; fn: string; x?: [number, number]; y?: [number, number] }
  | { kind: 'orbits'; center: { name: string; color?: string; size?: number }; bodies: { name: string; distance: number; size: number; period: number; color?: string; tilt?: number; moons?: { name: string; distance: number; size: number; period: number; color?: string }[] }[] }
  | { kind: 'helix'; pairs?: number }
  | { kind: 'physics'; demo: 'pendulum' | 'projectile' | 'spring' | 'wave' | 'collision'; params?: Record<string, number> }
  | { kind: 'scene'; parts: ScenePart[]; spin?: boolean };

/** One line of the lesson. */
export type LessonOp =
  | { op: 'title'; text: string; plan?: string[] }
  | { op: 'say'; text: string }
  | { op: 'write'; id?: string; text: string; as?: 'heading' | 'text' | 'note'; color?: Ink; place?: Place }
  | { op: 'eq'; id?: string; tex: string; place?: Place }
  | { op: 'model'; id?: string; model: ModelSpec; caption?: string; place?: Place }
  | { op: 'lewis'; id?: string; name?: string; formula?: string; charge?: number; atoms?: string[]; bonds?: [number, number, number][]; place?: Place }
  | { op: 'sketch'; id: string; w: number; h: number; caption?: string; place?: Place }
  | { op: 'draw'; on: string; shapes: SketchShape[] }
  | { op: 'diagram'; id?: string; nodes: { id: string; text: string; color?: Ink }[]; edges: [string, string, string?][]; dir?: 'right' | 'down'; place?: Place }
  | { op: 'plot'; id?: string; fns: { fn: string; color?: Ink; label?: string }[]; x: [number, number]; y?: [number, number]; points?: [number, number, string?][]; place?: Place }
  /** Circle, box, underline, highlight, cross out, or point an arrow at a piece (`on`: "id" or "id.part"). */
  | { op: 'mark'; how: 'circle' | 'box' | 'underline' | 'highlight' | 'arrow' | 'cross'; on: string; note?: string; color?: Ink }
  | { op: 'connect'; from: string; to: string; note?: string; color?: Ink }
  /** Lights a part of a 3D model and dims the rest; no `part` shows all of it again. */
  | { op: 'show'; on: string; part?: string; note?: string }
  | { op: 'erase'; on: string }
  /** A question to the learner. Flow waits for the answer; the page judges it from `answer`. */
  | { op: 'ask'; text: string; choices: string[]; answer: number; why?: string }
  | { op: 'next'; ideas: string[] };

export type LessonState = 'preparing' | 'teaching' | 'paused' | 'waiting' | 'done' | 'stopped' | 'failed';

/** What the app sends on the `lesson` event, in order. */
export type LessonEvent =
  /** A new lesson: the board clears and shows its title at once. */
  | { kind: 'open'; lessonId: string; topic: string; title: string }
  /** Flow starts answering: the first turn, or something the learner asked. */
  | { kind: 'turn'; lessonId: string; turn: number; request: string | null }
  /** The `say` being written now, so far, so the first words show before the line is whole. */
  | { kind: 'partial'; lessonId: string; turn: number; text: string }
  | { kind: 'op'; lessonId: string; turn: number; n: number; op: LessonOp }
  /** The whole turn has arrived (the page may still be playing it). */
  | { kind: 'turnEnd'; lessonId: string; turn: number; ok: boolean; error: string | null }
  /** Everything stops where it is: Stop, Esc, the emergency stop, or the window closed. */
  | { kind: 'halt'; lessonId: string; reason: 'stop' | 'emergency' | 'closed' | 'suspended' };

/** The lesson as it stands, for a page that loaded late or again. */
export interface LessonSnapshot {
  lessonId: string;
  topic: string;
  title: string;
  events: LessonEvent[];
  /** Spoken replies are on (Settings), so beats are said aloud. */
  voice: boolean;
}

/** What the page tells the app as it happens, for the latency log. */
export type LessonMark = 'window' | 'firstText' | 'firstStroke' | 'firstModel' | 'turnPlayed';

/** The lesson commands (bridge.lesson). */
export interface LessonBridge {
  /** The page is up: returns the lesson to show, or null. */
  ready(): Promise<LessonSnapshot | null>;
  /** The learner asks or answers something; Flow stops what it is doing and goes on from there. `played` is the last op that was shown. */
  ask(text: string, played: number): Promise<void>;
  /** Starts a new lesson from the window. */
  start(topic: string): Promise<void>;
  stop(): Promise<void>;
  /** Says one line aloud. Resolves when it has been said (true) or at once when voice is off or it was cut off (false). */
  say(text: string): Promise<boolean>;
  /** Stops the voice only (pause). */
  quiet(): Promise<void>;
  setVoice(on: boolean): Promise<void>;
  mark(name: LessonMark, ms: number): Promise<void>;
  onEvent(cb: (event: LessonEvent) => void): () => void;
}
