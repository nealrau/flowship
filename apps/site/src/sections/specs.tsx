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
import { brand, models } from '@site/brand';
import { Icon } from '@site/components/icon';
import { useMedia } from '@site/lib/media';
import { Laptop } from '@art/Laptop.tsx';
import type { IconName } from '@ui/icons/icons';

const SPECS: { icon: IconName; label: string; value: string; note?: string }[] = [
  { icon: 'chip', label: 'Mac', value: 'Any Apple Silicon Mac', note: 'Including MacBook Neo' },
  { icon: 'laptop', label: 'macOS', value: '26 or later' },
  { icon: 'bolt', label: 'Memory', value: '8 GB or more', note: 'Under 12 GB, Flow uses a smaller model' },
  { icon: 'download', label: 'Free space', value: 'About 1 GB', note: 'For the app and the speech model' },
  {
    icon: 'waveform',
    label: 'Speech',
    value: `${models.sounder.name}, on your Mac`,
    note: `Runs on ${models.sounder.runsOn}, an open model: about a 480 MB download during setup. Other languages use ${models.sounderWorld.name} (${models.sounderWorld.runsOn}), about 540 MB.`,
  },
  { icon: 'agent', label: 'Agent', value: `${models.tiller.name} or ${models.helm.name}, open models that run on your Mac`, note: `${models.tiller.name} (${models.tiller.runsOn}) is a 1.1 GB download; ${models.helm.name} (${models.helm.runsOn}) is 2.5 GB, with 12 GB of memory or more` },
  { icon: 'code', label: 'Code mode', value: 'Your own API key', note: 'From any AI provider, including free ones' },
  { icon: 'app-window', label: 'Windows', value: 'Windows 11, coming later' },
];

export function Specs() {
  // The laptop is 158 x 138 art px: 632 px wide at 4x on wide screens, 474 px at 3x, 316 px at 2x on phones.
  const wide = useMedia('(min-width: 1280px)');
  const roomy = useMedia('(min-width: 560px)');
  const scale = wide ? 4 : roomy ? 3 : 2;
  return (
    <section id="specs" aria-labelledby="specs-title" className="bg-paper py-20 sm:py-28">
      <div className="mx-auto grid max-w-6xl gap-10 px-4 sm:px-6">
        <h2 id="specs-title" className="h-disp-2 text-ink">
          Minimum specs. <span className="text-ink-muted">Any Apple Silicon Mac on macOS 26.</span>
        </h2>
        <div className="grid items-center gap-10 lg:grid-cols-[474px_minmax(0,1fr)] lg:gap-12 xl:grid-cols-[632px_minmax(0,1fr)]">
          <div className="flex justify-center">
            <Laptop scale={scale} title="" />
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
      </div>
    </section>
  );
}
