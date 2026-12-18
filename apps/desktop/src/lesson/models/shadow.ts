/* The soft shadow a model rests on: one faint smudge under each piece, darker the nearer it is to the table. */
import { BufferAttribute, BufferGeometry, Color, DynamicDrawUsage, InstancedBufferAttribute, InstancedMesh, LinearSRGBColorSpace, Matrix4, type Object3D, ShaderMaterial, Vector3 } from 'three';
import type { Kit } from './kit';

const VERTEX = /* glsl */ `
attribute float dark;
varying vec2 vAt; varying float vDark;
void main() {
  vAt = position.xz; vDark = dark;
  gl_Position = projectionMatrix * modelViewMatrix * instanceMatrix * vec4(position, 1.0);
}`;
const FRAGMENT = /* glsl */ `
uniform vec3 uColor; uniform float uStrength;
varying vec2 vAt; varying float vDark;
void main() {
  float d = length(vAt);
  if (d > 1.0) discard;
  float a = 1.0 - smoothstep(0.0, 1.0, d);
  gl_FragColor = vec4(uColor, a * a * vDark * uStrength);
}`;

const MOST = 160;

export class Shadows {
  readonly mesh: InstancedMesh;
  private readonly dark: InstancedBufferAttribute;
  private readonly ink: ShaderMaterial;
  private readonly casters: { object: Object3D; radius: number; offset?: Vector3 }[];

  constructor(kit: Kit, casters: { object: Object3D; radius: number; offset?: Vector3 }[], private readonly floor: number, private readonly size: number) {
    this.casters = casters.slice(0, MOST);
    const g = kit.keep(new BufferGeometry());
    g.setAttribute('position', new BufferAttribute(new Float32Array([-1, 0, -1, -1, 0, 1, 1, 0, 1, 1, 0, -1]), 3));
    g.setIndex([0, 1, 2, 0, 2, 3]);
    this.dark = new InstancedBufferAttribute(new Float32Array(this.casters.length), 1).setUsage(DynamicDrawUsage);
    g.setAttribute('dark', this.dark);
    this.ink = kit.keep(new ShaderMaterial({ vertexShader: VERTEX, fragmentShader: FRAGMENT, transparent: true, depthWrite: false, uniforms: { uColor: { value: new Color() }, uStrength: { value: 1 } } }));
    this.mesh = kit.keep(new InstancedMesh(g, this.ink, this.casters.length));
    this.mesh.frustumCulled = false;
    this.mesh.renderOrder = -1;
  }

  update(dark: boolean): void {
    // In the table's own space: it lies still under a model that turns any way, and tips with one that stands on it.
    const table = this.mesh.parent!;
    (this.ink.uniforms.uColor!.value as Color).setHex(dark ? 0x000000 : 0x3a2f20, LinearSRGBColorSpace);
    this.ink.uniforms.uStrength!.value = dark ? 0.75 : 0.34;
    const at = new Vector3(), scale = new Vector3(), m = new Matrix4();
    this.casters.forEach(({ object, radius, offset }, i) => {
      table.worldToLocal(object.localToWorld(at.copy(offset ?? NONE)));
      object.getWorldScale(scale);
      const grown = object.visible ? Math.min(1, scale.x / Math.max(1e-6, (object.userData.full as number | undefined) ?? 1)) : 0;
      const high = Math.max(0, at.y - this.floor) / this.size;
      const spread = radius * (1.25 + 0.5 * high) + this.size * 0.06 * high;
      m.makeScale(spread, 1, spread).setPosition(at.x, this.floor, at.z);
      this.mesh.setMatrixAt(i, m);
      this.dark.setX(i, (grown * 0.95) / (1 + 0.9 * high));
    });
    this.mesh.instanceMatrix.needsUpdate = true;
    this.dark.needsUpdate = true;
  }
}

const NONE = new Vector3();
