/*
 * The periodic table the models need: names, electron shells, valence
 * electrons, electronegativity (Pauling) and covalent radii for single, double
 * and triple bonds (Pyykko and Atsumi, 2009, in angstroms).
 */

const SYMBOLS =
  'H He Li Be B C N O F Ne Na Mg Al Si P S Cl Ar K Ca Sc Ti V Cr Mn Fe Co Ni Cu Zn Ga Ge As Se Br Kr Rb Sr Y Zr Nb Mo Tc Ru Rh Pd Ag Cd In Sn Sb Te I Xe Cs Ba La Ce Pr Nd Pm Sm Eu Gd Tb Dy Ho Er Tm Yb Lu Hf Ta W Re Os Ir Pt Au Hg Tl Pb Bi Po At Rn Fr Ra Ac Th Pa U Np Pu Am Cm Bk Cf Es Fm Md No Lr Rf Db Sg Bh Hs Mt Ds Rg Cn Nh Fl Mc Lv Ts Og'.split(' ');

const NAMES =
  'hydrogen helium lithium beryllium boron carbon nitrogen oxygen fluorine neon sodium magnesium aluminum silicon phosphorus sulfur chlorine argon potassium calcium scandium titanium vanadium chromium manganese iron cobalt nickel copper zinc gallium germanium arsenic selenium bromine krypton rubidium strontium yttrium zirconium niobium molybdenum technetium ruthenium rhodium palladium silver cadmium indium tin antimony tellurium iodine xenon cesium barium lanthanum cerium praseodymium neodymium promethium samarium europium gadolinium terbium dysprosium holmium erbium thulium ytterbium lutetium hafnium tantalum tungsten rhenium osmium iridium platinum gold mercury thallium lead bismuth polonium astatine radon francium radium actinium thorium protactinium uranium neptunium plutonium americium curium berkelium californium einsteinium fermium mendelevium nobelium lawrencium rutherfordium dubnium seaborgium bohrium hassium meitnerium darmstadtium roentgenium copernicium nihonium flerovium moscovium livermorium tennessine oganesson'.split(' ');

const Z = new Map(SYMBOLS.map((s, i) => [s, i + 1]));

export const isElement = (s: string): boolean => Z.has(s);
export const atomicNumber = (s: string): number => Z.get(s) ?? 0;
export const elementName = (s: string): string => NAMES[atomicNumber(s) - 1] ?? s;

/** "na", "NA" and "Sodium" are all Na. Null when there is no such element. */
export function findElement(text: string): string | null {
  const t = text.trim();
  const symbol = t.slice(0, 1).toUpperCase() + t.slice(1).toLowerCase();
  if (Z.has(symbol)) return symbol;
  const spelled = { aluminium: 'aluminum', sulphur: 'sulfur', caesium: 'cesium' }[t.toLowerCase()] ?? t.toLowerCase();
  const i = NAMES.indexOf(spelled);
  return i < 0 ? null : SYMBOLS[i]!;
}

/* ------------------------------------------------------------- electrons */

/** Subshells in the order they fill, as [n, l]. */
const FILL: [number, number][] = [];
for (let sum = 1; sum <= 8; sum++) for (let l = Math.min(3, sum - 1); l >= 0; l--) if (sum - l > l) FILL.push([sum - l, l]);

/** Where the real ground state differs from the filling order: electrons moved from one subshell to another. */
const MOVED: Record<string, [from: string, to: string, n: number]> = {
  Cr: ['4s', '3d', 1], Cu: ['4s', '3d', 1], Nb: ['5s', '4d', 1], Mo: ['5s', '4d', 1], Ru: ['5s', '4d', 1], Rh: ['5s', '4d', 1], Pd: ['5s', '4d', 2], Ag: ['5s', '4d', 1],
  La: ['4f', '5d', 1], Ce: ['4f', '5d', 1], Gd: ['4f', '5d', 1], Pt: ['6s', '5d', 1], Au: ['6s', '5d', 1],
  Ac: ['5f', '6d', 1], Th: ['5f', '6d', 2], Pa: ['5f', '6d', 1], U: ['5f', '6d', 1], Np: ['5f', '6d', 1], Cm: ['5f', '6d', 1], Lr: ['6d', '7p', 1],
};

function subshells(z: number): Map<string, number> {
  const out = new Map<string, number>();
  let left = z;
  for (const [n, l] of FILL) {
    if (left <= 0) break;
    const e = Math.min(left, 4 * l + 2);
    out.set(`${n}${'spdf'[l]}`, e);
    left -= e;
  }
  const moved = MOVED[SYMBOLS[z - 1]!];
  if (moved) {
    out.set(moved[0], out.get(moved[0])! - moved[2]);
    out.set(moved[1], (out.get(moved[1]) ?? 0) + moved[2]);
  }
  return out;
}

/** Electrons in each shell from the inside out. An ion loses its outermost electrons first (4s before 3d). */
export function shells(symbol: string, charge = 0): number[] {
  const z = atomicNumber(symbol);
  const electrons = z - charge;
  if (electrons < 0 || electrons > 118) throw new Error(`${cap(elementName(symbol))} has ${z} electrons, so it cannot have a charge of ${chargeText(charge)}.`);
  const sub = subshells(charge < 0 ? electrons : z);
  for (let gone = charge; gone > 0; ) {
    const outer = [...sub].filter(([, e]) => e > 0).sort(([a], [b]) => Number(b[0]) - Number(a[0]) || 'spdf'.indexOf(b[1]!) - 'spdf'.indexOf(a[1]!))[0]!;
    const e = Math.min(gone, outer[1]);
    sub.set(outer[0], outer[1] - e);
    gone -= e;
  }
  const out: number[] = [];
  for (const [name, e] of sub) out[Number(name[0]) - 1] = (out[Number(name[0]) - 1] ?? 0) + e;
  const full = Array.from(out, (e) => e ?? 0);
  while (full.length && full[full.length - 1] === 0) full.pop();
  return full;
}

/** Electrons an atom brings to its bonds: its group for the main groups and the early transition metals. */
export function valence(symbol: string): number {
  const z = atomicNumber(symbol);
  const s = shells(symbol);
  const outer = s[s.length - 1]!;
  if (z === 2) return 2;
  if (!isTransition(symbol)) return outer;
  // Groups 3 to 11 use their d electrons too; zinc, cadmium and mercury use only the outer two.
  const group = groupOf(z);
  return group === 12 ? 2 : group;
}

function groupOf(z: number): number {
  for (const [first, last] of [[21, 30], [39, 48], [72, 80], [104, 112]] as const) if (z >= first && z <= last) return z - last + 12;
  return z === 57 || z === 89 || (z >= 58 && z <= 71) || (z >= 90 && z <= 103) ? 3 : 0;
}

export const isTransition = (symbol: string): boolean => groupOf(atomicNumber(symbol)) > 0;

/** The row of the table; from the third on, an atom can hold more than eight electrons. */
export const period = (symbol: string): number => [2, 10, 18, 36, 54, 86, 118].findIndex((last) => atomicNumber(symbol) <= last) + 1;

const NOT_METALS = new Set('H He B C N O F Ne Si P S Cl Ar Ge As Se Br Kr Te I Xe At Rn'.split(' '));
export const isMetal = (symbol: string): boolean => !NOT_METALS.has(symbol);

/* ----------------------------------------------------------------- bonds */

const EN: Record<string, number> = {
  H: 2.2, Li: 0.98, Be: 1.57, B: 2.04, C: 2.55, N: 3.04, O: 3.44, F: 3.98, Na: 0.93, Mg: 1.31, Al: 1.61, Si: 1.9, P: 2.19, S: 2.58, Cl: 3.16, K: 0.82, Ca: 1.0, Sc: 1.36, Ti: 1.54, V: 1.63, Cr: 1.66, Mn: 1.55, Fe: 1.83, Co: 1.88, Ni: 1.91, Cu: 1.9, Zn: 1.65, Ga: 1.81, Ge: 2.01, As: 2.18, Se: 2.55, Br: 2.96, Kr: 3.0, Zr: 1.33, Nb: 1.6, Mo: 2.16, Tc: 1.9, Ru: 2.2, Rh: 2.28, Pd: 2.2, Ag: 1.93, Cd: 1.69, In: 1.78, Sn: 1.96, Sb: 2.05, Te: 2.1, I: 2.66, Xe: 2.6, Hf: 1.3, Ta: 1.5, W: 2.36, Re: 1.9, Os: 2.2, Ir: 2.2, Pt: 2.28, Au: 2.54, Hg: 2.0, Tl: 1.62, Pb: 2.33, Bi: 2.02,
};
export const electronegativity = (symbol: string): number => EN[symbol] ?? 1.3;

/** [single, double, triple]; a missing one falls back to the bond before it, a little shorter. */
const RADII: Record<string, [number, number?, number?]> = {
  H: [0.32], He: [0.46], Li: [1.33], Be: [1.02, 0.9], B: [0.85, 0.78, 0.73], C: [0.75, 0.67, 0.6], N: [0.71, 0.6, 0.54], O: [0.63, 0.57, 0.53], F: [0.64, 0.59], Ne: [0.67], Na: [1.55], Mg: [1.39], Al: [1.26, 1.13], Si: [1.16, 1.07, 1.02], P: [1.11, 1.02, 0.94], S: [1.03, 0.94, 0.95], Cl: [0.99, 0.95, 0.93], Ar: [0.96], K: [1.96], Ca: [1.71], Sc: [1.48, 1.16], Ti: [1.36, 1.17, 1.08], V: [1.34, 1.12, 1.06], Cr: [1.22, 1.11, 1.03], Mn: [1.19, 1.05, 1.03], Fe: [1.16, 1.09, 1.02], Co: [1.11, 1.03], Ni: [1.1, 1.01], Cu: [1.12, 1.15], Zn: [1.18, 1.2], Ga: [1.24, 1.17], Ge: [1.21, 1.11], As: [1.21, 1.14, 1.06], Se: [1.16, 1.07, 1.07], Br: [1.14, 1.09], Kr: [1.17, 1.21], Mo: [1.38, 1.21, 1.13], Tc: [1.28, 1.2], Ru: [1.25, 1.14], Pd: [1.2, 1.17], Ag: [1.28, 1.39], Cd: [1.36, 1.44], In: [1.42, 1.36], Sn: [1.4, 1.3], Sb: [1.4, 1.33], Te: [1.36, 1.28], I: [1.33, 1.29], Xe: [1.31, 1.35], W: [1.37, 1.2, 1.15], Re: [1.31, 1.19], Os: [1.29, 1.16], Pt: [1.23, 1.12], Au: [1.24, 1.21], Hg: [1.33, 1.42], Tl: [1.44], Pb: [1.44, 1.35], Bi: [1.51, 1.41],
};

function radius(symbol: string, order: number): number {
  const r = RADII[symbol] ?? [1.4];
  return (order >= 3 ? r[2] : undefined) ?? (order >= 2 ? r[1] : undefined) ?? r[0] * (1 - 0.05 * (order - 1));
}

/** The length of a bond in angstroms. A shared bond (order 1.33 in nitrate) falls between the whole ones. */
export function bondLength(a: string, b: string, order: number): number {
  if (a === 'H' && b === 'H') return 0.74;
  const low = Math.max(1, Math.floor(order));
  const at = (o: number) => radius(a, o) + radius(b, o);
  return at(low) + (at(low + 1) - at(low)) * Math.max(0, order - low);
}

/* ------------------------------------------------------------------ text */

export const cap = (s: string): string => s.slice(0, 1).toUpperCase() + s.slice(1);

/** "2-", "+", "0": a charge as chemists write it. */
export function chargeText(charge: number): string {
  if (!charge) return '0';
  return `${Math.abs(charge) > 1 ? Math.abs(charge) : ''}${charge > 0 ? '+' : '-'}`;
}
