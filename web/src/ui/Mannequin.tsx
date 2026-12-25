import type { AimHeight } from "../api/types";

/** Une personne de face, en centimètres : les pieds à zéro, le sommet du crâne à 214. */
export function Mannequin({ className }: { className?: string }) {
  return (
    <g className={className} fill="currentColor" stroke="none">
      <ellipse cx="0" cy="-199" rx="12.5" ry="15" />
      <path d="M-5.5 -187h11v12h-11z" />
      <path d="M-14 -176h28q9 1 10 10l-4 34 -2 20 3 20h-42l3 -20 -2 -20 -4 -34q1 -9 10 -10z" />
      <path d="M-24 -166q-6 2 -8 12l-6 34 -4 27 7 1 6 -26 8 -30zM24 -166q6 2 8 12l6 34 4 27 -7 1 -6 -26 -8 -30z" />
      <path d="M-20 -92h18l-2 44 -3 43h-13l-1 -43zM20 -92h-18l2 44 3 43h13l1 -43z" />
      <path d="M-21 -6h14v6h-19zM21 -6h-14v6h19z" />
    </g>
  );
}

/** Où passe le réticule, en centimètres du sol. */
export const HEIGHT_CM: Record<AimHeight, number> = { head: 199, chest: 145, pelvis: 98, knees: 50, feet: 8 };
