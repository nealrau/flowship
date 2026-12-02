import type { Scene } from '../scene.ts';
import { agent } from './agent.ts';
import { code } from './code.ts';
import { download } from './download.ts';
import { hero } from './hero.ts';
import { local } from './local.ts';
import { scribe } from './scribe.ts';

/** Every scene, in page order. */
export const scenes = {
  hero,
  scribe,
  agent,
  code,
  download,
  local,
} as const satisfies Record<string, Scene>;

export type SceneId = keyof typeof scenes;

export const sceneIds = Object.keys(scenes) as SceneId[];

export function getScene(id: SceneId): Scene {
  const scene = scenes[id];
  if (!scene) throw new Error(`Unknown scene "${String(id)}"`);
  return scene;
}
