/*
 * A small safe reader for the functions Flow writes ("sin(x)*cos(y)", "2x^2").
 * No eval: the app's content policy forbids it, and the text comes from a model.
 * Implicit multiplication binds like "*", so 1/2x is (1/2)x; -x^2 is -(x^2).
 * `log` is base 10 and `ln` is natural, as in school.
 */

type Fn = (v: readonly number[]) => number;

const CONSTANTS: Record<string, number> = { pi: Math.PI, e: Math.E };

/** Name, least and most arguments, and the function. */
const FUNCTIONS: Record<string, [min: number, max: number, f: (...a: number[]) => number]> = {
  sin: [1, 1, Math.sin],
  cos: [1, 1, Math.cos],
  tan: [1, 1, Math.tan],
  cot: [1, 1, (x) => 1 / Math.tan(x)],
  sec: [1, 1, (x) => 1 / Math.cos(x)],
  csc: [1, 1, (x) => 1 / Math.sin(x)],
  asin: [1, 1, Math.asin],
  acos: [1, 1, Math.acos],
  atan: [1, 1, Math.atan],
  arcsin: [1, 1, Math.asin],
  arccos: [1, 1, Math.acos],
  arctan: [1, 1, Math.atan],
  sinh: [1, 1, Math.sinh],
  cosh: [1, 1, Math.cosh],
  tanh: [1, 1, Math.tanh],
  sqrt: [1, 1, Math.sqrt],
  cbrt: [1, 1, Math.cbrt],
  abs: [1, 1, Math.abs],
  exp: [1, 1, Math.exp],
  ln: [1, 1, Math.log],
  log: [1, 1, Math.log10],
  floor: [1, 1, Math.floor],
  ceil: [1, 1, Math.ceil],
  round: [1, 1, Math.round],
  sign: [1, 1, Math.sign],
  min: [1, 16, Math.min],
  max: [1, 16, Math.max],
};

type Token = { t: 'num'; v: number } | { t: 'name'; v: string } | { t: 'op'; v: string };

const MAX_LENGTH = 400;
const MAX_DEPTH = 60;

/** The symbols people and models write for the same thing. */
function plain(src: string): string {
  return src
    .replace(/\*\*/g, '^')
    .replace(/[×·⋅]/g, '*')
    .replace(/÷/g, '/')
    .replace(/[−–]/g, '-')
    .replace(/π/g, 'pi')
    .replace(/√/g, 'sqrt')
    .replace(/²/g, '^2')
    .replace(/³/g, '^3')
    .replace(/\[/g, '(')
    .replace(/\]/g, ')');
}

function tokens(src: string, names: string[]): Token[] {
  const out: Token[] = [];
  let i = 0;
  while (i < src.length) {
    const c = src[i]!;
    if (/\s/.test(c)) {
      i++;
      continue;
    }
    const num = /^(\d+\.?\d*|\.\d+)([eE][+-]?\d+)?/.exec(src.slice(i));
    if (num) {
      out.push({ t: 'num', v: Number(num[0]) });
      i += num[0].length;
      continue;
    }
    if (/[a-z]/i.test(c)) {
      const word = /^[a-z]+/i.exec(src.slice(i))![0];
      // "xsin" is x times sin: take the longest name we know from the front, keeping case only when it matters.
      const known = names.find((n) => word.startsWith(n)) ?? names.find((n) => word.toLowerCase().startsWith(n.toLowerCase()));
      if (!known) throw new Error(`"${word}" is not a name this function can use.`);
      out.push({ t: 'name', v: known });
      i += known.length;
      continue;
    }
    if ('+-*/^(),'.includes(c)) {
      out.push({ t: 'op', v: c });
      i++;
      continue;
    }
    throw new Error(`"${c}" cannot be read in a function.`);
  }
  return out;
}

/** Compiles the function. The returned one takes the variables in the order given. Throws a plain sentence. */
export function compile(src: string, vars: string[]): (...args: number[]) => number {
  if (typeof src !== 'string' || !src.trim()) throw new Error('The function is empty.');
  if (src.length > MAX_LENGTH) throw new Error('The function is too long.');
  // "z = ..." and "f(x, y) = ..." name the result; only the right side matters.
  const text = plain(src).replace(/^\s*[a-z]\s*(\([a-z\s,]*\))?\s*=(?!=)/i, '');
  if (!text.trim()) throw new Error('The function is empty.');
  const names = [...vars, ...Object.keys(CONSTANTS), ...Object.keys(FUNCTIONS)].sort((a, b) => b.length - a.length);
  const toks = tokens(text, names);
  let at = 0;
  let depth = 0;

  const peek = (v: string) => toks[at]?.t === 'op' && toks[at]!.v === v;
  const take = (v: string) => (peek(v) ? (at++, true) : false);
  const need = (v: string) => {
    if (!take(v)) throw new Error(at >= toks.length ? `The function ends early: "${v}" is missing.` : `"${v}" was expected before "${toks[at]!.v}".`);
  };

  function sum(): Fn {
    if (++depth > MAX_DEPTH) throw new Error('The function is nested too deeply.');
    let a = product();
    for (;;) {
      if (take('+')) {
        const l = a, r = product();
        a = (v) => l(v) + r(v);
      } else if (take('-')) {
        const l = a, r = product();
        a = (v) => l(v) - r(v);
      } else {
        depth--;
        return a;
      }
    }
  }

  function product(): Fn {
    let a = signed();
    for (;;) {
      if (take('*')) {
        const l = a, r = signed();
        a = (v) => l(v) * r(v);
      } else if (take('/')) {
        const l = a, r = signed();
        a = (v) => l(v) / r(v);
      } else if (startsFactor()) {
        const l = a, r = power();
        a = (v) => l(v) * r(v);
      } else return a;
    }
  }

  const startsFactor = () => at < toks.length && (toks[at]!.t !== 'op' || toks[at]!.v === '(');

  function signed(): Fn {
    let minus = false;
    for (;;) {
      if (take('-')) minus = !minus;
      else if (!take('+')) break;
    }
    const a = power();
    return minus ? (v) => -a(v) : a;
  }

  function power(): Fn {
    const base = atom();
    if (!take('^')) return base;
    const up = exponent();
    return (v) => base(v) ** up(v);
  }

  /** Right to left, and a sign may come first: 2^-x, 2^3^2 = 2^9. */
  function exponent(): Fn {
    if (++depth > MAX_DEPTH) throw new Error('The function is nested too deeply.');
    const up = signed();
    depth--;
    return up;
  }

  function atom(): Fn {
    const tok = toks[at];
    if (!tok) throw new Error('The function ends early.');
    at++;
    if (tok.t === 'num') return () => tok.v;
    if (tok.t === 'name') {
      const i = vars.indexOf(tok.v);
      if (i >= 0) return (v) => v[i]!;
      if (Object.hasOwn(CONSTANTS, tok.v)) {
        const c = CONSTANTS[tok.v]!;
        return () => c;
      }
      return call(tok.v);
    }
    if (tok.v === '(') {
      const a = sum();
      need(')');
      return a;
    }
    throw new Error(`"${tok.v}" has nothing in front of it.`);
  }

  function call(name: string): Fn {
    const [min, max, f] = FUNCTIONS[name]!;
    // sin^2(x) is (sin x)^2.
    const up = take('^') ? exponentOfName() : null;
    let args: Fn[];
    if (take('(')) {
      args = [sum()];
      while (take(',')) args.push(sum());
      need(')');
    } else if (startsFactor()) {
      args = [power()];
    } else throw new Error(`"${name}" needs something in parentheses.`);
    if (args.length < min || args.length > max) throw new Error(`"${name}" takes ${max === 1 ? 'one value' : 'at least one value'}.`);
    const first = args[0]!;
    const value: Fn = args.length === 1 ? (v) => f(first(v)) : (v) => f(...args.map((a) => a(v)));
    return up === null ? value : (v) => value(v) ** up;
  }

  function exponentOfName(): number {
    const minus = take('-');
    const tok = toks[at++];
    if (tok?.t !== 'num') throw new Error('A power after a function name must be a number.');
    return minus ? -tok.v : tok.v;
  }

  const body = sum();
  if (at < toks.length) throw new Error(`"${toks[at]!.v}" does not fit there.`);
  return (...args) => body(args);
}
