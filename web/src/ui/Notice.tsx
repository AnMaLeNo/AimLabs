import type { ReactNode } from "react";

import { cx } from "./classes";
import { Icon } from "./icons";

/** Une phrase qui prévient, à côté de ce qu'elle concerne, avec de quoi y remédier. */
export function Notice({ children, action, error = false, className }: { children: ReactNode; action?: ReactNode; error?: boolean; className?: string }) {
  return (
    <div role={error ? "alert" : undefined} className={cx("flex items-start gap-2 text-sm", error ? "text-kill-ink" : "text-ink", className)}>
      <Icon name={error ? "cross" : "warning"} className="mt-[0.12em] shrink-0" />
      <div className="min-w-0 flex-1">
        {children}
        {action && <div className="mt-1.5">{action}</div>}
      </div>
    </div>
  );
}

/** Un écran, ou un coin d'écran, qui n'a rien à montrer : il dit pourquoi et quoi faire. */
export function Empty({ title, children, action }: { title: string; children?: ReactNode; action?: ReactNode }) {
  return (
    <div className="max-w-[34rem]">
      <h2 className="text-lg">{title}</h2>
      {children && <div className="mt-1.5 space-y-2 text-ink-2">{children}</div>}
      {action && <div className="mt-4 flex flex-wrap gap-2">{action}</div>}
    </div>
  );
}
