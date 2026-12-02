/*
 * The command menu (Command K or Control K): jump to any screen or settings
 * section, switch modes, or run an action. Built from the Dialog and
 * CommandPanel in packages/ui, so the main window owns the trigger and the
 * shortcut while the panel keeps its search, keyboard and screen reader
 * behavior.
 */
import { useMemo } from 'react';
import { Dialog } from '@ui/components/dialog';
import { CommandPanel, type CommandItem } from '@ui/components/command-palette';

export interface MenuCommand {
  item: CommandItem;
  run: () => void;
}

export interface CommandMenuProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  commands: readonly MenuCommand[];
  /** The trigger that was pressed, so the menu opens from it. Null when a shortcut opened it. */
  origin?: Element | null;
}

export function CommandMenu({ open, onOpenChange, commands, origin }: CommandMenuProps) {
  const items = useMemo(() => commands.map((c) => c.item), [commands]);
  const runs = useMemo(() => new Map(commands.map((c) => [c.item, c.run])), [commands]);
  return (
    <Dialog open={open} onOpenChange={onOpenChange} origin={origin} aria-label="Command menu" placement="top" className="w-[min(560px,100%)]">
      <CommandPanel
        items={items}
        autoFocus
        placeholder="Type a screen, a setting, or an action"
        onClose={() => onOpenChange(false)}
        onRun={(item) => {
          onOpenChange(false);
          runs.get(item)?.();
        }}
      />
    </Dialog>
  );
}
