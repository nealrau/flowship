/*
 * Smart mode before-and-after examples: where Flow is typing, what was said,
 * and what lands in the field. Written examples, not a live model.
 */
import type { ReactNode } from 'react';
import type { IconName } from '@ui/icons/icons';
import { Icon } from '@site/components/icon';
import { brand } from '@site/brand';

interface Example {
  title: string;
  app: string;
  appIcon: IconName;
  where: ReactNode;
  said: string;
  plain?: { label: string; text: ReactNode };
  smart: { label: string; text: ReactNode };
  note: ReactNode;
}

const EXAMPLES: Example[] = [
  {
    title: 'Names from context',
    app: 'Mail',
    appIcon: 'mail',
    where: (
      <>
        Replying to <strong className="font-semibold">Ashlee</strong>
      </>
    ),
    said: 'thanks ashley, see you thursday',
    plain: { label: 'Without Smart mode', text: 'Thanks Ashley, see you Thursday.' },
    smart: {
      label: 'With Smart mode',
      text: (
        <>
          Thanks <mark className="px-mark px-0.5">Ashlee</mark>, see you Thursday.
        </>
      ),
    },
    note: <>{brand.assistantName} spells the name the way it appears in the message you are answering.</>,
  },
  {
    title: 'Prompt Mode',
    app: 'ChatGPT',
    appIcon: 'bubble',
    where: 'A new chat in an AI app',
    said: "ok so um I need like a packing list for a three day hike, it's gonna rain, and I don't want to carry more than ten kilos, oh and we're cooking our own food",
    smart: {
      label: 'Prompt Mode',
      text: 'Write a packing list for a three-day hike. Rain is expected, the pack must stay under 10 kg, and we will cook our own food.',
    },
    note: (
      <>
        In AI chat apps like ChatGPT or Claude, {brand.assistantName} switches to Prompt Mode and shapes rambling speech into a clear prompt. The
        bubble shows a label when a mode like this kicks in.
      </>
    ),
  },
];

export function SmartModeExamples() {
  return (
    <div className="grid gap-6 lg:grid-cols-2">
      {EXAMPLES.map((ex) => (
        <article key={ex.title} className="px-shadow" aria-labelledby={`smart-${ex.app}`}>
          <div className="px-frame-lg flex h-full flex-col gap-4 p-4 sm:p-5">
            <h5 id={`smart-${ex.app}`} className="h-disp-1 text-ink">
              {ex.title}
            </h5>
            <dl className="grid gap-3 text-[16px] leading-6">
              <div className="px-frame px-well flex flex-wrap items-center gap-x-3 gap-y-1 px-3 py-2">
                <dt className="sr-only">Where</dt>
                <dd className="label-px flex items-center gap-2 text-ink">
                  <Icon name={ex.appIcon} />
                  {ex.app}
                </dd>
                <dd className="text-ink-muted">{ex.where}</dd>
              </div>
              <div className="grid gap-1">
                <dt className="label-px text-ink-muted">You say</dt>
                <dd className="text-ink">“{ex.said}”</dd>
              </div>
              {ex.plain && (
                <div className="grid gap-1">
                  <dt className="label-px text-ink-muted">{ex.plain.label}</dt>
                  <dd className="text-ink-muted">{ex.plain.text}</dd>
                </div>
              )}
              <div className="grid gap-1">
                <dt className="label-px text-ink">{ex.smart.label}</dt>
                <dd className="text-ink">{ex.smart.text}</dd>
              </div>
            </dl>
            <p className="mt-auto text-[16px] leading-6 text-ink-muted">{ex.note}</p>
          </div>
        </article>
      ))}
    </div>
  );
}
