/*
 * Lessons for the browser preview, written the way Flow writes them
 * (src-tauri/src/lesson/prompt.rs). The mock bridge streams them line by line.
 */
import type { LessonOp } from './ops';

export interface Demo {
  title: string;
  lines: LessonOp[];
}

const ions: Demo = {
  title: 'Polyatomic ions',
  lines: [
    { op: 'title', text: 'Polyatomic ions', plan: ['What an ion is', 'Groups that share one charge', 'Three you will meet'] },
    { op: 'say', text: 'Table salt is made of ions: atoms that have gained or lost electrons, so they carry a charge.' },
    { op: 'sketch', id: 's1', w: 100, h: 44, caption: 'Sodium hands one electron to chlorine' },
    { op: 'draw', on: 's1', shapes: [{ t: 'circle', id: 'na', at: [22, 22], r: 11, color: 'brown' }, { t: 'text', at: [22, 22], text: 'Na^+', size: 7 }, { t: 'circle', id: 'cl', at: [76, 22], r: 15, color: 'green' }, { t: 'text', at: [76, 22], text: 'Cl^-', size: 7 }] },
    { op: 'draw', on: 's1', shapes: [{ t: 'circle', id: 'e', at: [46, 10], r: 1.6, color: 'orange', fill: 'orange' }, { t: 'curve', p: [33, 15, 40, 9, 48, 8, 57, 12], color: 'orange' }] },
    { op: 'say', text: 'But a charge does not have to sit on one atom. A whole group of atoms, bonded tightly together, can share it. That is a polyatomic ion.' },
    { op: 'write', id: 'w1', text: 'Polyatomic ion: many atoms, one charge', as: 'heading' },
    { op: 'mark', how: 'underline', on: 'w1:one charge' },
    { op: 'say', text: 'Take nitrate. One nitrogen in the middle, three oxygens around it, and the whole thing carries one extra electron.' },
    { op: 'model', id: 'm1', model: { kind: 'molecule', name: 'nitrate', formula: 'NO3', charge: -1 }, caption: 'Nitrate' },
    { op: 'write', id: 'w2', text: 'NO_3^-', as: 'heading', place: 'right', color: 'blue' },
    { op: 'say', text: 'This is the nitrogen. It makes four bonds, so it has nothing left over.' },
    { op: 'show', on: 'm1', part: 'N' },
    { op: 'mark', how: 'circle', on: 'm1.N', note: 'nitrogen, 4 bonds' },
    { op: 'say', text: 'On paper we draw it like this. Lines are bonds, dots are electrons, and the brackets say the charge belongs to the whole group.' },
    { op: 'lewis', id: 'l1', formula: 'NO3', charge: -1 },
    { op: 'mark', how: 'circle', on: 'l1.charge', note: 'shared by all four atoms' },
    { op: 'say', text: 'The formula says the same thing. The small three counts the oxygens, and the raised minus is the charge of the whole ion.' },
    { op: 'connect', from: 'w2', to: 'l1', note: 'same ion' },
    { op: 'say', text: 'Three more you will meet everywhere: sulfate, carbonate and ammonium.' },
    { op: 'write', id: 'w3', text: 'SO_4^{2-} sulfate' },
    { op: 'write', id: 'w4', text: 'CO_3^{2-} carbonate', place: 'right' },
    { op: 'write', id: 'w5', text: 'NH_4^+ ammonium', place: 'right' },
    { op: 'mark', how: 'highlight', on: 'w5:NH4+' },
    { op: 'say', text: 'Notice ammonium. It is the common one with a positive charge.' },
    { op: 'mark', how: 'arrow', on: 'w5', note: 'the positive one' },
    { op: 'say', text: 'Quick check. Which of these carries a charge of two minus?' },
    { op: 'ask', text: 'Which ion has a charge of two minus?', choices: ['Nitrate', 'Sulfate', 'Ammonium'], answer: 1, why: 'Sulfate is SO_4^{2-}: one sulfur, four oxygens, two extra electrons.' },
    { op: 'say', text: 'In a salt the charges must cancel. So one calcium, two plus, takes two nitrates, one minus each.' },
    { op: 'eq', id: 'e1', tex: '\\mathrm{Ca^{2+}} + 2\\,\\mathrm{NO_3^-} \\rightarrow \\mathrm{Ca(NO_3)_2}' },
    { op: 'mark', how: 'box', on: 'e1' },
    { op: 'say', text: 'That is the idea: a polyatomic ion moves through chemistry as one piece, and keeps its one charge.' },
    { op: 'next', ideas: ['How are they named?', 'Balance a charge with me', 'Why is nitrate flat?'] },
  ],
};

const pythagoras: Demo = {
  title: 'The Pythagorean theorem',
  lines: [
    { op: 'title', text: 'The Pythagorean theorem', plan: ['A triangle with a square corner', 'Squares on its sides', 'Find a missing side'] },
    { op: 'say', text: 'Start with a triangle that has one square corner, like a shelf bracket.' },
    { op: 'sketch', id: 's1', w: 100, h: 78 },
    { op: 'draw', on: 's1', shapes: [{ t: 'poly', id: 'tri', p: [34, 48, 62, 48, 34, 27], closed: true }, { t: 'poly', id: 'corner', p: [34, 44.5, 37.5, 44.5, 37.5, 48], closed: false, width: 1 }] },
    { op: 'say', text: 'Call the two short sides a and b. The long side, across from the corner, is c.' },
    { op: 'draw', on: 's1', shapes: [{ t: 'text', id: 'a', at: [30.5, 38], text: 'a', size: 5, color: 'blue' }, { t: 'text', id: 'b', at: [48, 52], text: 'b', size: 5, color: 'green' }, { t: 'text', id: 'c', at: [50.5, 33.5], text: 'c', size: 5, color: 'orange' }] },
    { op: 'mark', how: 'circle', on: 's1.corner', note: '90°' },
    { op: 'say', text: 'Now build a square on each short side. One has an area of a squared, the other b squared.' },
    { op: 'draw', on: 's1', shapes: [{ t: 'rect', id: 'A', at: [13, 27], size: [21, 21], color: 'blue', fill: 'blue' }, { t: 'rect', id: 'B', at: [34, 48], size: [28, 28], color: 'green', fill: 'green' }] },
    { op: 'say', text: 'And one on the long side. Here is the surprise: the two small squares together cover exactly as much as the big one.' },
    { op: 'draw', on: 's1', shapes: [{ t: 'poly', id: 'C', p: [34, 27, 62, 48, 83, 20, 55, -1], closed: true, color: 'orange', fill: 'orange' }] },
    { op: 'eq', id: 'e1', tex: 'a^2 + b^2 = c^2', place: 'right' },
    { op: 'mark', how: 'box', on: 'e1' },
    { op: 'say', text: 'Try it with sides three and four. Nine plus sixteen is twenty five, and the square root of twenty five is five.' },
    { op: 'eq', id: 'e2', tex: 'c = \\sqrt{3^2 + 4^2} = \\sqrt{25} = 5' },
    { op: 'write', id: 'w1', text: 'A 3, 4, 5 triangle always has a square corner.', place: 'right' },
    { op: 'mark', how: 'highlight', on: 'w1:square corner' },
    { op: 'say', text: 'Your turn. The short sides are six and eight.' },
    { op: 'ask', text: 'How long is the long side?', choices: ['14', '10', '100'], answer: 1, why: '36 + 64 = 100, and the square root of 100 is 10.' },
    { op: 'say', text: 'If you fix one side at three, the long side grows with the other one, a little faster than it at first, then almost in step with it.' },
    { op: 'plot', id: 'p1', fns: [{ fn: 'sqrt(9 + x^2)', label: 'c', color: 'orange' }, { fn: 'x', label: 'b', color: 'green' }], x: [0, 8], points: [[4, 5, '3, 4, 5']] },
    { op: 'say', text: 'So whenever you know two sides of a right triangle, you know the third.' },
    { op: 'next', ideas: ['Show me a proof', 'What if the corner is not square?', 'Where is it used?'] },
  ],
};

const revolution: Demo = {
  title: 'The French Revolution',
  lines: [
    { op: 'title', text: 'The French Revolution', plan: ['Why people were angry', 'What happened, 1789 to 1799', 'What it left behind'] },
    { op: 'say', text: 'In 1789 France was rich, and its king was broke. Wars had emptied the treasury, bread was expensive, and the people who paid the taxes had no say.' },
    { op: 'diagram', id: 'd1', nodes: [{ id: 'war', text: 'Costly wars' }, { id: 'debt', text: 'The crown is broke' }, { id: 'tax', text: 'New taxes', color: 'orange' }, { id: 'bread', text: 'Bad harvests' }, { id: 'anger', text: 'Anger', color: 'orange' }], edges: [['war', 'debt', 'drain money'], ['debt', 'tax'], ['tax', 'anger'], ['bread', 'anger', 'bread prices']], dir: 'right' },
    { op: 'mark', how: 'circle', on: 'd1.anger' },
    { op: 'say', text: 'Society was split into three estates. The clergy and the nobles paid little. Everyone else, about ninety eight percent, was the third estate.' },
    { op: 'write', id: 'w1', text: '1 Clergy', color: 'brown' },
    { op: 'write', id: 'w2', text: '2 Nobles', color: 'brown', place: 'right' },
    { op: 'write', id: 'w3', text: '3 Everyone else: about 98%', place: 'right' },
    { op: 'mark', how: 'highlight', on: 'w3:98%' },
    { op: 'say', text: 'Then it moved fast. Here are ten years on one line.' },
    { op: 'sketch', id: 's1', w: 120, h: 34, caption: 'Ten years' },
    { op: 'draw', on: 's1', shapes: [{ t: 'arrow', p: [3, 18, 117, 18] }, { t: 'line', p: [10, 16, 10, 20] }, { t: 'text', at: [10, 24], text: '1789', size: 4 }, { t: 'line', p: [52, 16, 52, 20] }, { t: 'text', at: [52, 24], text: '1793', size: 4 }, { t: 'line', p: [106, 16, 106, 20] }, { t: 'text', at: [106, 24], text: '1799', size: 4 }] },
    { op: 'say', text: 'July the fourteenth, 1789: a crowd takes the Bastille, a royal prison in Paris.' },
    { op: 'draw', on: 's1', shapes: [{ t: 'text', id: 'bastille', at: [14, 10], text: 'Bastille falls', size: 4, color: 'orange' }] },
    { op: 'say', text: 'In January 1793 the king is executed, and the Terror begins. About seventeen thousand people are sentenced to death.' },
    { op: 'draw', on: 's1', shapes: [{ t: 'text', id: 'king', at: [52, 10], text: 'King executed', size: 4, color: 'orange' }, { t: 'rect', id: 'terror', at: [56, 14.6], size: [11, 6.8], color: 'orange', fill: 'orange' }, { t: 'text', at: [66, 29], text: 'the Terror', size: 4 }] },
    { op: 'say', text: 'And in 1799 a young general, Napoleon, takes power.' },
    { op: 'draw', on: 's1', shapes: [{ t: 'text', id: 'napoleon', at: [104, 10], text: 'Napoleon', size: 4, color: 'blue' }] },
    { op: 'mark', how: 'underline', on: 's1.napoleon' },
    { op: 'say', text: 'One question before the last part.' },
    { op: 'ask', text: 'Who were the third estate?', choices: ['The clergy', 'The nobles', 'Everyone else'], answer: 2, why: 'Farmers, workers, merchants and lawyers: nearly all of France.' },
    { op: 'say', text: 'What it left behind is an idea written down in August 1789: people are born equal in rights, and power comes from them, not from a king.' },
    { op: 'write', id: 'w4', text: 'Liberté, égalité, fraternité', as: 'heading' },
    { op: 'connect', from: 'd1.anger', to: 'w3', note: 'most of all here' },
    { op: 'next', ideas: ['What was the Terror?', 'How did Napoleon take over?', 'What did women gain?'] },
  ],
};

const eclipse: Demo = {
  title: 'How a solar eclipse works',
  lines: [
    { op: 'title', text: 'How a solar eclipse works' },
    { op: 'say', text: 'Hold your thumb up and it can hide a whole house. In an eclipse, the Moon is the thumb.' },
    { op: 'model', id: 'm1', model: { kind: 'orbits', center: { name: 'Sun', color: 'yellow', size: 2 }, bodies: [{ name: 'Earth', distance: 6, size: 0.7, period: 12, color: 'blue', moons: [{ name: 'Moon', distance: 1.5, size: 0.25, period: 3 }] }] }, caption: 'Not to scale' },
    { op: 'say', text: 'The Moon goes round the Earth about once a month. Now and then it passes exactly between us and the Sun.' },
    { op: 'show', on: 'm1', part: 'Moon' },
    { op: 'say', text: 'Seen from the side it looks like this: the Sun, the Moon, the Earth, in one straight line.' },
    { op: 'sketch', id: 's1', w: 120, h: 50 },
    { op: 'draw', on: 's1', shapes: [{ t: 'circle', id: 'sun', at: [16, 25], r: 13, color: 'orange', fill: 'yellow' }, { t: 'text', at: [16, 44], text: 'Sun', size: 4 }, { t: 'circle', id: 'moon', at: [78, 25], r: 3, fill: 'ink' }, { t: 'text', at: [78, 14], text: 'Moon', size: 4 }, { t: 'circle', id: 'earth', at: [106, 25], r: 8, color: 'blue', fill: 'blue' }, { t: 'text', at: [106, 41], text: 'Earth', size: 4 }] },
    { op: 'say', text: 'Light leaves the whole Sun. The Moon blocks it, and its shadow narrows to a small spot on the Earth.' },
    { op: 'draw', on: 's1', shapes: [{ t: 'line', p: [16, 12, 78, 22, 98.5, 24.4], color: 'brown' }, { t: 'line', p: [16, 38, 78, 28, 98.5, 25.6], color: 'brown' }, { t: 'poly', id: 'shadow', p: [79, 22, 98.2, 24.6, 98.2, 25.4, 79, 28], closed: true, fill: 'ink', width: 1 }] },
    { op: 'mark', how: 'arrow', on: 's1.shadow', note: 'full shadow' },
    { op: 'say', text: 'It works because of a lucky match. The Sun is four hundred times wider than the Moon, and also about four hundred times farther away, so they look the same size.' },
    { op: 'eq', id: 'e1', tex: '\\frac{1{,}390{,}000\\ \\text{km}}{3{,}474\\ \\text{km}} \\approx 400' },
    { op: 'write', id: 'w1', text: '400x wider, about 400x farther', place: 'right' },
    { op: 'mark', how: 'underline', on: 'w1' },
    { op: 'ask', text: 'Why is there no eclipse every month?', choices: ['The Moon is too small', "The Moon's path is tilted", 'The Sun moves away'], answer: 1, why: 'The tilt is about 5°, so most months the shadow misses us.' },
    { op: 'say', text: 'So an eclipse needs a new Moon at the moment its tilted path crosses our line to the Sun. That happens somewhere on Earth about every eighteen months.' },
    { op: 'next', ideas: ['What is a lunar eclipse?', 'Is it safe to look?', 'When is the next one?'] },
  ],
};

const DEMOS: Record<string, Demo> = { ions, pythagoras, revolution, eclipse };

/** The written lesson for a topic: by name, or the closest one. */
export function demoFor(topic: string): Demo {
  const t = topic.toLowerCase();
  if (Object.hasOwn(DEMOS, t)) return DEMOS[t]!;
  if (/ion|chem|nitrate|molecul/.test(t)) return ions;
  if (/french|revolution|history/.test(t)) return revolution;
  if (/eclipse|moon|sun|planet/.test(t)) return eclipse;
  return pythagoras;
}

/** A short answer on the same board, for anything the learner asks in the preview. */
export function answerFor(topic: string, _question: string): LessonOp[] {
  const id = `a${Math.random().toString(36).slice(2, 6)}`;
  if (demoFor(topic) === ions) {
    return [
      { op: 'say', text: 'Look at the bonds. The extra electron is not stuck to one oxygen; all three share it.' },
      { op: 'write', id, text: 'One charge, spread over three oxygens' },
      { op: 'mark', how: 'highlight', on: `${id}:spread` },
      { op: 'say', text: 'That is why we put brackets round the whole group. Shall we go on?' },
      { op: 'next', ideas: ['Go on', 'Another example'] },
    ];
  }
  return [
    { op: 'say', text: 'Good question. Here is the short answer, in one picture.' },
    { op: 'diagram', id, nodes: [{ id: 'a', text: 'What you know' }, { id: 'b', text: 'One step' }, { id: 'c', text: 'The answer', color: 'green' }], edges: [['a', 'b'], ['b', 'c', 'so']], dir: 'right' },
    { op: 'say', text: 'Shall we go on from where we were?' },
    { op: 'next', ideas: ['Go on', 'Explain it another way'] },
  ];
}
