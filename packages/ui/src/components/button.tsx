/*
 * Button: FlowShip's one button, in four roles and three sizes plus icon-only.
 *
 * Built on the shadcn/ui Button pattern (https://ui.shadcn.com/docs/components/button):
 * a native <button>, cva variants and sizes, forwardRef, every native prop
 * passed through, and disabled buttons ignoring the pointer. Kept: the variant
 * and size props, the icon sizes, `type` defaulting to "button". Changed for
 * FlowShip: no asChild (no Radix Slot), no rounded corners or rings; the
 * stepped .px-frame is a layer behind the label, so the theme's 2 px focus
 * outline is never clipped; primary buttons stand on a hard .px-shadow, lift
 * 1 px on hover while the shadow holds still (its offset grows to 3 px), and
 * press 2 px down into it, all instant (docs/design/motion.md, recipe 7);
 * labels are Inkstep Mono at 16 px; the destructive role is
 * a quiet `mark` highlighter, because red is reserved for the live microphone;
 * `loading` shows the stepped pixel spinner, sets aria-busy and aria-disabled,
 * and keeps focus on the button; `demoState` pins hover, press or focus for the
 * gallery and screenshots.
 */
import { forwardRef, type ButtonHTMLAttributes, type ReactNode } from 'react';
import { cva, type VariantProps } from 'class-variance-authority';
import { cn } from './cn';
import { FrameLayer, PixelSpinner } from './pixel';

export const buttonVariants = cva(
  'group/btn relative isolate inline-flex shrink-0 cursor-pointer select-none items-center justify-center whitespace-nowrap font-pixel text-px-1 disabled:pointer-events-none disabled:text-ink-faint',
  {
    variants: {
      variant: {
        primary: 'text-paper',
        secondary: 'text-ink',
        ghost: 'text-ink',
        danger: 'text-ink hover:text-on-mark',
      },
      size: {
        sm: 'h-6 gap-1.5 px-2',
        md: 'h-8 gap-2 px-3',
        lg: 'h-10 gap-2 px-4',
        'icon-sm': 'size-6',
        icon: 'size-8',
      },
    },
    defaultVariants: { variant: 'secondary', size: 'md' },
  },
);

type Variant = NonNullable<VariantProps<typeof buttonVariants>['variant']>;

// Frame fill per role. Hover appears twice: live, and pinned for demoState.
const FRAME: Record<Variant, string> = {
  primary: '[--frame-fill:var(--ink)] group-hover/btn:[--frame-fill:var(--ink-muted)]',
  secondary: 'group-hover/btn:[--frame-fill:var(--paper-sunken)]',
  ghost: '[--frame-color:transparent] [--frame-fill:transparent] group-hover/btn:[--frame-fill:var(--paper-sunken)]',
  danger: 'group-hover/btn:[--frame-fill:var(--mark)]',
};
const FRAME_HOVER: Record<Variant, string> = {
  primary: '[--frame-fill:var(--ink-muted)]',
  secondary: '[--frame-fill:var(--paper-sunken)]',
  ghost: '[--frame-fill:var(--paper-sunken)]',
  danger: '[--frame-fill:var(--mark)]',
};
const FRAME_DISABLED = 'group-disabled/btn:[--frame-fill:var(--paper-sunken)] group-disabled/btn:[--frame-color:var(--ink-faint)]';

export type ButtonDemoState = 'hover' | 'active' | 'focus';

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement>, VariantProps<typeof buttonVariants> {
  /** A glyph before the label. Icon-only buttons put the glyph in children and need aria-label. */
  icon?: ReactNode;
  /** Something after the label, usually a Keycap or Shortcut. */
  trailing?: ReactNode;
  /** Stand on a hard pixel shadow and press into it. Default: primary only. */
  raised?: boolean;
  /** Busy: shows the stepped spinner, sets aria-busy and aria-disabled, ignores clicks, keeps focus. */
  loading?: boolean;
  /** Pins a visual state for the gallery and screenshots. */
  demoState?: ButtonDemoState;
}

export const Button = forwardRef<HTMLButtonElement, ButtonProps>(function Button(
  { className, variant, size, icon, trailing, raised, loading = false, demoState, type = 'button', onClick, children, ...props },
  ref,
) {
  const v: Variant = variant ?? 'secondary';
  const lifted = raised ?? v === 'primary';
  const pinned = demoState === 'hover' || demoState === 'active';
  const label =
    v === 'danger' && children != null ? (
      <span className="bg-mark px-1 text-on-mark group-disabled/btn:bg-transparent group-disabled/btn:text-ink-faint">{children}</span>
    ) : (
      children
    );

  return (
    <button
      ref={ref}
      type={type}
      aria-busy={loading || undefined}
      aria-disabled={loading || undefined}
      data-demo={demoState}
      onClick={loading ? (event) => event.preventDefault() : onClick}
      className={cn(
        buttonVariants({ variant: v, size }),
        // Raised: lift 1 px on hover (pointer devices only), press 2 px into the shadow. Flat: 1 px press. All instant.
        !loading &&
          (lifted
            ? 'enabled:hover:-translate-x-px enabled:hover:-translate-y-px enabled:active:translate-x-[2px] enabled:active:translate-y-[2px]'
            : 'enabled:active:translate-y-px'),
        demoState === 'hover' && lifted && '-translate-x-px -translate-y-px',
        demoState === 'active' && (lifted ? 'translate-x-[2px] translate-y-[2px]' : 'translate-y-px'),
        demoState === 'focus' && 'outline-2 outline-offset-2 outline-ink outline-solid',
        pinned && v === 'danger' && 'text-on-mark',
        loading && 'cursor-progress',
        className,
      )}
      {...props}
    >
      <FrameLayer
        shadow={lifted}
        className={cn(FRAME[v], v !== 'ghost' && FRAME_DISABLED, pinned && FRAME_HOVER[v])}
        // While lifted the shadow's offset grows to 3 px, so the shadow itself stays where it was.
        shadowClassName={cn(
          !loading && 'group-hover/btn:[filter:drop-shadow(3px_3px_0_var(--ink))] group-active/btn:[filter:none]',
          'group-disabled/btn:[filter:none]',
          demoState === 'hover' && '[filter:drop-shadow(3px_3px_0_var(--ink))]',
          demoState === 'active' && '[filter:none]',
        )}
      />
      {loading ? <PixelSpinner /> : icon}
      {label}
      {trailing}
    </button>
  );
});

export default Button;
