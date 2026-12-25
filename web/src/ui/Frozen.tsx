import type { ReactNode } from "react";

/** Fige d'un coup toutes les commandes qu'il contient, tant que `when`. */
export function Frozen({ when, className, children }: { when: boolean; className?: string; children: ReactNode }) {
  return (
    <fieldset disabled={when} className="min-w-0">
      {/* Chrome lâche le curseur qu'on tire dès que `fieldset` gagne ou perd un enfant : il n'en a qu'un, toujours là. */}
      <div className={className}>{children}</div>
    </fieldset>
  );
}
