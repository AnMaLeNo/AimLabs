import type { ReactNode } from "react";

import { cx } from "./classes";

export function Kbd({ children, className }: { children: ReactNode; className?: string }) {
  return (
    <kbd
      className={cx(
        "narrow inline-flex min-w-[1.6em] items-center justify-center rounded-sm border border-current/45 px-[0.4em] py-[0.05em] font-sans text-xs font-[560] whitespace-nowrap",
        className,
      )}
    >
      {children}
    </kbd>
  );
}
