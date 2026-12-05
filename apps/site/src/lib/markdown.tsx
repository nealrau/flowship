/*
 * A small Markdown renderer for the legal pages (docs/privacy.md, docs/terms.md).
 * It knows only what those two documents use: headings, paragraphs, bullet lists
 * (an item may carry a second paragraph, indented), tables, bold, inline code and
 * links. Nothing is ever set as HTML: every piece of text becomes a React node,
 * so a document cannot inject markup.
 */
import type { ReactNode } from 'react';

type Block =
  | { kind: 'heading'; level: 1 | 2 | 3; text: string }
  | { kind: 'paragraph'; text: string }
  | { kind: 'list'; items: string[][] }
  | { kind: 'table'; head: string[]; rows: string[][] };

const cellsOf = (line: string) =>
  line
    .trim()
    .replace(/^\||\|$/g, '')
    .split('|')
    .map((cell) => cell.trim());

/** Splits a document into blocks. Exported for the page's table of contents. */
export function parseMarkdown(source: string): Block[] {
  const lines = source.replace(/\r\n/g, '\n').split('\n');
  const blocks: Block[] = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i] ?? '';
    if (line.trim() === '') {
      i++;
      continue;
    }
    const heading = /^(#{1,3})\s+(.*)$/.exec(line);
    if (heading) {
      blocks.push({ kind: 'heading', level: (heading[1] ?? '#').length as 1 | 2 | 3, text: (heading[2] ?? '').trim() });
      i++;
      continue;
    }
    if (line.startsWith('|')) {
      const table: string[] = [];
      while (i < lines.length && (lines[i] ?? '').startsWith('|')) table.push(lines[i++] ?? '');
      const [head, , ...rows] = table;
      blocks.push({ kind: 'table', head: cellsOf(head ?? ''), rows: rows.map(cellsOf) });
      continue;
    }
    if (line.startsWith('- ')) {
      const items: string[][] = [];
      while (i < lines.length) {
        const current = lines[i] ?? '';
        if (current.startsWith('- ')) {
          items.push([current.slice(2).trim()]);
          i++;
        } else if (current.startsWith('  ') && current.trim() !== '' && items.length > 0) {
          // An indented line after a blank one starts a new paragraph of the item; otherwise it continues the last one.
          const item = items[items.length - 1] as string[];
          if ((lines[i - 1] ?? '').trim() === '') item.push(current.trim());
          else item[item.length - 1] = `${item[item.length - 1]} ${current.trim()}`;
          i++;
        } else if (current.trim() === '' && ((lines[i + 1] ?? '').startsWith('- ') || (lines[i + 1] ?? '').startsWith('  '))) {
          i++;
        } else {
          break;
        }
      }
      blocks.push({ kind: 'list', items });
      continue;
    }
    const paragraph: string[] = [];
    while (i < lines.length && (lines[i] ?? '').trim() !== '' && !/^(#{1,3}\s|- |\|)/.test(lines[i] ?? '')) paragraph.push((lines[i++] ?? '').trim());
    blocks.push({ kind: 'paragraph', text: paragraph.join(' ') });
  }
  return blocks;
}

/** A heading's anchor: lower case words joined by dashes. */
export const slugOf = (text: string) =>
  text
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-|-$/g, '');

const INLINE = /(\*\*[^*]+\*\*|`[^`]+`|\[[^\]]+\]\([^)\s]+\)|https?:\/\/[^\s)]+[^\s).,;:])/g;

/** Only web, mail and same-site links become links; anything else stays text. */
const safeHref = (href: string) => (/^(https?:\/\/|mailto:|\/|#)/.test(href) ? href : null);

function inline(text: string): ReactNode[] {
  return text.split(INLINE).map((part, i) => {
    if (part.startsWith('**') && part.endsWith('**') && part.length > 4) return <strong key={i}>{inline(part.slice(2, -2))}</strong>;
    if (part.startsWith('`') && part.endsWith('`') && part.length > 2) return <code key={i}>{part.slice(1, -1)}</code>;
    const link = /^\[([^\]]+)\]\(([^)\s]+)\)$/.exec(part);
    const href = link ? safeHref(link[2] ?? '') : /^https?:\/\//.test(part) ? part : null;
    if (href) {
      return (
        <a key={i} href={href} rel="noopener" className="px-link">
          {link ? link[1] : part}
        </a>
      );
    }
    return link ? link[1] : part;
  });
}

/** The document as React nodes. The first level 1 heading is left to the page, which draws its own title. */
export function Markdown({ source }: { source: string }) {
  const blocks = parseMarkdown(source);
  const first = blocks.findIndex((b) => b.kind === 'heading' && b.level === 1);
  return (
    <>
      {blocks.map((block, i) => {
        if (i === first) return null;
        if (block.kind === 'heading') {
          const Tag = block.level === 3 ? 'h3' : 'h2';
          return (
            <Tag key={i} id={slugOf(block.text)} className="legal-heading h-disp-1 text-ink">
              {block.text}
            </Tag>
          );
        }
        if (block.kind === 'paragraph') return <p key={i}>{inline(block.text)}</p>;
        if (block.kind === 'list') {
          return (
            <ul key={i}>
              {block.items.map((item, n) => (
                <li key={n}>
                  {item.map((paragraph, k) => (k === 0 ? <span key={k}>{inline(paragraph)}</span> : <p key={k}>{inline(paragraph)}</p>))}
                </li>
              ))}
            </ul>
          );
        }
        return (
          <div key={i} className="legal-table" role="region" aria-label="Table" tabIndex={0}>
            <table>
              <thead>
                <tr>
                  {block.head.map((cell, n) => (
                    <th key={n} scope="col">
                      {inline(cell)}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {block.rows.map((row, n) => (
                  <tr key={n}>
                    {row.map((cell, k) => (
                      <td key={k}>{inline(cell)}</td>
                    ))}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        );
      })}
    </>
  );
}
