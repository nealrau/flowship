/*
 * How local processing works: four steps from your voice to your cursor, and
 * the short list of things that touch the network.
 *
 * Step idea from "How It Works Steps" (how-it-works-09) by ln-dev7 on
 * 21st.dev (https://21st.dev/@ln-dev7/components/how-it-works-09, listed with
 * no license, so only the idea was used and no code was copied): numbered
 * markers joined by one connector line, no icons, typography does the work.
 * Here: square pixel markers instead of circles, a dotted pixel rule as the
 * connector, four steps that stack on phones, no kicker label above the
 * heading, no call-to-action button, and token colors only.
 */
import { brand, models } from '@site/brand';
import { FramedScene } from '@site/components/framed-scene';
import { WifiTickDown } from '@site/components/wifi-tick-down';
import { Deco } from '@site/components/deco';

const STEPS = [
  {
    title: 'You talk',
    body: 'The microphone opens only while you dictate, and the audio stays on your Mac.',
  },
  {
    title: 'Speech becomes text on the device',
    body: `${models.sounder.name}, which runs on ${models.sounder.runsOn}, an open model (about 480 MB), downloaded once during setup. Other languages use ${models.sounderEurope.name} or ${models.sounderWorld.name}.`,
  },
  {
    title: 'Cleanup runs locally',
    body: 'A local engine drops fillers, adds punctuation, formats lists, and resolves corrections. The optional polish uses Apple Intelligence, also on the device.',
  },
  {
    title: 'Text lands at your cursor',
    body: 'Your history is saved on your Mac, where you can search it.',
  },
];

const NETWORK = [
  { what: 'Model downloads', why: `Only during setup or when you pick a model to download, such as ${models.sounder.name}.` },
  { what: 'Update checks', why: `So ${brand.name} can offer a new version.` },
  { what: 'Code mode', why: 'It talks to the provider your API key belongs to.' },
];

export function Local() {
  return (
    <section id="local" aria-labelledby="local-title" className="relative bg-paper py-20 sm:py-28">
      {/* The anchor: in the top band on the right, or in the left margin beside the heading on wide screens. */}
      <Deco name="anchor" depth={0.02} className="right-[8%] top-10 sm:block xl:right-[calc(50%+576px)] xl:top-28" />
      {/* Sparkles in the right margin beside the network card. */}
      <Deco name="sparkles" depth={0} className="bottom-44 xl:block xl:left-[calc(50%+576px)]" />
      <div className="mx-auto grid max-w-6xl gap-14 px-4 sm:px-6">
        <div className="grid items-center gap-8 lg:grid-cols-[1fr_514px] lg:gap-12">
          <div className="grid max-w-2xl gap-4">
            <h2 id="local-title" className="h-disp-2 text-ink">
              Your voice stays on your Mac. <WifiTickDown className="-mt-1 ml-1" />
              <span className="sr-only"> Dictation and Agent work with Wi-Fi off.</span>
            </h2>
            <p className="prose-body text-ink">
              {brand.name} is local first. Speech recognition, cleanup, Smart mode, and Agent all run on the device, so they keep working on a
              plane, and your audio never leaves your Mac.
            </p>
          </div>
          <FramedScene id="local" />
        </div>

        <ol className="relative grid gap-8 md:grid-cols-4 md:gap-6">
          <span aria-hidden="true" className="px-rule absolute left-6 right-6 top-6 hidden md:block" />
          <span aria-hidden="true" className="absolute bottom-6 left-6 top-6 w-px border-l border-dashed border-rule md:hidden" />
          {STEPS.map((step, i) => (
            <li key={step.title} className="relative grid grid-cols-[48px_1fr] gap-x-4 gap-y-2 md:grid-cols-1">
              <span className="px-frame label-px relative z-10 grid size-12 place-items-center text-ink">{String(i + 1).padStart(2, '0')}</span>
              <div className="grid gap-2 md:pt-2">
                <h3 className="label-px leading-6 text-ink">{step.title}</h3>
                <p className="text-[16px] leading-6 text-ink-muted">{step.body}</p>
              </div>
            </li>
          ))}
        </ol>

        <div className="px-shadow">
          <div className="px-frame-lg grid gap-6 p-5 sm:p-8 md:grid-cols-[minmax(0,18rem)_1fr] md:gap-10">
            <h3 className="h-disp-1 text-ink">
              What touches the network. <span className="text-ink-muted">Three things, all named here.</span>
            </h3>
            <div className="grid gap-5">
              <dl className="grid gap-3">
                {NETWORK.map((n) => (
                  <div key={n.what} className="grid gap-1 sm:grid-cols-[11rem_1fr] sm:gap-4">
                    <dt className="label-px pt-1 text-ink">{n.what}</dt>
                    <dd className="text-[16px] leading-6 text-ink-muted">{n.why}</dd>
                  </div>
                ))}
              </dl>
              <div className="px-rule" aria-hidden="true" />
              <p className="text-[16px] leading-6 text-ink">Nothing else. {brand.name} has no telemetry.</p>
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}
