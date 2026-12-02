import type { ReactNode } from 'react';

export function Section({ id, title, note, children }: { id: string; title: string; note?: string; children: ReactNode }) {
  return (
    <section id={id} className="flex flex-col gap-4 border-t border-rule py-10">
      <h2 className="font-display text-disp-2 text-ink">{title}</h2>
      {note && <p className="max-w-2xl text-[15px] leading-6 text-ink-muted">{note}</p>}
      <div className="flex flex-wrap items-end gap-8">{children}</div>
    </section>
  );
}

export function Specimen({ label, children }: { label: string; children: ReactNode }) {
  return (
    <figure className="flex max-w-56 flex-col items-start gap-2">
      <div className="flex min-h-12 items-end">{children}</div>
      <figcaption className="font-pixel text-px-1 text-ink-faint">{label}</figcaption>
    </figure>
  );
}
