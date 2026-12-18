import { describe, expect, it } from 'vitest';
import { compile } from './expr';

const at = (src: string, x = 0, y = 0) => compile(src, ['x', 'y'])(x, y);

describe('reading a function', () => {
  it.each<[string, number, number, number]>([
    ['1 + 2 * 3', 0, 0, 7],
    ['(1 + 2) * 3', 0, 0, 9],
    ['8 / 4 / 2', 0, 0, 1],
    ['10 - 4 - 3', 0, 0, 3],
    ['2^3^2', 0, 0, 512],
    ['-x^2', 3, 0, -9],
    ['(-x)^2', 3, 0, 9],
    ['2^-x', 2, 0, 0.25],
    ['2x', 5, 0, 10],
    ['2x^2 + 3x - 1', 2, 0, 13],
    ['1/2x', 4, 0, 2],
    ['xy', 3, 4, 12],
    ['3sin(x)', Math.PI / 2, 0, 3],
    ['xsin(y)', 2, Math.PI / 2, 2],
    ['sin(x)cos(y)', Math.PI / 2, 0, 1],
    ['(x+1)(x-1)', 3, 0, 8],
    ['sin^2(x) + cos^2(x)', 1.234, 0, 1],
    ['sin x', Math.PI / 6, 0, 0.5],
    ['2pi', 0, 0, 2 * Math.PI],
    ['e^x', 1, 0, Math.E],
    ['exp(-(x^2+y^2))', 1, 1, Math.exp(-2)],
    ['ln(e)', 0, 0, 1],
    ['log(1000)', 0, 0, 3],
    ['sqrt(x^2 + y^2)', 3, 4, 5],
    ['abs(-2.5)', 0, 0, 2.5],
    ['min(x, y, 1)', 4, 2, 1],
    ['max(x, y)', 4, 2, 4],
    ['floor(-1.2)', 0, 0, -2],
    ['atan(1)*4', 0, 0, Math.PI],
    ['tanh(0) + sinh(0) + cosh(0)', 0, 0, 1],
    ['1.5e3', 0, 0, 1500],
    ['x - -y', 1, 2, 3],
    ['z = x**2', 3, 0, 9],
    ['f(x, y) = x + y', 1, 2, 3],
    ['2·x − 1', 3, 0, 5],
    ['x²', 4, 0, 16],
  ])('%s', (src, x, y, want) => {
    expect(at(src, x, y)).toBeCloseTo(want, 9);
  });

  it('takes the variables in the order given', () => {
    expect(compile('t - x', ['x', 't'])(1, 10)).toBe(9);
  });

  it('gives a number that is not one where the function has no value', () => {
    expect(at('sqrt(x)', -1)).toBeNaN();
    expect(at('1/x', 0)).toBe(Infinity);
  });

  it.each([
    ['', 'empty'],
    ['2 +', 'ends early'],
    ['(x', '")" is missing'],
    ['x)', 'does not fit'],
    ['foo(x)', '"foo"'],
    ['sin', 'parentheses'],
    ['sin(x, y)', 'one value'],
    ['x $ y', '"$"'],
    ['* x', 'nothing in front'],
    ['constructor(x)', 'constructor'],
    ['x'.repeat(500), 'too long'],
    ['('.repeat(90) + 'x' + ')'.repeat(90), 'nested'],
  ])('says what is wrong with %j', (src, says) => {
    expect(() => compile(src, ['x', 'y'])).toThrow(says);
  });
});
