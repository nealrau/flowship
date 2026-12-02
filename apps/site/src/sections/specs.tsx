/*
 * Minimum specs as a real table: row headers, a caption, and notes under a
 * value.
 *
 * Idea from "Spec Sheet" by isaiahbjork on 21st.dev
 * (https://21st.dev/@isaiahbjork/components/spec-sheet, listed with no
 * license, so only the idea was used and no code was copied): a semantic
 * table with scoped row headers and a hidden caption, short notes under a
 * value, and a layout that holds up on narrow screens. Here: one column of
 * values instead of up to three variants (no variant picker or "differences
 * only" switch), no animation or theme libraries, no icon library, and a
 * stepped pixel frame with dotted rules between rows.
 */
import { brand } from '@site/brand';

const SPECS: { label: string; value: string; note?: string }[] = [
  { label: 'Mac', value: 'Apple Silicon, M1 or later' },
  { label: 'macOS', value: '26 or later' },
  { label: 'Apple Intelligence', value: 'Turned on, for Agent and the optional polish' },
  {
    label: 'Speech',
    value: 'Apple’s on-device speech, already on your Mac',
    note: 'Optional: Parakeet, an open model, about a 480 MB download',
  },
  { label: 'Code mode', value: 'An API key from Anthropic or an OpenAI-compatible provider' },
  { label: 'Windows', value: 'A Windows 11 build is available and experimental' },
];

export function Specs() {
  return (
    <section id="specs" aria-labelledby="specs-title" className="border-t border-ink bg-paper py-20 sm:py-28">
      <div className="mx-auto grid max-w-6xl gap-10 px-4 sm:px-6 lg:grid-cols-[minmax(0,22rem)_1fr] lg:gap-16">
        <div className="grid content-start gap-4">
          <h2 id="specs-title" className="h-disp-2 text-ink">
            Minimum specs. <span className="text-ink-muted">Any Apple Silicon Mac on macOS 26.</span>
          </h2>
          <p className="prose-body text-ink">
            {brand.name} is built for Apple Silicon and the on-device speech and language frameworks that arrived with macOS 26.
          </p>
        </div>
        <div className="px-shadow">
          <div className="px-frame-lg px-4 py-2 sm:px-6">
            <table className="w-full border-collapse text-left">
              <caption className="sr-only">Minimum specs for {brand.name}</caption>
              <tbody>
                {SPECS.map((spec, i) => (
                  <tr key={spec.label} className={i > 0 ? 'border-t border-dotted border-rule align-top' : 'align-top'}>
                    <th scope="row" className="w-[8.5rem] py-4 pr-4 font-normal sm:w-[12rem]">
                      <span className="label-px block leading-6 text-ink">{spec.label}</span>
                    </th>
                    <td className="py-4 text-[16px] leading-6 text-ink">
                      {spec.value}
                      {spec.note && <span className="mt-1 block text-[16px] leading-6 text-ink-muted">{spec.note}</span>}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      </div>
    </section>
  );
}
