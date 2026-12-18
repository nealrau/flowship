/*
 * /models-preview (browser preview only): every kind of lesson model, in light
 * and dark, with a button for each part and one to build it again. `?only=` a
 * word shows the models whose title has it, `?theme=` light or dark shows one
 * theme, `?w=` and `?h=` set the size. The models are on window.models for
 * measuring.
 */
import { useEffect, useRef, useState } from 'react';
import type { ModelSpec } from '@/lesson/ops';
import type { ModelPart, ModelView } from '@/lesson/models/types';

const SAMPLES: [title: string, spec: ModelSpec][] = [
  ['Nitrate', { kind: 'molecule', name: 'nitrate', formula: 'NO3', charge: -1 }],
  ['Sulfate', { kind: 'molecule', name: 'sulfate', formula: 'SO4', charge: -2 }],
  ['Ammonium', { kind: 'molecule', name: 'ammonium', formula: 'NH4', charge: 1 }],
  ['Water', { kind: 'molecule', formula: 'H2O' }],
  ['Ammonia', { kind: 'molecule', formula: 'NH3' }],
  ['Benzene', { kind: 'molecule', formula: 'C6H6' }],
  ['Carbon dioxide', { kind: 'molecule', formula: 'CO2' }],
  ['Ethanol', { kind: 'molecule', formula: 'C2H5OH' }],
  ['Acetate', { kind: 'molecule', formula: 'CH3COO', charge: -1 }],
  ['Sulfur hexafluoride', { kind: 'molecule', formula: 'SF6' }],
  ['Caffeine', { kind: 'molecule', name: 'caffeine' }],
  ['Dichromate', { kind: 'molecule', formula: 'Cr2O7', charge: -2 }],
  ['Atom, sodium', { kind: 'atom', element: 'Na' }],
  ['Atom, chloride', { kind: 'atom', element: 'Cl', charge: -1 }],
  ['Atom, gold', { kind: 'atom', element: 'Au' }],
  ['Solid, cube', { kind: 'solid', shape: 'cube', labels: true }],
  ['Solid, dodecahedron', { kind: 'solid', shape: 'dodecahedron' }],
  ['Solid, prism', { kind: 'solid', shape: 'prism', sides: 6, size: [1, 2], labels: true }],
  ['Solid, pyramid', { kind: 'solid', shape: 'pyramid', labels: true }],
  ['Solid, cone', { kind: 'solid', shape: 'cone', size: [1, 2], labels: true }],
  ['Solid, cylinder', { kind: 'solid', shape: 'cylinder', size: [1, 2.2] }],
  ['Solid, sphere', { kind: 'solid', shape: 'sphere', size: [2] }],
  ['Solid, torus', { kind: 'solid', shape: 'torus' }],
  ['Surface, waves', { kind: 'surface', fn: 'sin(x)*cos(y)', x: [-3, 3], y: [-3, 3] }],
  ['Surface, saddle', { kind: 'surface', fn: 'x^2 - y^2', x: [-2, 2], y: [-2, 2] }],
  ['Orbits', { kind: 'orbits', center: { name: 'Sun', color: 'yellow', size: 1 }, bodies: [{ name: 'Mercury', distance: 2, size: 0.25, period: 5, color: 'brown' }, { name: 'Venus', distance: 3.2, size: 0.4, period: 9, color: 'orange' }, { name: 'Earth', distance: 5, size: 0.45, period: 14, color: 'blue', moons: [{ name: 'Moon', distance: 0.9, size: 0.14, period: 4 }] }] }],
  ['Helix', { kind: 'helix', pairs: 12 }],
  ['Physics, pendulum', { kind: 'physics', demo: 'pendulum', params: { length: 2, angle: 30 } }],
  ['Physics, projectile', { kind: 'physics', demo: 'projectile', params: { speed: 10, angle: 50 } }],
  ['Physics, spring', { kind: 'physics', demo: 'spring', params: { mass: 1, stiffness: 20, amplitude: 0.1 } }],
  ['Physics, wave', { kind: 'physics', demo: 'wave', params: { amplitude: 0.5, wavelength: 2, speed: 1 } }],
  ['Physics, collision', { kind: 'physics', demo: 'collision', params: { mass: 1, mass2: 3, speed: 4 } }],
  [
    'Scene, animal cell',
    {
      kind: 'scene',
      parts: [
        { id: 'membrane', shape: 'sphere', at: [0, 0, 0], size: 3, color: 'orange', opacity: 0.22, label: 'Membrane' },
        { id: 'nucleus', shape: 'sphere', at: [0.4, 0.2, 0.2], size: 1.05, color: 'purple', label: 'Nucleus' },
        { id: 'mito1', shape: 'sphere', at: [-1.6, -0.6, 0.9], size: 0.42, color: 'red', label: 'Mitochondrion' },
        { id: 'mito2', shape: 'cylinder', at: [1.2, -1.5, 0.8], size: [0.25, 0.9], rot: [0, 30, 70], color: 'red' },
        { id: 'er', shape: 'tube', at: [-1.2, 1.3, 0.2], size: [0.12], path: [[-0.6, 1.8, 0.4], [0, 1.5, 0.8], [0.7, 1.9, 0.5], [1.4, 1.4, 0.3]], color: 'blue', label: 'Endoplasmic reticulum' },
      ],
    },
  ],
  [
    'Scene, volcano',
    {
      kind: 'scene',
      parts: [
        { id: 'ground', shape: 'box', at: [0, -0.2, 0], size: [8, 0.4, 5], color: 'green', label: 'Crust' },
        { id: 'cone', shape: 'cone', at: [0, 1.5, 0], size: [2.2, 3], color: 'brown', label: 'Cone' },
        { id: 'vent', shape: 'cylinder', at: [0, 2.9, 0], size: [0.22, 0.7], color: 'orange', label: 'Vent' },
        { id: 'chamber', shape: 'sphere', at: [0, -1.6, 0], size: 1, color: '#ff3300', label: 'Magma chamber' },
      ],
    },
  ],
];

declare global {
  interface Window {
    models?: Record<string, ModelView>;
    modelTimes?: Record<string, number>;
  }
}

let asked: number | null = null;

function Sample({ title, spec, dark, width, height }: { title: string; spec: ModelSpec; dark: boolean; width: number; height: number }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [view, setView] = useState<ModelView | null>(null);
  const [error, setError] = useState('');
  const [picked, setPicked] = useState<ModelPart | null>(null);
  useEffect(() => {
    let made: ModelView | null = null;
    let gone = false;
    asked ??= performance.now();
    void import('@/lesson/models').then(({ createModel }) => {
      if (gone) return;
      const start = performance.now();
      try {
        made = createModel(canvas.current!, spec, { dark, reducedMotion: false, onPick: setPicked });
      } catch (e) {
        setError(String(e));
        return;
      }
      made.reveal(0);
      const key = `${title}${dark ? ' dark' : ''}`;
      (window.models ??= {})[key] = made;
      (window.modelTimes ??= {})[key] = performance.now() - start;
      setView(made);
    });
    return () => {
      gone = true;
      made?.dispose();
    };
  }, [spec, dark, title]);
  return (
    <figure className="m-0 flex flex-col gap-1 bg-paper p-2 text-ink" data-theme={dark ? 'dark' : 'light'} style={dark ? { background: '#171512', color: '#f2eadb' } : { background: '#f5f0e6', color: '#1d1a16' }}>
      <canvas ref={canvas} style={{ width, height, display: 'block' }} />
      <figcaption className="text-[11px]" style={{ width }}>
        <b>{title}</b> {error || view?.summary}
        {picked && <i> Picked: {picked.label}</i>}
        <span className="mt-1 flex flex-wrap gap-1">
          <button type="button" className="border px-1" onClick={() => view?.reveal(2200)}>Build</button>
          <button type="button" className="border px-1" onClick={() => view?.light(null)}>All</button>
          {view?.parts.slice(0, 14).map((p) => (
            <button type="button" key={p.id} className="border px-1" onClick={() => view.light(p.id)}>
              {p.label}
            </button>
          ))}
        </span>
      </figcaption>
    </figure>
  );
}

export function ModelsPreview() {
  const query = new URLSearchParams(window.location.search);
  const only = query.get('only')?.toLowerCase().split(',');
  const theme = query.get('theme');
  const width = Number(query.get('w')) || 340, height = Number(query.get('h')) || 250;
  const shown = SAMPLES.filter(([title]) => !only || only.some((o) => title.toLowerCase().includes(o)));
  return (
    <main className="flex h-screen flex-wrap content-start gap-2 overflow-auto p-2" style={{ background: theme === 'dark' ? '#171512' : '#f5f0e6' }}>
      {shown.flatMap(([title, spec]) => ['light', 'dark'].filter((t) => !theme || t === theme).map((t) => <Sample key={title + t} title={title} spec={spec} dark={t === 'dark'} width={width} height={height} />))}
    </main>
  );
}
