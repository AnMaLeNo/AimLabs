import { type ComponentProps, type ReactNode, useEffect, useState } from "react";

import { cx } from "./classes";
import { useEscape } from "./escape";
import { Icon, type IconName } from "./icons";

type Look = "action" | "plain" | "quiet" | "danger";

const LOOKS: Record<Look, string> = {
  action: "bg-tracer text-page font-[660] enabled:hover:bg-tracer-lift disabled:bg-press disabled:text-ink-3",
  plain: "border border-line-strong text-ink enabled:hover:bg-press disabled:border-line disabled:text-ink-3",
  quiet: "text-ink-2 enabled:hover:bg-press enabled:hover:text-ink disabled:text-ink-3/60",
  danger: "border border-kill-ink/60 text-kill-ink enabled:hover:bg-kill-ink enabled:hover:text-page disabled:border-line disabled:text-ink-3",
};

export function buttonClass(look: Look = "plain", small = false): string {
  return cx(
    "inline-flex shrink-0 items-center justify-center gap-[0.45em] rounded-sm font-[560] whitespace-nowrap transition-colors duration-100 max-sm:min-h-11",
    small ? "min-h-[1.86rem] px-2 text-sm" : "min-h-[2.3rem] px-3.5",
    LOOKS[look],
  );
}

type ButtonProps = ComponentProps<"button"> & { look?: Look; small?: boolean; icon?: IconName };

export function Button({ look, small, icon, className, children, ...props }: ButtonProps) {
  return (
    <button type="button" {...props} className={cx(buttonClass(look, small), className)}>
      {icon && <Icon name={icon} />}
      {children}
    </button>
  );
}

/** Un geste qui ne se défait pas : le premier clic demande, le second fait. Échap, ou s'en aller, annule. */
export function ConfirmButton({ children, confirm, onConfirm, ...props }: Omit<ButtonProps, "onClick"> & { confirm: ReactNode; onConfirm(): void }) {
  const [asking, setAsking] = useState(false);
  useEscape(asking, () => setAsking(false));
  useEffect(() => {
    if (!asking) return;
    const timer = setTimeout(() => setAsking(false), 5000);
    return () => clearTimeout(timer);
  }, [asking]);
  return (
    <Button
      {...props}
      look={asking ? "danger" : props.look}
      onBlur={() => setAsking(false)}
      onClick={() => {
        if (asking) onConfirm();
        setAsking(!asking);
      }}
    >
      <span aria-live="polite">{asking ? confirm : children}</span>
    </Button>
  );
}
