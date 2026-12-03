/*
 * Minimum specs: the pixel laptop (packages/art, an original drawing with no
 * logos) beside a spec chart. The chart is a real table: row headers, a
 * caption, an icon per row, and short notes under a value.
 *
 * Table idea from "Spec Sheet" by isaiahbjork on 21st.dev
 * (https://21st.dev/@isaiahbjork/components/spec-sheet, listed with no
 * license, so only the idea was used and no code was copied): a semantic
 * table with scoped row headers and a hidden caption, short notes under a
 * value, and a layout that holds up on narrow screens. Here: one column of
 * values, no animation or icon library (the site's own pixel icons), and a
 * stepped pixel frame with dotted rules between rows. No rule above the
 * section: it sits on the same paper as the one before it.
 *
 * Model sizes match the pinned downloads in apps/desktop/src-tauri/src/models.rs.
 */
import { brand } from '@site/brand';
import { Icon } from '@site/components/icon';
import { Laptop } from '@art/Laptop.tsx';
import type { IconName } from '@ui/icons/icons';

const SPECS: { icon: IconName; label: string; value: string; note?: string }[] = [
  { icon: 'chip', label: 'Mac', value: 'Apple Silicon, M1 or later' },
  { icon: 'laptop', label: 'macOS', value: '26 or later' },
  { icon: 'bolt', label: 'Memory', value: '8 GB or more' },
  { icon: 'download', label: 'Free space', value: 'About 1 GB', note: 'For the app and the speech model' },
  {
    icon: 'waveform',
    label: 'Speech',
    value: 'Parakeet, an open model that runs on your Mac',
    note: 'About a 480 MB download during setup. Other languages use Whisper, about 540 MB.',
  },
  { icon: 'agent', label: 'Agent', value: 'Apple Intelligence turned on', note: 'Agent plans on your Mac with it' },
  { icon: 'code', label: 'Code mode', value: 'Your own API key', note: 'Anthropic or an OpenAI-compatible provider' },
  { icon: 'app-window', label: 'Windows', value: 'Windows 11, experimental' },
];

export function Specs() {
  return (
    <section id="specs" aria-labelledby="specs-title" className="bg-paper py-20 sm:py-28">
      <div className="mx-auto grid max-w-6xl items-start gap-10 px-4 sm:px-6 lg:grid-cols-[minmax(0,24rem)_1fr] lg:gap-16">
        <div className="grid content-start gap-6">
          <h2 id="specs-title" className="h-disp-2 text-ink">
            Minimum specs. <span className="text-ink-muted">Any Apple Silicon Mac on macOS 26.</span>
          </h2>
          <div className="flex justify-center lg:justify-start">
            <Laptop scale={2} title="" />
          </div>
        </div>
        <div className="px-shadow">
          <div className="px-frame-lg px-4 py-2 sm:px-6">
            <table className="w-full border-collapse text-left">
              <caption className="sr-only">Minimum specs for {brand.name}</caption>
              <tbody>
                {SPECS.map((spec, i) => (
                  <tr key={spec.label} className={i > 0 ? 'border-t border-dotted border-rule align-top' : 'align-top'}>
                    <th scope="row" className="w-[9.5rem] py-4 pr-4 font-normal sm:w-[12rem]">
                      <span className="flex items-center gap-2 leading-6 text-ink">
                        <Icon name={spec.icon} />
                        <span className="label-px">{spec.label}</span>
                      </span>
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
