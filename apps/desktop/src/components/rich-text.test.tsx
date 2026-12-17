import { describe, expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { RichText, parseInline, parseMarkdown, plainText, revealedAt, wordCount } from './rich-text';

describe('the Markdown Flow writes', () => {
  it('reads inline marks and leaves unclosed ones as text', () => {
    expect(parseInline('**Done.** I renamed `fetch` in _two_ files')).toEqual([
      { t: 'strong', c: [{ t: 'text', v: 'Done.' }] },
      { t: 'text', v: ' I renamed ' },
      { t: 'code', v: 'fetch' },
      { t: 'text', v: ' in ' },
      { t: 'em', c: [{ t: 'text', v: 'two' }] },
      { t: 'text', v: ' files' },
    ]);
    expect(parseInline('2 * 3 * 4 and **half')).toEqual([{ t: 'text', v: '2 * 3 * 4 and **half' }]);
    expect(parseInline('my_file_name.txt')).toEqual([{ t: 'text', v: 'my_file_name.txt' }]);
    expect(parseInline('see [the docs](https://example.com)')[1]).toEqual({ t: 'link', c: [{ t: 'text', v: 'the docs' }], href: 'https://example.com' });
  });

  it('reads blocks: headings, lists, quotes, code, rules', () => {
    const blocks = parseMarkdown("## What's left\n\n- one\n- **two**\n\n1. first\n2. second\n\n> quoted\n\n```\nlet x = 1;\n```\n---\nend");
    expect(blocks.map((b) => b.t)).toEqual(['h', 'ul', 'ol', 'quote', 'pre', 'hr', 'p']);
    expect(blocks[1]).toEqual({ t: 'ul', items: [[{ t: 'text', v: 'one' }], [{ t: 'strong', c: [{ t: 'text', v: 'two' }] }]] });
  });

  it('keeps what a half-streamed code fence has so far', () => {
    expect(parseMarkdown('```\nlet x')).toEqual([{ t: 'pre', v: 'let x' }]);
  });

  it('gives plain words for one-line spots and counts the words it draws', () => {
    expect(plainText("**What's left:** the answer is *C*.")).toBe("What's left: the answer is C.");
    expect(wordCount('- a b\n- c')).toBe(3);
    expect(wordCount('## Two words', true)).toBe(2);
  });
});

describe('the reveal', () => {
  it('paces words and always finishes within about a second', () => {
    expect(revealedAt(0, 10)).toBe(0);
    expect(revealedAt(1, 10)).toBe(1);
    expect(revealedAt(100, 10)).toBeLessThan(10);
    expect(revealedAt(1100, 400)).toBe(400);
    expect(revealedAt(5000, 3)).toBe(3);
  });

  it('draws formatting as elements, never as markup from the text', () => {
    const html = renderToStaticMarkup(<RichText text={'**bold** and <img src=x onerror=alert(1)>'} />);
    expect(html).toContain('<strong class="font-semibold">bold</strong>');
    expect(html).not.toContain('<img');
    expect(html).toContain('&lt;img src=x onerror=alert(1)&gt;');
  });

  it('shows the writing dot while Flow writes and not after', () => {
    expect(renderToStaticMarkup(<RichText text="Hello there" streaming />)).toContain('data-writing-dot');
    const done = renderToStaticMarkup(<RichText text="Hello there" />);
    expect(done).not.toContain('data-writing-dot');
    expect(done).toContain('<p>Hello there</p>');
  });
});
