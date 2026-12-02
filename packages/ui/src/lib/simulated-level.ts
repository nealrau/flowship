/*
 * Speech-like level source for demos, the gallery, and the browser mock.
 * Adapted from the simulated speech generator in chatcn's Waveform demo
 * (https://chatcn.dev, via 21st.dev): syllables at about four per second,
 * gaps between words, and a slow phrase contour, so a meter driven by it reads
 * as someone talking rather than noise.
 */
const fract = (x: number) => x - Math.floor(x);
const hash = (n: number, seed: number) => fract(Math.sin(n * 12.9898 + seed * 78.233) * 43758.5453);

export interface SimulatedLevel {
  getLevel: () => number;
  setSpeaking: (speaking: boolean) => void;
}

export function createSimulatedLevel({ seed = 1, syllableRate = 4.2, loudness = 0.8, floor = 0.02 } = {}): SimulatedLevel {
  let speaking = true;
  let envelope = floor;
  let last = 0;
  let phase = 0;

  const target = (t: number) => {
    if (!speaking) return floor + 0.01 * (0.5 + 0.5 * Math.sin(t * 7.3 + seed));
    const k = Math.floor(phase);
    const u = phase - k;
    let amp = 0.45 + 0.55 * hash(k, seed);
    if (hash(k * 1.7 + 3, seed) < 0.17) amp *= 0.08;
    const shape = u < 0.22 ? (u / 0.22) ** 0.7 : (1 - (u - 0.22) / 0.78) ** 1.5;
    const contour = 0.78 + 0.22 * Math.sin(t * 0.55 + seed * 2);
    return loudness * contour * (0.12 + 0.88 * amp * shape);
  };

  return {
    getLevel() {
      const now = performance.now();
      if (now - last < 8) return envelope;
      const dt = last ? Math.min(0.1, (now - last) / 1000) : 1 / 60;
      last = now;
      const k = Math.floor(phase);
      phase += dt * syllableRate * (0.8 + 0.4 * hash(k * 3.1, seed));
      const goal = target(now / 1000);
      envelope += (goal - envelope) * (1 - Math.exp(-(goal > envelope ? 28 : 9) * dt));
      return envelope;
    },
    setSpeaking(next) {
      speaking = next;
    },
  };
}
