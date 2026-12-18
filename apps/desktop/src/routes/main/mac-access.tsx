/*
 * Settings > Rules and access > Mac access (src-tauri restricted.rs): what
 * macOS and the app in front let FlowShip do, each with its state in words,
 * what it affects, and a button to the System Settings page that changes it.
 * When an app holds the Mac in a controlled session, what macOS says about the
 * app and what Apple suggests are two separate parts: facts first, advice for
 * someone who did not start it after. Never a judgment of the app.
 */
import { useCallback, useEffect, useState } from 'react';
import { bridge } from '@/bridge';
import type { AccessReport, Held } from '@/bridge/areas/restricted';
import { Button } from '@ui/components/button';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { CopyButton, LinkButton, MarkNote, Panel, Rule, copyText } from './kit';
import { SettingsPageBody } from './pages';
import { pageTitleId } from './routes';

export function MacAccessPage() {
  const [report, setReport] = useState<AccessReport | null>(null);
  const [failed, setFailed] = useState(false);
  const read = useCallback(
    () =>
      void bridge.restricted
        .report()
        .then((r) => {
          setReport(r);
          setFailed(false);
        })
        .catch(() => setFailed(true)),
    [],
  );
  // Read when the page opens, when a permission or a controlled session changes, and when the person comes back from System Settings.
  useEffect(() => {
    read();
    const offs = [bridge.on('permissions', read), bridge.on('restricted', read)];
    window.addEventListener('focus', read);
    return () => {
      offs.forEach((off) => off());
      window.removeEventListener('focus', read);
    };
  }, [read]);
  return (
    <SettingsPageBody titleId={pageTitleId('mac')} title="Mac access" description="What macOS lets FlowShip do right now. FlowShip follows these limits and never works around them.">
      {failed && <MarkNote>This could not be read. Open the page again in a moment.</MarkNote>}
      {report?.held && <HeldPanel held={report.held} />}
      {report && (
        <Panel tone="quiet" className="px-4 py-1">
          <ul aria-label="What macOS allows" className="flex flex-col">
            {report.rows.map((row, i) => (
              <li key={row.id} data-access={row.id}>
                {i > 0 && <Rule />}
                <div className="flex flex-wrap items-start justify-between gap-x-6 gap-y-2 py-3">
                  <div className="flex min-w-[12rem] flex-1 flex-col gap-1.5">
                    <span className="font-pixel text-px-1 text-ink">{row.name}</span>
                    <span className="max-w-[56ch] text-[13px] leading-5 text-ink-muted">{row.affects}</span>
                  </div>
                  <div className="flex max-w-[16rem] shrink-0 items-center gap-3">
                    {row.attention ? <MarkNote>{row.state}</MarkNote> : <span className="text-[13px] leading-5 text-ink">{row.state}</span>}
                    {row.fix && (
                      <Button size="sm" variant={row.attention ? 'primary' : 'ghost'} aria-label={`${row.attention ? 'Fix' : 'Open'} ${row.name} in System Settings`} onClick={() => void bridge.system.openSettingsPane(row.fix!)}>
                        {row.attention ? 'Fix' : 'Open'}
                      </Button>
                    )}
                  </div>
                </div>
              </li>
            ))}
          </ul>
        </Panel>
      )}
      {report && (
        <div className="flex flex-wrap items-center gap-3">
          <CopyButton label="Copy details" onCopy={() => copyText(report.details)} />
          <span className="text-[13px] leading-5 text-ink-muted">States and versions only: no names, no apps, nothing you wrote.</span>
        </div>
      )}
    </SettingsPageBody>
  );
}

export function HeldPanel({ held }: { held: Held }) {
  return (
    <Panel className="flex flex-col gap-4 px-4 py-4">
      <section aria-labelledby="held-facts" className="flex flex-col gap-2" data-held="facts">
        <h3 id="held-facts" className="flex items-center gap-2 font-pixel text-px-1 text-ink">
          <PixelIcon name="pause" className="shrink-0" />
          {held.line}
        </h3>
        <p className="text-[14px] leading-6 text-ink">{held.facts}</p>
        <p className="text-[13px] leading-5 text-ink-muted">An exam or a kiosk does this on purpose. Dictation with your own key keeps working, and Flow comes back by itself when it ends.</p>
      </section>
      {held.advice.length > 0 && (
        <section aria-labelledby="held-advice" className="flex flex-col gap-2 border-t border-rule pt-4" data-held="advice">
          <h3 id="held-advice" className="font-pixel text-px-1 text-ink">
            If you did not start this
          </h3>
          <ul className="flex list-disc flex-col gap-1 pl-5 text-[13px] leading-5 text-ink">
            {held.advice.map((line) => (
              <li key={line}>{line}</li>
            ))}
          </ul>
          {held.supportUrl && (
            <p className="text-[13px] leading-5 text-ink-muted">
              <LinkButton onClick={() => void bridge.restricted.support()}>How to start in safe mode, from Apple</LinkButton>
            </p>
          )}
        </section>
      )}
    </Panel>
  );
}
