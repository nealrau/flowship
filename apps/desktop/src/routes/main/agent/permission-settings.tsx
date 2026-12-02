/*
 * Settings > Agent: the same permission picker the Agent screen shows, the
 * mode's line, the hard limits, and the Custom rules editor in place while
 * Custom is on.
 */
import { useId } from 'react';
import { CustomRulesEditor } from './custom-rules';
import { FLOW } from './flow';
import { HARD_LIMITS, PermissionLine, PermissionPicker, useAgentPermission } from './permission';
import { useAgent } from './use-agent';

export function PermissionSettings() {
  const permission = useAgentPermission();
  const { seenTools } = useAgent();
  const lineId = useId();
  return (
    <div className="@container flex flex-col gap-4">
      <PermissionPicker permission={permission} label={`When ${FLOW} pauses`} describedBy={lineId} className="justify-between" />
      <PermissionLine mode={permission.mode} id={lineId} />
      <p className="text-[13px] leading-5 text-ink-muted">Hard limits hold in every mode: {HARD_LIMITS}</p>
      {permission.mode === 'custom' && (
        <div className="border-t border-rule pt-4">
          <CustomRulesEditor rules={permission.rules} onChange={permission.setRules} seenTools={seenTools()} />
        </div>
      )}
    </div>
  );
}
