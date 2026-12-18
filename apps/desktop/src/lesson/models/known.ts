/*
 * Species by name, and the connections a formula leaves open. The connections
 * are written as SMILES (the chemists' one-line notation); hydrogens outside
 * brackets are filled in. Electrons, shapes and angles are never written here:
 * chem.ts works them out.
 */
import { isElement } from './elements';

export interface Known {
  name: string;
  formula: string;
  charge: number;
  smiles?: string;
}

/** One row a species: names (the first is shown), formulas (the first is shown), charge, SMILES when the formula is not enough. */
type Row = [names: string, formulas: string, charge: number, smiles?: string];

const ROWS: Row[] = [
  // Polyatomic ions.
  ['nitrate', 'NO3', -1],
  ['nitrite', 'NO2', -1],
  ['nitronium', 'NO2', 1],
  ['nitrosonium', 'NO', 1],
  ['sulfate|sulphate', 'SO4', -2],
  ['sulfite|sulphite', 'SO3', -2],
  ['hydrogen sulfate|bisulfate|hydrogen sulphate', 'HSO4', -1],
  ['hydrogen sulfite|bisulfite', 'HSO3', -1],
  ['thiosulfate|thiosulphate', 'S2O3', -2, '[O-]S(=S)(=O)[O-]'],
  ['peroxydisulfate|persulfate', 'S2O8', -2, '[O-]S(=O)(=O)OOS(=O)(=O)[O-]'],
  ['tetrathionate', 'S4O6', -2, '[O-]S(=O)(=O)SSS(=O)(=O)[O-]'],
  ['ammonium', 'NH4', 1],
  ['amide', 'NH2', -1],
  ['azide', 'N3', -1],
  ['hydroxide', 'OH', -1],
  ['hydronium|oxonium', 'H3O', 1],
  ['peroxide', 'O2', -2],
  ['superoxide', 'O2', -1],
  ['cyanide', 'CN', -1],
  ['cyanate', 'OCN|CNO|NCO', -1, '[O-]C#N'],
  ['fulminate', 'CNO', -1, '[C-]#[N+][O-]'],
  ['thiocyanate', 'SCN|CNS|NCS', -1, 'S=C=[N-]'],
  ['carbonate', 'CO3', -2],
  ['bicarbonate|hydrogen carbonate', 'HCO3', -1],
  ['acetate|ethanoate', 'CH3COO|C2H3O2|CH3CO2', -1, 'CC(=O)[O-]'],
  ['formate|methanoate', 'HCOO|CHO2|HCO2', -1, 'C(=O)[O-]'],
  ['oxalate', 'C2O4', -2, '[O-]C(=O)C(=O)[O-]'],
  ['hydrogen oxalate', 'HC2O4', -1, 'OC(=O)C(=O)[O-]'],
  ['phosphate', 'PO4', -3],
  ['hydrogen phosphate', 'HPO4', -2],
  ['dihydrogen phosphate', 'H2PO4', -1],
  ['phosphite', 'PO3', -3],
  ['hydrogen phosphite', 'HPO3', -2, '[PH](=O)([O-])[O-]'],
  ['hypophosphite', 'H2PO2', -1, '[PH2](=O)[O-]'],
  ['pyrophosphate|diphosphate', 'P2O7', -4, '[O-]P(=O)([O-])OP(=O)([O-])[O-]'],
  ['arsenate', 'AsO4', -3],
  ['arsenite', 'AsO3', -3],
  ['hypochlorite', 'ClO|OCl', -1],
  ['chlorite', 'ClO2', -1],
  ['chlorate', 'ClO3', -1],
  ['perchlorate', 'ClO4', -1],
  ['hypobromite', 'BrO|OBr', -1],
  ['bromate', 'BrO3', -1],
  ['perbromate', 'BrO4', -1],
  ['hypoiodite', 'IO|OI', -1],
  ['iodate', 'IO3', -1],
  ['periodate', 'IO4', -1],
  ['permanganate', 'MnO4', -1],
  ['manganate', 'MnO4', -2],
  ['chromate', 'CrO4', -2],
  ['dichromate', 'Cr2O7', -2, '[O-][Cr](=O)(=O)O[Cr](=O)(=O)[O-]'],
  ['vanadate', 'VO4', -3],
  ['molybdate', 'MoO4', -2],
  ['tungstate', 'WO4', -2],
  ['borate', 'BO3', -3],
  ['tetrahydroxyborate', 'B(OH)4|BO4H4', -1],
  ['tetrafluoroborate', 'BF4', -1],
  ['borohydride|tetrahydridoborate', 'BH4', -1],
  ['tetraborate', 'B4O7', -2, '[O-]B1OB2OB([O-])OB(O1)O2'],
  ['aluminate|tetrahydroxyaluminate', 'Al(OH)4|AlO4H4', -1],
  ['hexafluorophosphate', 'PF6', -1],
  ['phosphonium', 'PH4', 1],
  ['silicate|orthosilicate', 'SiO4', -4],
  ['metasilicate', 'SiO3', -2],
  ['selenate', 'SeO4', -2],
  ['selenite', 'SeO3', -2],
  ['triiodide', 'I3', -1],
  ['mercury(I)|mercurous', 'Hg2', 2],
  ['hydrogen sulfide ion|bisulfide|hydrosulfide', 'HS|SH', -1],
  ['disulfide', 'S2', -2],
  ['acetylide', 'C2', -2],
  ['methylammonium', 'CH3NH3|CH6N', 1, 'C[NH3+]'],
  ['benzoate', 'C6H5COO|C7H5O2', -1, '[O-]C(=O)C1=CC=CC=C1'],
  ['citrate', 'C6H5O7', -3, 'OC(CC(=O)[O-])(CC(=O)[O-])C(=O)[O-]'],
  ['tartrate', 'C4H4O6', -2, 'OC(C(O)C(=O)[O-])C(=O)[O-]'],
  ['lactate', 'C3H5O3', -1, 'CC(O)C(=O)[O-]'],
  ['methoxide', 'CH3O', -1, 'C[O-]'],

  // Small molecules.
  ['water|dihydrogen monoxide', 'H2O', 0],
  ['ammonia', 'NH3', 0],
  ['carbon dioxide', 'CO2', 0],
  ['carbon monoxide', 'CO', 0],
  ['carbon disulfide', 'CS2', 0],
  ['carbonyl sulfide', 'OCS|COS', 0],
  ['oxygen|dioxygen|oxygen gas', 'O2', 0],
  ['nitrogen|dinitrogen|nitrogen gas', 'N2', 0],
  ['hydrogen|dihydrogen|hydrogen gas', 'H2', 0],
  ['chlorine|chlorine gas', 'Cl2', 0],
  ['fluorine|fluorine gas', 'F2', 0],
  ['bromine', 'Br2', 0],
  ['iodine', 'I2', 0],
  ['ozone', 'O3', 0],
  ['white phosphorus|tetraphosphorus', 'P4', 0, 'P12P3P1P23'],
  ['sulfur|cyclooctasulfur', 'S8', 0, 'S1SSSSSSS1'],
  ['hydrogen chloride|hydrochloric acid', 'HCl', 0],
  ['hydrogen fluoride|hydrofluoric acid', 'HF', 0],
  ['hydrogen bromide', 'HBr', 0],
  ['hydrogen iodide', 'HI', 0],
  ['hydrogen sulfide', 'H2S', 0],
  ['hydrogen peroxide', 'H2O2|HOOH', 0, 'OO'],
  ['hydrogen cyanide', 'HCN', 0],
  ['cyanic acid', 'HOCN', 0, 'OC#N'],
  ['isocyanic acid', 'HNCO|CHNO', 0, 'N=C=O'],
  ['cyanamide', 'CH2N2|H2NCN', 0, 'NC#N'],
  ['nitric oxide|nitrogen monoxide', 'NO', 0],
  ['nitrogen dioxide', 'NO2', 0],
  ['nitrous oxide|dinitrogen monoxide|laughing gas', 'N2O', 0, 'N#[N+][O-]'],
  ['dinitrogen trioxide', 'N2O3', 0, 'O=N[N+](=O)[O-]'],
  ['dinitrogen tetroxide', 'N2O4', 0, '[O-][N+](=O)[N+](=O)[O-]'],
  ['dinitrogen pentoxide', 'N2O5', 0, '[O-][N+](=O)O[N+](=O)[O-]'],
  ['nitric acid', 'HNO3', 0],
  ['nitrous acid', 'HNO2|HONO', 0],
  ['nitroxyl', 'HNO', 0, 'N=O'],
  ['hydroxylamine', 'NH2OH|H3NO', 0, 'NO'],
  ['hydrazine', 'N2H4|H2NNH2', 0, 'NN'],
  ['diazene', 'N2H2', 0, 'N=N'],
  ['sulfur dioxide', 'SO2', 0],
  ['sulfur trioxide', 'SO3', 0],
  ['sulfuric acid|sulphuric acid', 'H2SO4', 0],
  ['sulfurous acid', 'H2SO3', 0],
  ['sulfur hexafluoride', 'SF6', 0],
  ['sulfur tetrafluoride', 'SF4', 0],
  ['sulfur dichloride', 'SCl2', 0],
  ['disulfur dichloride', 'S2Cl2', 0, 'ClSSCl'],
  ['thionyl chloride', 'SOCl2', 0],
  ['phosphine', 'PH3', 0],
  ['phosphorus trichloride', 'PCl3', 0],
  ['phosphorus pentachloride', 'PCl5', 0],
  ['phosphoryl chloride', 'POCl3', 0],
  ['phosphoric acid', 'H3PO4', 0],
  ['phosphorous acid', 'H3PO3', 0, '[PH](=O)(O)O'],
  ['hypophosphorous acid', 'H3PO2', 0, '[PH2](=O)O'],
  ['tetraphosphorus decoxide|phosphorus pentoxide', 'P4O10|P2O5', 0, 'O=P12OP3(=O)OP(=O)(O1)OP(=O)(O2)O3'],
  ['tetraphosphorus hexoxide', 'P4O6', 0, 'P12OP3OP(O1)OP(O2)O3'],
  ['carbonic acid', 'H2CO3', 0],
  ['boric acid', 'H3BO3|B(OH)3', 0],
  ['hypochlorous acid', 'HOCl|HClO', 0],
  ['chlorous acid', 'HClO2', 0],
  ['chloric acid', 'HClO3', 0],
  ['perchloric acid', 'HClO4', 0],
  ['dichlorine monoxide', 'Cl2O', 0],
  ['chlorine dioxide', 'ClO2', 0],
  ['oxygen difluoride', 'OF2', 0],
  ['boron trifluoride', 'BF3', 0],
  ['boron trichloride', 'BCl3', 0],
  ['borane', 'BH3', 0],
  ['beryllium chloride', 'BeCl2', 0],
  ['beryllium hydride', 'BeH2', 0],
  ['aluminum chloride', 'AlCl3', 0],
  ['silane', 'SiH4', 0],
  ['silicon tetrachloride', 'SiCl4', 0],
  ['nitrogen trifluoride', 'NF3', 0],
  ['nitrogen trichloride', 'NCl3', 0],
  ['chlorine trifluoride', 'ClF3', 0],
  ['bromine trifluoride', 'BrF3', 0],
  ['bromine pentafluoride', 'BrF5', 0],
  ['iodine pentafluoride', 'IF5', 0],
  ['iodine heptafluoride', 'IF7', 0],
  ['iodine monochloride', 'ICl', 0],
  ['xenon difluoride', 'XeF2', 0],
  ['xenon tetrafluoride', 'XeF4', 0],
  ['xenon hexafluoride', 'XeF6', 0],
  ['xenon trioxide', 'XeO3', 0],
  ['xenon tetroxide', 'XeO4', 0],
  ['titanium tetrachloride', 'TiCl4', 0],
  ['mercury(I) chloride|calomel', 'Hg2Cl2', 0, 'Cl[Hg][Hg]Cl'],
  ['phosgene', 'COCl2', 0],
  ['carbon suboxide', 'C3O2', 0, 'O=C=C=C=O'],

  // Carbon compounds.
  ['methane', 'CH4', 0],
  ['ethane', 'C2H6|CH3CH3', 0, 'CC'],
  ['propane', 'C3H8|CH3CH2CH3', 0, 'CCC'],
  ['butane', 'C4H10|CH3CH2CH2CH3', 0, 'CCCC'],
  ['isobutane|2-methylpropane', 'C4H10|(CH3)3CH', 0, 'CC(C)C'],
  ['pentane', 'C5H12', 0, 'CCCCC'],
  ['hexane', 'C6H14', 0, 'CCCCCC'],
  ['heptane', 'C7H16', 0, 'CCCCCCC'],
  ['octane', 'C8H18', 0, 'CCCCCCCC'],
  ['ethylene|ethene', 'C2H4|CH2CH2|H2CCH2', 0, 'C=C'],
  ['propene|propylene', 'C3H6|CH3CHCH2', 0, 'CC=C'],
  ['cyclopropane', 'C3H6', 0, 'C1CC1'],
  ['acetylene|ethyne', 'C2H2|HCCH', 0, 'C#C'],
  ['propyne', 'C3H4|CH3CCH', 0, 'CC#C'],
  ['butadiene|1,3-butadiene', 'C4H6', 0, 'C=CC=C'],
  ['cyclopentane', 'C5H10', 0, 'C1CCCC1'],
  ['cyclohexane', 'C6H12', 0, 'C1CCCCC1'],
  ['cyclohexene', 'C6H10', 0, 'C1CCC=CC1'],
  ['benzene', 'C6H6', 0, 'C1=CC=CC=C1'],
  ['toluene|methylbenzene', 'C7H8|C6H5CH3', 0, 'CC1=CC=CC=C1'],
  ['phenol', 'C6H6O|C6H5OH', 0, 'OC1=CC=CC=C1'],
  ['aniline', 'C6H7N|C6H5NH2', 0, 'NC1=CC=CC=C1'],
  ['styrene', 'C8H8', 0, 'C=CC1=CC=CC=C1'],
  ['naphthalene', 'C10H8', 0, 'C1=CC=C2C=CC=CC2=C1'],
  ['benzoic acid', 'C7H6O2|C6H5COOH', 0, 'OC(=O)C1=CC=CC=C1'],
  ['methanol', 'CH3OH|CH4O', 0, 'CO'],
  ['ethanol|ethyl alcohol', 'C2H5OH|C2H6O|CH3CH2OH', 0, 'CCO'],
  ['1-propanol|propanol', 'C3H7OH|C3H8O|CH3CH2CH2OH', 0, 'CCCO'],
  ['2-propanol|isopropanol|isopropyl alcohol|rubbing alcohol', 'C3H8O|CH3CHOHCH3|(CH3)2CHOH', 0, 'CC(O)C'],
  ['ethylene glycol', 'C2H6O2|HOCH2CH2OH', 0, 'OCCO'],
  ['glycerol', 'C3H8O3', 0, 'OCC(O)CO'],
  ['dimethyl ether', 'CH3OCH3', 0, 'COC'],
  ['diethyl ether', 'C4H10O|C2H5OC2H5|CH3CH2OCH2CH3', 0, 'CCOCC'],
  ['formaldehyde|methanal', 'CH2O|HCHO|H2CO', 0, 'C=O'],
  ['acetaldehyde|ethanal', 'CH3CHO|C2H4O', 0, 'CC=O'],
  ['acetone|propanone', 'CH3COCH3|C3H6O|(CH3)2CO', 0, 'CC(=O)C'],
  ['formic acid|methanoic acid', 'HCOOH|CH2O2|HCO2H', 0, 'OC=O'],
  ['acetic acid|ethanoic acid', 'CH3COOH|C2H4O2|HC2H3O2|CH3CO2H', 0, 'CC(=O)O'],
  ['oxalic acid', 'H2C2O4|C2H2O4', 0, 'OC(=O)C(=O)O'],
  ['lactic acid', 'C3H6O3', 0, 'CC(O)C(=O)O'],
  ['citric acid', 'C6H8O7', 0, 'OC(CC(=O)O)(CC(=O)O)C(=O)O'],
  ['ethyl acetate', 'C4H8O2|CH3COOC2H5|CH3COOCH2CH3', 0, 'CC(=O)OCC'],
  ['chloromethane|methyl chloride', 'CH3Cl', 0],
  ['dichloromethane|methylene chloride', 'CH2Cl2', 0],
  ['chloroform|trichloromethane', 'CHCl3', 0],
  ['carbon tetrachloride|tetrachloromethane', 'CCl4', 0],
  ['vinyl chloride|chloroethene', 'C2H3Cl|CH2CHCl', 0, 'C=CCl'],
  ['methylamine', 'CH3NH2|CH5N', 0, 'CN'],
  ['acetonitrile', 'CH3CN|C2H3N', 0, 'CC#N'],
  ['nitromethane', 'CH3NO2', 0, 'C[N+](=O)[O-]'],
  ['methanethiol', 'CH3SH|CH4S', 0, 'CS'],
  ['dimethyl sulfoxide|DMSO', 'C2H6OS|(CH3)2SO', 0, 'CS(=O)C'],
  ['urea', 'CO(NH2)2|CH4N2O', 0, 'NC(=O)N'],
  ['formamide', 'CH3NO|HCONH2', 0, 'NC=O'],
  ['acetamide', 'C2H5NO|CH3CONH2', 0, 'CC(=O)N'],
  ['pyridine', 'C5H5N', 0, 'C1=CC=NC=C1'],
  ['furan', 'C4H4O', 0, 'C1=COC=C1'],
  ['pyrrole', 'C4H5N', 0, 'C1=CNC=C1'],
  ['glycine', 'C2H5NO2|NH2CH2COOH', 0, 'NCC(=O)O'],
  ['alanine', 'C3H7NO2', 0, 'CC(N)C(=O)O'],
  ['glucose', 'C6H12O6', 0, 'OCC1OC(O)C(O)C(O)C1O'],
  ['aspirin|acetylsalicylic acid', 'C9H8O4', 0, 'CC(=O)OC1=CC=CC=C1C(=O)O'],
  ['caffeine', 'C8H10N4O2', 0, 'CN1C=NC2=C1C(=O)N(C)C(=O)N2C'],
  ['adenine', 'C5H5N5', 0, 'NC1=NC=NC2=C1N=CN2'],
  ['guanine', 'C5H5N5O', 0, 'NC1=NC2=C(N=CN2)C(=O)N1'],
  ['cytosine', 'C4H5N3O', 0, 'NC1=NC(=O)NC=C1'],
  ['thymine', 'C5H6N2O2', 0, 'CC1=CNC(=O)NC1=O'],
  ['uracil', 'C4H4N2O2', 0, 'O=C1NC=CC(=O)N1'],
];

/** A species under every name and spelling of its formula. `key` is its atoms counted, as composition() writes them. */
export const KNOWN: { names: string[]; formulas: string[]; charge: number; smiles?: string }[] = ROWS.map(([names, formulas, charge, smiles]) => ({ names: names.split('|'), formulas: formulas.split('|'), charge, smiles }));

/* ---------------------------------------------------------------- SMILES */

export interface Skeleton {
  elements: string[];
  bonds: [number, number, number][];
  charge: number;
}

export const USUAL: Record<string, number[]> = { B: [3], C: [4], N: [3, 5], O: [2], P: [3, 5], S: [2, 4, 6], F: [1], Cl: [1], Br: [1], I: [1] };

/** Reads the part of SMILES the table uses: branches, rings, brackets and bond orders. Hydrogens come after the other atoms. */
export function smiles(text: string): Skeleton {
  const elements: string[] = [];
  const bonds: [number, number, number][] = [];
  const asked: (number | null)[] = [];
  const open = new Map<string, [atom: number, order: number]>();
  const stack: number[] = [];
  let last = -1, order = 1, charge = 0;
  for (let i = 0; i < text.length; ) {
    const rest = text.slice(i);
    const bracket = /^\[([A-Z][a-z]?)(?:H(\d*))?([+-]\d*)?\]/.exec(rest);
    const plain = /^(Cl|Br|[BCNOPSFI])/.exec(rest);
    if (bracket || plain) {
      const symbol = (bracket ?? plain)![1]!;
      if (!isElement(symbol)) throw new Error(`There is no element "${symbol}".`);
      const at = elements.push(symbol) - 1;
      if (bracket) {
        asked.push(bracket[0].includes('H', 2) && bracket[2] !== undefined ? Number(bracket[2] || 1) : 0);
        const sign = bracket[3];
        if (sign) charge += (sign[0] === '+' ? 1 : -1) * Number(sign.slice(1) || 1);
      } else asked.push(null);
      if (last >= 0) bonds.push([last, at, order]);
      last = at;
      order = 1;
      i += (bracket ?? plain)![0].length;
      continue;
    }
    const c = rest[0]!;
    if (c === '(') stack.push(last);
    else if (c === ')') last = stack.pop()!;
    else if ('-=#'.includes(c)) order = '-=#'.indexOf(c) + 1;
    else if (/\d/.test(c)) {
      const from = open.get(c);
      if (from) {
        bonds.push([from[0], last, Math.max(from[1], order)]);
        open.delete(c);
      } else open.set(c, [last, order]);
      order = 1;
    } else throw new Error(`"${c}" cannot be read in a structure.`);
    i++;
  }
  elements.slice().forEach((symbol, at) => {
    const used = bonds.reduce((sum, [a, b, o]) => sum + (a === at || b === at ? o : 0), 0);
    const want = asked[at] ?? Math.max(0, (USUAL[symbol]?.find((v) => v >= used) ?? used) - used);
    for (let h = 0; h < want; h++) bonds.push([at, elements.push('H') - 1, 1]);
  });
  return { elements, bonds, charge };
}
