/*
 * Molecules from a formula and a charge, the way a general chemistry course
 * builds them: count the valence electrons, join the atoms to the least
 * electronegative one, fill the octets, then share lone pairs as double bonds.
 *
 * Where textbooks differ, the form with the smallest formal charges is used,
 * with any negative charge on the most electronegative atom. So sulfate has two
 * S=O and two S-O (not four single bonds), perchlorate three Cl=O, phosphate
 * one P=O. Atoms from the third row on may hold more than eight electrons;
 * boron, beryllium and aluminum may hold fewer (BF3 has three single bonds).
 * When several placings of the double bonds are equally good, one is returned
 * and every bond that differs between them is marked `resonant`; lengths and
 * angles use the average, so all four S-O bonds come out equal.
 *
 * An electron alone (NO, NO2, ClO2) goes on the least electronegative atom.
 * `lonePairs` counts whole pairs only; ask `unpaired` for the odd one.
 */
import type { ModelSpec } from '../ops';
import type { Atom, Bond, Molecule } from './types';
import { atomicNumber, bondLength, cap, chargeText, electronegativity, elementName, findElement, isElement, isMetal, isTransition, period, valence } from './elements';
import { KNOWN, USUAL, smiles, type Skeleton } from './known';
import { degrees, place, sub, type Link, type Site, type Vec } from './shape';

export type MoleculeSpec = Omit<Extract<ModelSpec, { kind: 'molecule' }>, 'kind'>;

const MAX_ATOMS = 80;

/** Angles measured in real molecules, for the bent and pyramidal ones (degrees, between two bonds at the centre). */
const MEASURED: Record<string, number> = {
  'H2O|0': 104.5, 'H3N|0': 107, 'H3O|1': 107, 'H2N|-1': 104.5, 'H2S|0': 92.1, 'H2Se|0': 91, 'H3P|0': 93.5, 'AsH3|0': 91.8, 'F3N|0': 102.2, 'Cl3N|0': 107.1, 'F3P|0': 97.8, 'Cl3P|0': 100.3, 'Br3P|0': 101, 'F2O|0': 103.1, 'Cl2O|0': 110.9, 'Cl2S|0': 103, 'O2S|0': 119.3, 'O3|0': 116.8, 'NO2|0': 134.1, 'NO2|-1': 115.4, 'ClO2|0': 117.4, 'ClO2|-1': 111, 'ClO3|-1': 106.7, 'BrO3|-1': 104, 'IO3|-1': 100, 'O3S|-2': 105.7, 'O3Xe|0': 103,
};

/* -------------------------------------------------------------- formulas */

const SMALL: Record<string, string> = { '⁺': '+', '⁻': '-', '−': '-', '–': '-' };
const SUP = '⁰¹²³⁴⁵⁶⁷⁸⁹';
const SUB = '₀₁₂₃₄₅₆₇₈₉';

interface Parsed {
  /** As written, without the charge: "CH3COO". */
  text: string;
  /** Elements in the order they first appear. */
  counts: Map<string, number>;
  charge: number | null;
}

/** Reads "SO4", "SO4^2-", "SO4 2-", "(CH3)2CO", "Hg2 2+" and the same in small figures. */
export function parseFormula(source: string): Parsed {
  let s = source.trim().replace(/[₀-₉]/g, (c) => String(SUB.indexOf(c)));
  s = s.replace(/[⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻]+/g, (run) => `^${[...run].map((c) => SMALL[c] ?? SUP.indexOf(c)).join('')}`);
  s = s.replace(/[−–]/g, '-').replace(/[_{}$]/g, '').replace(/^\[(.*)\]/, '$1');
  let charge: number | null = null;
  const read = (digits: string, sign: string) => (sign[0] === '+' ? 1 : -1) * (Number(digits) || sign.length);
  // A charge set apart by a caret, a space or brackets is plain to see.
  const apart = /(?:\^|\s)\(?(\d*)([+-]+)(\d*)\)?$/.exec(s) ?? /\((\d*)([+-])(\d*)\)$/.exec(s);
  if (apart) {
    charge = read(apart[1]! || apart[3]!, apart[2]!);
    s = s.slice(0, apart.index);
  } else {
    const end = /^(.*?)(\d*)([+-]+)$/.exec(s);
    if (end) {
      // "SO42-" is SO4 with 2-, "NO3-" is NO3 with 1-, and "Fe3+" is one iron with 3+.
      const [, body, digits, sign] = end as unknown as [string, string, string, string];
      const alone = isElement(body) && isMetal(body);
      const own = alone && digits.length === 1 ? digits : digits.length > 1 ? digits.slice(-1) : '';
      charge = read(own, sign);
      s = body + digits.slice(0, digits.length - own.length);
    }
  }
  s = s.replace(/[\s^]/g, '');
  if (/[·.*]/.test(s)) throw new Error(`"${source}" is more than one substance. Show them one at a time.`);
  // "no3" with no capitals at all is meant as NO3.
  if (s && !/[A-Z]/.test(s)) s = s.toUpperCase();
  const counts = new Map<string, number>();
  let i = 0;
  const bad = () => new Error(`"${source}" is not a formula that can be read.`);
  const group = (depth: number): Map<string, number> => {
    const here = new Map<string, number>();
    while (i < s.length && s[i] !== ')') {
      let inner: Map<string, number>;
      if (s[i] === '(') {
        if (depth > 4) throw bad();
        i++;
        inner = group(depth + 1);
        if (s[i++] !== ')') throw bad();
      } else {
        const two = s.slice(i, i + 2);
        const symbol = /^[A-Z][a-z]$/.test(two) ? two : s[i]!;
        if (!isElement(symbol)) throw /^[A-Z]/.test(symbol) ? new Error(`There is no element "${symbol}".`) : bad();
        i += symbol.length;
        inner = new Map([[symbol, 1]]);
      }
      const digits = /^\d+/.exec(s.slice(i))?.[0] ?? '';
      i += digits.length;
      const times = digits ? Number(digits) : 1;
      for (const [e, n] of inner) here.set(e, (here.get(e) ?? 0) + n * times);
    }
    return here;
  };
  for (const [e, n] of group(0)) counts.set(e, n);
  if (i < s.length || !counts.size) throw bad();
  if ([...counts.values()].some((n) => n === 0)) throw bad();
  return { text: s, counts, charge };
}

/** The atoms counted, in alphabetical order: "C2H6O". One key for every way to write a formula. */
function composition(counts: Map<string, number>): string {
  return [...counts].sort(([a], [b]) => (a < b ? -1 : 1)).map(([e, n]) => e + (n > 1 ? n : '')).join('');
}

const tidy = (name: string) => name.toLowerCase().replace(/\b(ion|molecule|gas|anion|cation)\b/g, '').replace(/\s+/g, ' ').trim();

const INDEX = KNOWN.map((k) => ({ ...k, key: composition(parseFormula(k.formulas[0]!).counts), tidy: k.names.map(tidy) }));
type Entry = (typeof INDEX)[number];

/** The species meant: by name first, then by the spelling of its formula, then by its atoms. */
function lookUp(parsed: Parsed | null, name: string | undefined, charge: number | undefined): { entry: Entry | null; charge: number } {
  const key = parsed ? composition(parsed.counts) : null;
  const called = name ? tidy(name) : '';
  const named = INDEX.find((k) => k.tidy.includes(called) && (!key || k.key === key));
  // "nitrate" with its charge left out, or left at 0, is still the ion.
  if (named && (!charge || charge === named.charge)) return { entry: named, charge: named.charge };
  if (!key) throw new Error(name ? `Flow does not know the formula of ${name}. Give its formula.` : 'A molecule needs a formula.');
  const same = INDEX.filter((k) => k.key === key && (charge === undefined || k.charge === charge));
  const spelled = same.filter((k) => k.formulas.includes(parsed!.text));
  const from = spelled.length ? spelled : same;
  const entry = from.find((k) => k.charge === 0) ?? from[0] ?? null;
  return { entry, charge: charge ?? entry?.charge ?? 0 };
}

/* -------------------------------------------------------------- electrons */

type Joint = [a: number, b: number];

interface Electrons {
  orders: number[];
  /** Electrons on each atom that are in no bond. */
  own: number[];
  formal: number[];
  odd: boolean;
  score: number;
}

/** Atoms that rest with fewer than eight electrons. */
const SHORT = new Set(['Be', 'B', 'Al', 'Ga', 'In', 'Tl', 'Ge', 'Sn', 'Pb']);
const HALOGENS = new Set(['F', 'Cl', 'Br', 'I', 'At']);

const mostBonds = (e: string): number => (e === 'H' || e === 'F' ? 1 : e === 'O' ? 3 : period(e) <= 2 ? 4 : Math.max(4, valence(e) + 1));

/** Shares out the electrons for these bond orders. Null when they do not fit. */
function share(elements: string[], joints: Joint[], orders: number[], charge: number): Electrons | null {
  const n = elements.length;
  const sum = Array<number>(n).fill(0), degree = Array<number>(n).fill(0);
  joints.forEach(([a, b], i) => {
    sum[a]! += orders[i]!;
    sum[b]! += orders[i]!;
    degree[a]!++;
    degree[b]!++;
  });
  let left = elements.reduce((t, e) => t + valence(e), 0) - charge - 2 * orders.reduce((a, b) => a + b, 0);
  if (left < 0) return null;
  const own = elements.map((e, i) => (e === 'H' ? Math.max(0, 2 - 2 * sum[i]!) : SHORT.has(e) || isTransition(e) ? 0 : Math.max(0, 8 - 2 * sum[i]!)));
  if (n === 1) own[0] = left;
  left -= own.reduce((a, b) => a + b, 0);
  let odd = false, radical = 0;
  const softest = (from: number[]) => from.sort((i, j) => electronegativity(elements[i]!) - electronegativity(elements[j]!))[0];
  if (left < 0) {
    if (left < -1) return null;
    const at = softest(elements.map((_, i) => i).filter((i) => own[i]! > 0));
    if (at === undefined) return null;
    own[at]!--;
    odd = true;
    radical = 1 + electronegativity(elements[at]!);
  } else if (left > 0) {
    odd = left % 2 === 1;
    const room = elements.map((_, i) => i);
    const at =
      softest(room.filter((i) => SHORT.has(elements[i]!) && own[i]! + 2 * sum[i]! + left <= 8)) ??
      softest(room.filter((i) => period(elements[i]!) >= 3 && degree[i]! > 1 && !SHORT.has(elements[i]!) && !isTransition(elements[i]!))) ??
      softest(room.filter((i) => isTransition(elements[i]!)));
    if (at === undefined) return null;
    own[at]! += left;
  }
  const formal = elements.map((e, i) => valence(e) - own[i]! - sum[i]!);
  // Smallest charges first; then the negative ones where they are held most tightly.
  const score = 1000 * radical + formal.reduce((t, f, i) => t + 100 * f * f + f * electronegativity(elements[i]!), 0);
  return { orders, own, formal, odd, score };
}

interface Solved extends Electrons {
  /** Average order over the equally good structures. */
  mean: number[];
  resonant: boolean[];
}

/** Tries every way to place the double and triple bonds. `given`: the structure to keep, if it is as good as any. */
function solve(elements: string[], joints: Joint[], charge: number, given?: number[]): Solved | null {
  const free = joints.map(([a, b], i) => i).filter((i) => {
    const [a, b] = joints[i]!;
    const ends = (x: number) => joints.filter(([p, q]) => p === x || q === x).length;
    const single = (x: number) => elements[x] === 'H' || (HALOGENS.has(elements[x]!) && ends(x) === 1);
    return !single(a) && !single(b);
  });
  const orders = joints.map(() => 1);
  const sum = elements.map((_, i) => joints.filter(([a, b]) => a === i || b === i).length);
  const most = elements.map(mostBonds);
  let best: Electrons | null = null;
  let ties: number[][] = [];
  let looked = 0;
  const go = (k: number): void => {
    if (++looked > 60_000) return;
    if (k === free.length) {
      const e = share(elements, joints, [...orders], charge);
      if (!e) return;
      if (!best || e.score < best.score - 1e-6) {
        best = e;
        ties = [e.orders];
      } else if (e.score < best.score + 1e-6) ties.push(e.orders);
      return;
    }
    const i = free[k]!, [a, b] = joints[i]!;
    for (let o = 3; o >= 1; o--) {
      if (sum[a]! + o - 1 > most[a]! || sum[b]! + o - 1 > most[b]!) continue;
      orders[i] = o;
      sum[a]! += o - 1;
      sum[b]! += o - 1;
      go(k + 1);
      sum[a]! -= o - 1;
      sum[b]! -= o - 1;
    }
    orders[i] = 1;
  };
  go(0);
  let found = best as Electrons | null;
  const kept = given && share(elements, joints, given, charge);
  if (kept) {
    if (looked > 60_000 || !found || kept.score > found.score + 1e-6) ties = [given];
    found = kept;
  }
  if (!found) return null;
  const mean = joints.map((_, i) => ties.reduce((t, o) => t + o[i]!, 0) / ties.length);
  return { ...found, mean, resonant: joints.map((_, i) => ties.some((o) => o[i] !== ties[0]![i])) };
}

/* ------------------------------------------------------------- connections */

/** Joins the atoms of a formula with one centre. Throws when the formula alone does not say how they join. */
function star(counts: Map<string, number>, charge: number, shown: string): { elements: string[]; joints: Joint[] } {
  const open = () => new Error(`${shown} alone does not say how its atoms are joined. Give its atoms and bonds.`);
  const elements: string[] = [];
  const joints: Joint[] = [];
  const join = (e: string, to: number) => joints.push([to, elements.push(e) - 1]);
  const total = [...counts.values()].reduce((a, b) => a + b, 0);
  const h = counts.get('H') ?? 0;
  const heavy = [...counts].filter(([e]) => e !== 'H');
  const heavies = heavy.reduce((t, [, n]) => t + n, 0);
  if (total === 1) return { elements: [[...counts.keys()][0]!], joints };
  for (const [e] of heavy) if (e === 'He' || e === 'Ne' || e === 'Ar') throw new Error(`${cap(elementName(e))} does not make bonds, because its outer shell is already full.`);
  if (!heavy.length) {
    if (h !== 2) throw new Error(`Hydrogen can make only one bond, so ${shown} cannot hold together.`);
    return { elements: ['H', 'H'], joints: [[0, 1]] };
  }
  const salt = [...counts.keys()].some((e) => isMetal(e) && !isTransition(e) && !SHORT.has(e)) || (charge === 0 && h >= 4 && counts.get('N') === 1 && heavies > 1 && !counts.has('C'));
  if (salt && (heavy.length > 1 || h)) throw new Error(`${shown} is made of ions held in a crystal, not of separate molecules. Show one of its ions instead.`);
  if (heavy.length === 1 && !h) {
    const [e, n] = heavy[0]!;
    if (n > 3) throw open();
    for (let i = 0; i < n; i++) elements.push(e);
    // Three of a kind: one in the middle.
    return { elements, joints: n === 2 ? [[0, 1]] : [[1, 0], [1, 2]] };
  }
  const bridged = heavy.find(([e, n]) => e !== 'O' && n === 2);
  if (bridged && heavy.length === 2 && counts.get('O') === 7 && !h) {
    for (let side = 0; side < 2; side++) elements.push(bridged[0]);
    const o = elements.push('O') - 1;
    joints.push([0, o], [1, o]);
    for (let i = 0; i < 6; i++) join('O', i % 2);
    return { elements, joints };
  }
  const middles = heavy.filter(([e, n]) => n === 1 && (e !== 'F' || heavies === 1)).sort(([a], [b]) => electronegativity(a) - electronegativity(b));
  // HOCl: the oxygen holds both ends together.
  const centre = h && heavies === 2 && counts.get('O') === 1 && middles.some(([e]) => HALOGENS.has(e)) ? 'O' : middles[0]?.[0];
  if (!centre || total > 13) throw open();
  const ends = heavy.flatMap(([e, n]) => Array<string>(e === centre ? 0 : n).fill(e));
  if (isTransition(centre) && ends.some((e) => e !== 'O' && !HALOGENS.has(e))) throw open();
  elements.push(centre);
  for (const e of ends) join(e, 0);
  const oxygens = elements.map((e, i) => (i && e === 'O' ? i : 0)).filter(Boolean);
  const reach = ends.filter((e) => !HALOGENS.has(e)).length;
  let onOxygen = Math.min(h, oxygens.length);
  if (centre === 'C') {
    if (h && reach > 1 && !(oxygens.length === 3 && reach === 3)) throw open();
    if (reach < 2) onOxygen = 0;
  }
  for (let i = 0; i < h; i++) join('H', i < onOxygen ? oxygens[i]! : 0);
  const bonds = joints.filter(([a]) => a === 0).length;
  if (period(centre) <= 2 && bonds > 4) throw new Error(`${cap(elementName(centre))} can make at most 4 bonds, so ${shown} with ${bonds} cannot exist.`);
  return { elements, joints };
}

/* ---------------------------------------------------------------- explicit */

/** Atoms and bonds as given. Fills in left-out hydrogens and the charge when only one answer makes sense. */
function explicit(spec: MoleculeSpec): { elements: string[]; joints: Joint[]; charge: number; solved: Solved } {
  const elements = spec.atoms!.map((a) => {
    const e = typeof a === 'string' ? findElement(a.replace(/[^A-Za-z]/g, '')) : null;
    if (!e) throw new Error(`There is no element "${String(a)}".`);
    return e;
  });
  if (elements.length > MAX_ATOMS) throw new Error(`That molecule has more than ${MAX_ATOMS} atoms, too many to see.`);
  const joints: Joint[] = [];
  const orders: number[] = [];
  let loose = false;
  for (const bond of spec.bonds ?? []) {
    const [a, b, o = 1] = bond;
    if (!Number.isInteger(a) || !Number.isInteger(b) || a === b || !elements[a] || !elements[b]) throw new Error('A bond joins an atom that is not there.');
    if (joints.some(([p, q]) => (p === a && q === b) || (p === b && q === a))) continue;
    if (!Number.isInteger(o) || o < 1 || o > 3) loose = true;
    joints.push([a, b]);
    orders.push(Math.min(3, Math.max(1, Math.floor(Number(o) || 1))));
  }
  const reached = new Set([0]);
  for (let grew = true; grew; ) {
    grew = false;
    for (const [a, b] of joints) if (reached.has(a) !== reached.has(b)) reached.add(a).add(b), (grew = true);
  }
  if (reached.size < elements.length) throw new Error('Some atoms are not joined to the rest.');
  elements.forEach((e, i) => {
    const bonds = joints.reduce((t, [a, b], k) => t + (a === i || b === i ? orders[k]! : 0), 0);
    const most = e === 'H' || e === 'F' ? 1 : period(e) <= 2 ? 4 : Infinity;
    if (bonds > most) throw new Error(`${cap(elementName(e))} can make at most ${most} bond${most > 1 ? 's' : ''}, not ${bonds}.`);
  });
  const done = (charge: number, solved: Solved) => ({ elements, joints, charge, solved });
  const asked = spec.charge;
  const charge = asked ?? 0;
  const given = loose ? undefined : orders;
  const kept = given && share(elements, joints, given, charge);
  if (kept && !kept.odd) return done(charge, solve(elements, joints, charge, given)!);
  const again = solve(elements, joints, charge);
  if (again && !again.odd) return done(charge, again);
  if (!charge) {
    // Carbon written without its hydrogens: fill them in, as chemists read it.
    if (elements.includes('C') && !elements.includes('H')) {
      const full = elements.length;
      for (let i = 0; i < full; i++) {
        const used = joints.reduce((t, [a, b], k) => t + (a === i || b === i ? orders[k]! : 0), 0);
        const want = (USUAL[elements[i]!]?.find((v) => v >= used) ?? used) - used;
        for (let k = 0; k < want; k++) {
          joints.push([i, elements.push('H') - 1]);
          orders.push(1);
        }
      }
      const filled = solve(elements, joints, 0, orders);
      if (filled && !filled.odd) return done(0, filled);
      elements.length = full;
      joints.splice(joints.findIndex(([, b]) => b >= full));
      orders.length = joints.length;
    }
    // Every shell full with the bonds as drawn: the electrons that takes are the charge.
    if (asked === undefined) {
      for (const q of [-1, 1, -2, 2, -3, 3, -4]) {
        const e = share(elements, joints, orders, q);
        if (e && !e.odd) return done(q, solve(elements, joints, q, orders)!);
      }
    }
  }
  const radical = again ?? solve(elements, joints, charge, given);
  if (radical) return done(charge, radical);
  if (elements.some(isTransition)) {
    // A metal complex does not follow the octet rule: keep the bonds, and let the metal carry what is left.
    const own = elements.map((e, i) => (isTransition(e) || SHORT.has(e) || e === 'H' ? 0 : Math.max(0, 8 - 2 * joints.reduce((t, [a, b], k) => t + (a === i || b === i ? orders[k]! : 0), 0))));
    const formal = elements.map((e, i) => valence(e) - own[i]! - joints.reduce((t, [a, b], k) => t + (a === i || b === i ? orders[k]! : 0), 0));
    const metal = elements.findIndex(isTransition);
    formal[metal]! += charge - formal.reduce((a, b) => a + b, 0);
    return done(charge, { orders, own, formal, odd: false, score: 0, mean: [...orders], resonant: orders.map(() => false) });
  }
  throw new Error(`Those atoms and bonds${charge ? ` with a charge of ${chargeText(charge)}` : ''} do not give every atom a full outer shell.`);
}

/* ------------------------------------------------------------------ result */

/** Electrons an atom has alone (1 on the nitrogen of NO2), which `lonePairs` leaves out. */
export function unpaired(m: Molecule, atom: number): number {
  const a = m.atoms[atom]!;
  const bonds = m.bonds.reduce((t, b) => t + (b.a === atom || b.b === atom ? b.order : 0), 0);
  return (((valence(a.element) - a.formalCharge - bonds) % 2) + 2) % 2;
}

/** Valence electrons in the whole molecule. */
export const valenceElectrons = (m: Molecule): number => m.atoms.reduce((t, a) => t + valence(a.element), 0) - m.charge;

const SHAPES: Record<string, string> = {
  '2,0': 'linear', '3,0': 'trigonal planar', '2,1': 'bent', '4,0': 'tetrahedral', '3,1': 'trigonal pyramidal', '2,2': 'bent', '5,0': 'trigonal bipyramidal', '4,1': 'seesaw', '3,2': 'T-shaped', '2,3': 'linear', '6,0': 'octahedral', '5,1': 'square pyramidal', '4,2': 'square planar', '3,3': 'T-shaped', '2,4': 'linear', '7,0': 'pentagonal bipyramidal', '6,1': 'distorted octahedral', '5,2': 'pentagonal planar', '8,0': 'square antiprismatic',
};

/** The atom all the others hang from, if the molecule has just one. An OH group counts as one thing. */
function centreOf(elements: string[], to: number[][]): number | null {
  if (elements.length < 3) return null;
  const heavy = elements.map((_, i) => i).filter((i) => elements[i] !== 'H');
  const hydrogens = (i: number) => to[i]!.filter((j) => elements[j] === 'H').length;
  const fits = heavy.filter((c) => {
    if (to[c]!.length < 2) return false;
    const others = heavy.filter((i) => i !== c);
    return others.every((i) => to[c]!.includes(i) && to[i]!.length - 1 === hydrogens(i) && hydrogens(i) <= (others.length > 1 ? 1 : 0));
  });
  return fits.length === 1 ? fits[0]! : null;
}

/** Builds a molecule. Throws a plain sentence when it cannot exist or the formula leaves it open. */
export function molecule(spec: MoleculeSpec): Molecule {
  let elements: string[], joints: Joint[], charge: number, solved: Solved | null, formula: string;
  let entry: Entry | null = null;
  if (spec.atoms?.length) {
    ({ elements, joints, charge, solved } = explicit(spec));
    const counts = new Map<string, number>();
    for (const e of elements) counts.set(e, (counts.get(e) ?? 0) + 1);
    formula = spec.formula ? parseFormula(spec.formula).text : hill(counts);
    const key = composition(counts);
    entry = INDEX.filter((k) => k.key === key && k.charge === charge).find((k, _, all) => all.length === 1 && !k.smiles) ?? null;
  } else {
    const parsed = spec.formula?.trim() ? parseFormula(spec.formula) : null;
    const asked = spec.charge ?? parsed?.charge ?? undefined;
    if (asked !== undefined && (!Number.isInteger(asked) || Math.abs(asked) > 8)) throw new Error('A charge is a small whole number.');
    ({ entry, charge } = lookUp(parsed, spec.name, asked));
    const read = parsed ?? parseFormula(entry!.formulas[0]!);
    // "P2O5" is the old name of P4O10; draw what is really there.
    formula = parsed && composition(read.counts) === entry?.key ? read.text : (entry?.formulas[0] ?? read.text);
    const total = [...read.counts.values()].reduce((a, b) => a + b, 0);
    if (total > MAX_ATOMS) throw new Error(`${formula} has more than ${MAX_ATOMS} atoms, too many to see.`);
    let given: number[] | undefined;
    if (entry?.smiles) {
      const s: Skeleton = smiles(entry.smiles);
      elements = s.elements;
      joints = s.bonds.map(([a, b]): Joint => [a, b]);
      given = s.bonds.map(([, , o]) => o);
    } else ({ elements, joints } = star(read.counts, charge, formula));
    solved = solve(elements, joints, charge, given);
    if (!solved || (elements.length === 1 && (solved.own[0]! < 0 || solved.own[0]! > 18))) throw new Error(wrong(formula, read.counts, charge));
  }
  return assemble(elements, joints, charge, solved, formula, spec.name?.trim() || entry?.names[0] || formula);
}

/** Why the electrons do not fit, and which charge does. */
function wrong(formula: string, counts: Map<string, number>, charge: number): string {
  const key = composition(counts);
  const real = INDEX.find((k) => k.key === key && k.charge !== charge);
  const with_ = charge ? `a charge of ${chargeText(charge)}` : 'no charge';
  return `${formula} with ${with_} cannot give every atom a full outer shell.${real ? ` ${cap(real.names[0]!)} is ${real.formulas[0]}${real.charge ? ` ${chargeText(real.charge)}` : ''}.` : ''}`;
}

/** Carbon, then hydrogen, then the rest by letter: how a formula is written when nobody gave one. */
function hill(counts: Map<string, number>): string {
  const first = counts.has('C') ? ['C', 'H'] : [];
  return [...first.filter((e) => counts.has(e)), ...[...counts.keys()].filter((e) => !first.includes(e)).sort()].map((e) => e + (counts.get(e)! > 1 ? counts.get(e) : '')).join('');
}

function assemble(elements: string[], joints: Joint[], charge: number, s: Solved, formula: string, name: string): Molecule {
  const n = elements.length;
  const to: number[][] = elements.map(() => []);
  const via: number[][] = elements.map(() => []);
  joints.forEach(([a, b], i) => {
    to[a]!.push(b);
    via[a]!.push(i);
    to[b]!.push(a);
    via[b]!.push(i);
  });
  const centre = centreOf(elements, to);
  const counts = new Map<string, number>();
  for (const e of elements) counts.set(e, (counts.get(e) ?? 0) + 1);
  const measured = MEASURED[`${composition(counts)}|${charge}`];
  const pairs = elements.map((_, i) => Math.floor(s.own[i]! / 2));
  const shared = (i: number) => via[i]!.some((b) => s.mean[b]! > 1.01);
  // A nitrogen beside a double bond lends its pair to it and lies flat (amides, the bases of DNA).
  const lent = elements.map((e, i) => e === 'N' && to[i]!.length === 3 && pairs[i] === 1 && !shared(i) && to[i]!.some((j) => period(elements[j]!) === 2 && elements[j] !== 'O' && shared(j)));
  const sites: Site[] = elements.map((element, i) => {
    const metal = isTransition(element);
    const lonePairs = metal || lent[i] ? 0 : pairs[i]!;
    const bridge = element === 'O' && to[i]!.length === 2 && to[i]!.every((j) => period(elements[j]!) >= 3);
    return {
      element,
      to: to[i]!,
      around: { orders: via[i]!.map((b) => s.mean[b]!), pulls: to[i]!.map((j) => electronegativity(elements[j]!)), lonePairs, odd: !metal && s.own[i]! % 2 === 1, angle: i === centre ? measured : bridge ? 126 : undefined },
      flat: to[i]!.length === 3 && lonePairs === 0,
    };
  });
  const even = (i: number) => period(elements[i]!) === 2 && sites[i]!.flat && (shared(i) || lent[i]! || elements[i] === 'B');
  const links: Link[] = joints.map(([a, b], i) => {
    const stiff = s.mean[i]! > 1.01 && period(elements[a]!) === 2 && period(elements[b]!) === 2;
    const gives = (x: number) => even(x) || ((elements[x] === 'O' || elements[x] === 'N') && pairs[x]! > 0);
    return { a, b, length: bondLength(elements[a]!, elements[b]!, s.mean[i]!), stiff, eased: !stiff && ((even(a) && gives(b)) || (even(b) && gives(a))) };
  });
  const at = place(sites, links, centre);

  const seen = new Map<string, number>();
  const atoms: Atom[] = elements.map((element, i) => {
    const k = (seen.get(element) ?? 0) + 1;
    seen.set(element, k);
    return { id: counts.get(element)! > 1 ? `${element}${k}` : element, element, lonePairs: pairs[i]!, formalCharge: s.formal[i]!, at: at[i]! };
  });
  const bonds: Bond[] = joints.map(([a, b], i) => ({ a, b, order: s.orders[i]!, resonant: s.resonant[i]! }));
  let geometry = n === 2 ? 'linear' : '';
  let angle: number | null = null;
  if (centre !== null) {
    const around = sites[centre]!.around;
    geometry = SHAPES[`${around.orders.length},${around.lonePairs + (around.odd ? 1 : 0)}`] ?? '';
    angle = angleAt(at, centre, to[centre]!, around.orders.length + around.lonePairs <= 4);
  }
  return { name, formula, charge, atoms, bonds, geometry, angle };
}

/** The angle between the bonds at an atom: the average of them when the shape has one, else the smallest (90 in PCl5). */
function angleAt(at: Vec[], centre: number, to: number[], average: boolean): number {
  const dirs = to.map((j) => sub(at[j]!, at[centre]!));
  const all = dirs.flatMap((a, i) => dirs.slice(i + 1).map((b) => degrees(a, b)));
  return average ? all.reduce((a, b) => a + b, 0) / all.length : Math.min(...all);
}

const figure = (n: number) => String(Math.round(n * 10) / 10);

/** "Sulfate, SO4 2-: tetrahedral, bond angle 109.5 degrees". */
export function describe(m: Molecule): string {
  const title = `${cap(m.name)}${tidy(m.name) === tidy(m.formula) ? '' : `, ${m.formula}`}${m.charge ? ` ${chargeText(m.charge)}` : ''}`;
  const says: string[] = [];
  if (m.geometry && m.angle !== null) says.push(`${m.geometry}, bond angle ${figure(m.angle)} degrees`);
  else if (m.atoms.length === 2) {
    const order = m.bonds[0]!.order;
    says.push(`two atoms joined by a ${['single', 'double', 'triple'][order - 1]} bond`);
  } else if (m.atoms.length > 2) {
    const count = new Map<string, number>();
    for (const a of m.atoms) count.set(a.element, (count.get(a.element) ?? 0) + 1);
    says.push(`${[...count].sort(([a], [b]) => atomicNumber(b) - atomicNumber(a)).map(([e, k]) => `${k} ${elementName(e)}`).join(', ')}`);
  }
  if (m.bonds.some((b) => b.resonant)) says.push('double bonds shared between places');
  return says.length ? `${title}: ${says.join('; ')}` : title;
}
