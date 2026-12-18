/*
 * The lesson's 3D models. The board loads this file on first use
 * (import('./models')), so a lesson without a model never loads the 3D code.
 */
import type { ModelSpec } from '../ops';
import type { CreateModel } from './types';
import { buildAtom } from './build/atom';
import { buildHelix } from './build/helix';
import { buildMolecule } from './build/molecule';
import { buildOrbits } from './build/orbits';
import { buildPhysics } from './build/physics';
import { buildScene } from './build/scene';
import { buildSolid } from './build/solid';
import { buildSurface } from './build/surface';
import { Kit } from './kit';
import { type Stage, stage } from './stage';
import { type Built, View } from './view';

export function build(kit: Kit, spec: ModelSpec): Built {
  switch (spec?.kind) {
    case 'molecule':
      return buildMolecule(kit, spec);
    case 'atom':
      return buildAtom(kit, spec);
    case 'solid':
      return buildSolid(kit, spec);
    case 'surface':
      return buildSurface(kit, spec);
    case 'orbits':
      return buildOrbits(kit, spec);
    case 'helix':
      return buildHelix(kit, spec);
    case 'physics':
      return buildPhysics(kit, spec);
    case 'scene':
      return buildScene(kit, spec);
    default:
      throw new Error('Flow does not know how to build that kind of model.');
  }
}

export const modelMaker =
  (on: Stage): CreateModel =>
  (canvas, spec, options) => {
    const kit = new Kit(options.dark);
    const font = typeof getComputedStyle === 'function' ? getComputedStyle(canvas).fontFamily : '';
    if (font) kit.font = font;
    try {
      return new View(canvas, build(kit, spec), kit, on, options);
    } catch (e) {
      kit.dispose();
      throw e;
    }
  };

/** Draws the spec on the canvas. The canvas keeps the CSS size the board gives it; call `resize` when that changes. */
export const createModel: CreateModel = modelMaker(stage);
