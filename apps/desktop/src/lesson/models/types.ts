/*
 * What the lesson board needs from a 3D model, and nothing about how it is
 * drawn. `createModel` (models/index.ts) is loaded on first use, so a lesson
 * without a model never loads the 3D code.
 */
import type { ModelSpec } from '../ops';

/** A part the learner can point at and Flow can light up ("N", "O2", "Earth"). */
export interface ModelPart {
  id: string;
  label: string;
}

export interface ModelView {
  readonly parts: readonly ModelPart[];
  /** One line for screen readers and the caption: "Sulfate, SO4 2-: tetrahedral, bond angle 109.5 degrees". */
  readonly summary: string;
  /** Builds the model up piece by piece over this long (0: whole at once). */
  reveal(ms: number): void;
  /** Lights one part (by id or label, any letter case; "O" lights every O) and dims the rest; null shows all. */
  light(part: string | null): void;
  /** Where a part is now in the canvas, in CSS pixels, so a pencil mark can point at it. */
  locate(part: string): { x: number; y: number; r: number } | null;
  /** CSS pixels. */
  resize(width: number, height: number): void;
  setTheme(dark: boolean): void;
  setReducedMotion(on: boolean): void;
  /** Stops drawing until `resume` (off screen, paused, or an emergency stop). */
  pause(): void;
  resume(): void;
  /** Frees the model's GPU and CPU memory. */
  dispose(): void;
}

export interface ModelOptions {
  dark: boolean;
  reducedMotion: boolean;
  /** The learner picked a part (a click or a tap, not a drag). */
  onPick?: (part: ModelPart | null) => void;
}

/** Throws a plain sentence when the spec cannot be built; the board then shows it as a note and goes on. */
export type CreateModel = (canvas: HTMLCanvasElement, spec: ModelSpec, options: ModelOptions) => ModelView;

/* ------------------------------------------------------ chemistry (chem.ts) */

export interface Atom {
  /** "N1", "O2": the element and its number within the molecule (no number when it is the only one). */
  id: string;
  element: string;
  lonePairs: number;
  formalCharge: number;
  /** Angstroms, centred on the molecule. */
  at: [number, number, number];
}

export interface Bond {
  a: number;
  b: number;
  order: number;
  /** Shared over several places (the N to O bonds in nitrate): drawn as one full and one dashed line. */
  resonant: boolean;
}

export interface Molecule {
  name: string;
  /** "SO4". */
  formula: string;
  charge: number;
  atoms: Atom[];
  bonds: Bond[];
  /** Around the central atom: "trigonal planar", "tetrahedral". Empty for a molecule with no single centre. */
  geometry: string;
  /** Around the central atom, in degrees, from the positions. Null when there is none. */
  angle: number | null;
}
