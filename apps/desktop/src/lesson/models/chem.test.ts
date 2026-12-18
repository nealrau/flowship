import { describe, expect, it } from 'vitest';
import { bondLength, shells, valence } from './elements';
import { describe as describeMolecule, molecule, parseFormula, unpaired, valenceElectrons } from './chem';
import { KNOWN, smiles } from './known';
import { degrees, dot, cross, len, sub, unit, type Vec } from './shape';
import type { Molecule } from './types';

/** Electrons in bonds and on atoms, counted from the drawing. */
const drawn = (m: Molecule) => m.bonds.reduce((t, b) => t + 2 * b.order, 0) + m.atoms.reduce((t, a, i) => t + 2 * a.lonePairs + unpaired(m, i), 0);
const formal = (m: Molecule) => m.atoms.reduce((t, a) => t + a.formalCharge, 0);
const lone = (m: Molecule) => m.atoms.reduce((t, a) => t + a.lonePairs, 0);
const distance = (m: Molecule, a: number, b: number) => len(sub(m.atoms[a]!.at, m.atoms[b]!.at));
/** How far the atoms leave the best plane through the first three that are not in a line. */
function bulge(m: Molecule, only = (_: string) => true): number {
  const p = m.atoms.filter((a) => only(a.element)).map((a) => a.at);
  let best = Infinity;
  for (let i = 1; i < p.length; i++)
    for (let j = i + 1; j < p.length; j++) {
      const n = cross(sub(p[i]!, p[0]!), sub(p[j]!, p[0]!));
      if (len(n) < 0.3) continue;
      const u = unit(n);
      best = Math.min(best, Math.max(...p.map((q) => Math.abs(dot(sub(q, p[0]!), u)))));
    }
  return best;
}
const angleOf = (m: Molecule, a: string, c: string, b: string) => {
  const at = (id: string): Vec => m.atoms.find((x) => x.id === id)!.at;
  return degrees(sub(at(a), at(c)), sub(at(b), at(c)));
};

/**
 * Formula, charge, atoms, valence electrons, shape, angle (measured, degrees),
 * lone pairs on the centre, lone pairs in all, resonance.
 */
type Row = [formula: string, charge: number, atoms: number, electrons: number, shape: string, angle: number | null, onCentre: number, lonePairs: number, resonant: boolean];
const TABLE: Row[] = [
  ['NO3', -1, 4, 24, 'trigonal planar', 120, 0, 8, true],
  ['NO2', -1, 3, 18, 'bent', 115.4, 1, 6, true],
  ['NO2', 1, 3, 16, 'linear', 180, 0, 4, false],
  ['SO4', -2, 5, 32, 'tetrahedral', 109.5, 0, 10, true],
  ['SO3', -2, 4, 26, 'trigonal pyramidal', 106, 1, 9, true],
  ['PO4', -3, 5, 32, 'tetrahedral', 109.5, 0, 11, true],
  ['PO3', -3, 4, 26, 'trigonal pyramidal', 107, 1, 10, false],
  ['CO3', -2, 4, 24, 'trigonal planar', 120, 0, 8, true],
  ['ClO4', -1, 5, 32, 'tetrahedral', 109.5, 0, 9, true],
  ['ClO3', -1, 4, 26, 'trigonal pyramidal', 106.7, 1, 8, true],
  ['ClO2', -1, 3, 20, 'bent', 111, 2, 7, true],
  ['ClO', -1, 2, 14, 'linear', null, 3, 6, false],
  ['NH4', 1, 5, 8, 'tetrahedral', 109.5, 0, 0, false],
  ['H3O', 1, 4, 8, 'trigonal pyramidal', 107, 1, 1, false],
  ['OH', -1, 2, 8, 'linear', null, 3, 3, false],
  ['CN', -1, 2, 10, 'linear', null, 1, 2, false],
  ['SCN', -1, 3, 16, 'linear', 180, 0, 4, false],
  ['OCN', -1, 3, 16, 'linear', 180, 0, 4, false],
  ['N3', -1, 3, 16, 'linear', 180, 0, 4, false],
  ['O2', -2, 2, 14, 'linear', null, 3, 6, false],
  ['HCO3', -1, 5, 24, 'trigonal planar', 120, 0, 7, true],
  ['HSO4', -1, 6, 32, 'tetrahedral', 109.5, 0, 9, true],
  ['H2PO4', -1, 7, 32, 'tetrahedral', 109.5, 0, 9, true],
  ['MnO4', -1, 5, 32, 'tetrahedral', 109.5, 0, 9, true],
  ['CrO4', -2, 5, 32, 'tetrahedral', 109.5, 0, 10, true],
  ['BF4', -1, 5, 32, 'tetrahedral', 109.5, 0, 12, false],
  ['PF6', -1, 7, 48, 'octahedral', 90, 0, 18, false],
  ['I3', -1, 3, 22, 'linear', 180, 3, 9, false],
  ['SiO4', -4, 5, 32, 'tetrahedral', 109.5, 0, 12, false],
  ['BO3', -3, 4, 24, 'trigonal planar', 120, 0, 9, false],
  ['H2O', 0, 3, 8, 'bent', 104.5, 2, 2, false],
  ['NH3', 0, 4, 8, 'trigonal pyramidal', 107, 1, 1, false],
  ['CH4', 0, 5, 8, 'tetrahedral', 109.5, 0, 0, false],
  ['CO2', 0, 3, 16, 'linear', 180, 0, 4, false],
  ['CO', 0, 2, 10, 'linear', null, 1, 2, false],
  ['N2', 0, 2, 10, 'linear', null, 1, 2, false],
  ['O2', 0, 2, 12, 'linear', null, 2, 4, false],
  ['O3', 0, 3, 18, 'bent', 116.8, 1, 6, true],
  ['HCl', 0, 2, 8, 'linear', null, 3, 3, false],
  ['HCN', 0, 3, 10, 'linear', 180, 0, 1, false],
  ['H2S', 0, 3, 8, 'bent', 92.1, 2, 2, false],
  ['SO2', 0, 3, 18, 'bent', 119.3, 1, 5, false],
  ['SO3', 0, 4, 24, 'trigonal planar', 120, 0, 6, false],
  ['BF3', 0, 4, 24, 'trigonal planar', 120, 0, 9, false],
  ['BeCl2', 0, 3, 16, 'linear', 180, 0, 6, false],
  ['PCl3', 0, 4, 26, 'trigonal pyramidal', 100.3, 1, 10, false],
  ['PCl5', 0, 6, 40, 'trigonal bipyramidal', 90, 0, 15, false],
  ['SF6', 0, 7, 48, 'octahedral', 90, 0, 18, false],
  ['SF4', 0, 5, 34, 'seesaw', 87, 1, 13, false],
  ['ClF3', 0, 4, 28, 'T-shaped', 87.5, 2, 11, false],
  ['XeF2', 0, 3, 22, 'linear', 180, 3, 9, false],
  ['XeF4', 0, 5, 36, 'square planar', 90, 2, 14, false],
  ['IF7', 0, 8, 56, 'pentagonal bipyramidal', 72, 0, 21, false],
  ['CH2O', 0, 4, 12, 'trigonal planar', 120, 0, 2, false],
  ['CCl4', 0, 5, 32, 'tetrahedral', 109.5, 0, 12, false],
  ['HgCl2', 0, 3, 16, 'linear', 180, 0, 6, false],
  ['OF2', 0, 3, 20, 'bent', 103.1, 2, 8, false],
  ['HOCl', 0, 3, 14, 'bent', 103, 2, 5, false],
  ['N2O', 0, 3, 16, 'linear', 180, 0, 4, false],
];

describe('molecules with one centre', () => {
  it.each(TABLE)('%s with charge %i', (formula, charge, atoms, electrons, shape, angle, onCentre, pairs, resonant) => {
    const m = molecule({ formula, charge });
    expect(m.charge).toBe(charge);
    expect(m.atoms).toHaveLength(atoms);
    expect(valenceElectrons(m)).toBe(electrons);
    expect(drawn(m)).toBe(electrons);
    expect(formal(m)).toBe(charge);
    expect(m.geometry).toBe(shape);
    if (angle === null) expect(m.angle).toBeNull();
    else expect(Math.abs(m.angle! - angle)).toBeLessThanOrEqual(2);
    const degree = (i: number) => m.bonds.filter((b) => b.a === i || b.b === i).length;
    const centre = m.atoms.reduce((best, _, i) => (degree(i) > degree(best) ? i : best), 0);
    expect(m.atoms[centre]!.lonePairs).toBe(onCentre);
    expect(lone(m)).toBe(pairs);
    expect(m.bonds.some((b) => b.resonant)).toBe(resonant);
  });
});

describe('molecules with more than one centre', () => {
  it.each<[formula: string, charge: number, atoms: number, electrons: number, lonePairs: number, resonant: number]>([
    ['CH3COO', -1, 7, 24, 5, 2],
    ['C2H3O2', -1, 7, 24, 5, 2],
    ['C2O4', -2, 6, 34, 10, 4],
    ['S2O3', -2, 5, 32, 10, 3],
    ['Cr2O7', -2, 9, 56, 16, 6],
    ['P2O7', -4, 9, 56, 18, 6],
    ['Hg2', 2, 2, 2, 0, 0],
    ['C6H6', 0, 12, 30, 0, 6],
    ['C2H5OH', 0, 9, 20, 2, 0],
    ['C2H4', 0, 6, 12, 0, 0],
    ['C2H2', 0, 4, 10, 0, 0],
    ['H2O2', 0, 4, 14, 4, 0],
    ['N2O4', 0, 6, 34, 10, 4],
    ['C6H12O6', 0, 24, 72, 12, 0],
    ['C8H10N4O2', 0, 24, 74, 8, 0],
    ['P4O10', 0, 14, 80, 20, 0],
  ])('%s with charge %i', (formula, charge, atoms, electrons, pairs, resonant) => {
    const m = molecule({ formula, charge });
    expect(m.atoms).toHaveLength(atoms);
    expect(valenceElectrons(m)).toBe(electrons);
    expect(drawn(m)).toBe(electrons);
    expect(formal(m)).toBe(charge);
    expect(lone(m)).toBe(pairs);
    expect(m.bonds.filter((b) => b.resonant)).toHaveLength(resonant);
  });

  it('keeps benzene a flat even hexagon', () => {
    const m = molecule({ formula: 'C6H6' });
    expect(bulge(m)).toBeLessThan(0.05);
    const ring = m.bonds.filter((b) => b.resonant).map((b) => distance(m, b.a, b.b));
    expect(Math.max(...ring) - Math.min(...ring)).toBeLessThan(0.01);
    expect(ring[0]!).toBeCloseTo(1.39, 1);
    for (const [a, c, b] of [['C1', 'C2', 'C3'], ['C3', 'C4', 'C5'], ['C5', 'C6', 'C1']] as const) expect(Math.abs(angleOf(m, a, c, b) - 120)).toBeLessThan(1);
  });

  it('keeps flat what is flat', () => {
    for (const formula of ['C2H4', 'C5H5N5', 'C4H4N2O2', 'C10H8', 'C5H5N']) expect(bulge(molecule({ formula })), formula).toBeLessThan(0.15);
    expect(bulge(molecule({ formula: 'CH3COO', charge: -1 }), (e) => e !== 'H')).toBeLessThan(0.05);
    expect(bulge(molecule({ formula: 'C8H10N4O2' }), (e) => e !== 'H')).toBeLessThan(0.15);
    expect(bulge(molecule({ formula: 'HNO3' }))).toBeLessThan(0.1);
  });

  it('twists hydrogen peroxide and bends the oxygen between two chromiums', () => {
    const m = molecule({ formula: 'H2O2' });
    expect(bulge(m)).toBeGreaterThan(0.2);
    const cr = molecule({ formula: 'Cr2O7', charge: -2 });
    const bridge = cr.atoms.findIndex((_, i) => cr.bonds.filter((b) => b.a === i || b.b === i).length === 2);
    expect(Math.abs(angleOf(cr, 'Cr1', cr.atoms[bridge]!.id, 'Cr2') - 126)).toBeLessThan(2);
  });

  it('makes acetylene straight and ethanol tetrahedral at its carbons', () => {
    const m = molecule({ formula: 'C2H2' });
    expect(Math.abs(angleOf(m, 'H1', 'C1', 'C2') - 180)).toBeLessThan(3);
    const e = molecule({ name: 'ethanol', formula: 'C2H5OH' });
    expect(Math.abs(angleOf(e, 'C1', 'C2', 'O') - 109.5)).toBeLessThan(4);
  });
});

describe('every species in the table', () => {
  it.each(KNOWN.map((k) => [k.names[0]!, k] as const))('%s', (name, k) => {
    const m = molecule({ name, formula: k.formulas[0]!, charge: k.charge });
    expect(m.charge).toBe(k.charge);
    expect(drawn(m)).toBe(valenceElectrons(m));
    expect(formal(m)).toBe(k.charge);
    expect(m.atoms.every((a) => a.at.every(Number.isFinite))).toBe(true);
    for (const b of m.bonds) {
      const at = [m.atoms[b.a]!.element, m.atoms[b.b]!.element] as const;
      const d = distance(m, b.a, b.b);
      expect(d).toBeGreaterThan(Math.min(...[1, 2, 3].map((o) => bondLength(...at, o))) - 0.1);
      expect(d).toBeLessThan(bondLength(...at, 1) + 0.12);
    }
    // No two atoms sit on top of each other.
    for (let i = 0; i < m.atoms.length; i++) for (let j = i + 1; j < m.atoms.length; j++) expect(distance(m, i, j)).toBeGreaterThan(0.7);
    if (k.smiles) {
      const counted = smiles(k.smiles);
      const count = (list: string[]) => [...list].sort().join(' ');
      const wanted = k.formulas.map((f) => count([...parseFormula(f).counts].flatMap(([e, n]) => Array<string>(n).fill(e))));
      expect(wanted).toContain(count(counted.elements));
      expect(counted.charge).toBe(k.charge);
    }
  });
});

describe('reading formulas', () => {
  it.each<[string, string, number | null]>([
    ['SO4^2-', 'O4 S1', -2],
    ['SO4 2-', 'O4 S1', -2],
    ['SO42-', 'O4 S1', -2],
    ['SO₄²⁻', 'O4 S1', -2],
    ['NO_3^-', 'N1 O3', -1],
    ['NO3-', 'N1 O3', -1],
    ['SO_4^{2-}', 'O4 S1', -2],
    ['NH4+', 'H4 N1', 1],
    ['Hg2 2+', 'Hg2', 2],
    ['Hg22+', 'Hg2', 2],
    ['Fe3+', 'Fe1', 3],
    ['O2 2-', 'O2', -2],
    ['(CH3)2CO', 'C3 H6 O1', null],
    ['CH3COO', 'C2 H3 O2', null],
    ['Al(OH)4-', 'Al1 H4 O4', -1],
    ['co2', 'C1 O2', null],
  ])('%s', (text, atoms, charge) => {
    const p = parseFormula(text);
    expect([...p.counts].map(([e, n]) => e + n).sort().join(' ')).toBe(atoms);
    expect(p.charge).toBe(charge);
  });
});

describe('what Flow may leave out or get slightly wrong', () => {
  it('finds the charge of an ion from its name or its formula', () => {
    expect(molecule({ name: 'nitrate', formula: 'NO3' }).charge).toBe(-1);
    expect(molecule({ name: 'Nitrite', formula: 'NO2', charge: 0 }).charge).toBe(-1);
    expect(molecule({ formula: 'SO4' })).toMatchObject({ name: 'sulfate', charge: -2 });
    expect(molecule({ formula: 'NO2' })).toMatchObject({ name: 'nitrogen dioxide', charge: 0 });
    expect(molecule({ name: 'caffeine' }).atoms).toHaveLength(24);
  });

  it('tells isomers apart by how the formula is written', () => {
    expect(molecule({ formula: 'CH3OCH3' }).name).toBe('dimethyl ether');
    expect(molecule({ formula: 'C2H6O' }).name).toBe('ethanol');
  });

  it('builds atoms and bonds, filling in hydrogens and charge', () => {
    expect(molecule({ atoms: ['C', 'C', 'O'], bonds: [[0, 1, 1], [1, 2, 2]] })).toMatchObject({ formula: 'C2H4O', charge: 0 });
    expect(molecule({ atoms: ['N', 'O', 'O', 'O'], bonds: [[0, 1, 2], [0, 2, 1], [0, 3, 1]] }).charge).toBe(-1);
    const co2 = molecule({ atoms: ['O', 'C', 'O'], bonds: [[0, 1, 1], [1, 2, 1]] });
    expect(co2.bonds.map((b) => b.order)).toEqual([2, 2]);
    expect(co2.geometry).toBe('linear');
    const acetate = molecule({ atoms: ['C', 'C', 'O', 'O', 'H', 'H', 'H'], bonds: [[0, 1, 1], [1, 2, 2], [1, 3, 1], [0, 4, 1], [0, 5, 1], [0, 6, 1]], charge: -1 });
    expect(acetate.bonds.filter((b) => b.resonant)).toHaveLength(2);
  });

  it('names atoms by number only when there are several', () => {
    expect(molecule({ formula: 'NO3', charge: -1 }).atoms.map((a) => a.id)).toEqual(['N', 'O1', 'O2', 'O3']);
  });

  it('puts the odd electron of NO2 on nitrogen', () => {
    const m = molecule({ formula: 'NO2', charge: 0 });
    expect(m.atoms.map((_, i) => unpaired(m, i))).toEqual([1, 0, 0]);
    expect(m.angle!).toBeCloseTo(134.1, 1);
  });
});

describe('what cannot be built', () => {
  it.each<[Parameters<typeof molecule>[0], string]>([
    [{ formula: 'NH4', charge: 0 }, 'full outer shell. Ammonium is NH4 +'],
    [{ formula: 'CO3', charge: 0 }, 'Carbonate is CO3 2-'],
    [{ formula: 'CH5' }, 'at most 4 bonds'],
    [{ formula: 'NCl5' }, 'at most 4 bonds'],
    [{ formula: 'H3' }, 'one bond'],
    [{ formula: 'HeO' }, 'Helium does not make bonds'],
    [{ formula: 'NaCl' }, 'ions held in a crystal'],
    [{ formula: 'CaCO3' }, 'ions held in a crystal'],
    [{ formula: 'NH4Cl' }, 'ions held in a crystal'],
    [{ formula: 'C9H20O3' }, 'how its atoms are joined'],
    [{ formula: 'Qq2' }, 'no element'],
    [{ formula: 'hello world' }, 'no element "E"'],
    [{ formula: 'NO3)' }, 'not a formula that can be read'],
    [{}, 'needs a formula'],
    [{ name: 'unobtainium dust' }, 'does not know the formula'],
    [{ atoms: ['C', 'H', 'H', 'H', 'H', 'H'], bonds: [[0, 1, 1], [0, 2, 1], [0, 3, 1], [0, 4, 1], [0, 5, 1]] }, 'at most 4 bonds'],
    [{ atoms: ['C', 'O'], bonds: [] }, 'not joined'],
    [{ atoms: ['C', 'O'], bonds: [[0, 7, 1]] }, 'not there'],
    [{ formula: 'Na', charge: 12 }, 'small whole number'],
  ])('%j', (spec, says) => {
    expect(() => molecule(spec)).toThrow(says);
  });
});

describe('the caption', () => {
  it('reads like the contract', () => {
    expect(describeMolecule(molecule({ name: 'sulfate', formula: 'SO4', charge: -2 }))).toBe('Sulfate, SO4 2-: tetrahedral, bond angle 109.5 degrees; double bonds shared between places');
    expect(describeMolecule(molecule({ formula: 'H2O' }))).toBe('Water, H2O: bent, bond angle 104.5 degrees');
  });
});

describe('atoms', () => {
  it.each<[string, number, number[]]>([
    ['H', 0, [1]],
    ['C', 0, [2, 4]],
    ['Na', 0, [2, 8, 1]],
    ['Na', 1, [2, 8]],
    ['Cl', -1, [2, 8, 8]],
    ['Ca', 0, [2, 8, 8, 2]],
    ['Cr', 0, [2, 8, 13, 1]],
    ['Cu', 0, [2, 8, 18, 1]],
    ['Fe', 0, [2, 8, 14, 2]],
    ['Fe', 2, [2, 8, 14]],
    ['Fe', 3, [2, 8, 13]],
    ['Pd', 0, [2, 8, 18, 18]],
    ['Au', 0, [2, 8, 18, 32, 18, 1]],
    ['La', 0, [2, 8, 18, 18, 9, 2]],
    ['U', 0, [2, 8, 18, 32, 21, 9, 2]],
    ['Og', 0, [2, 8, 18, 32, 32, 18, 8]],
    ['H', 1, []],
  ])('%s with charge %i', (symbol, charge, want) => {
    expect(shells(symbol, charge)).toEqual(want);
  });

  it('counts valence electrons by group', () => {
    expect(['H', 'B', 'C', 'N', 'O', 'F', 'Xe', 'Cr', 'Mn', 'Hg', 'Pb'].map(valence)).toEqual([1, 3, 4, 5, 6, 7, 8, 6, 7, 2, 4]);
  });
});
