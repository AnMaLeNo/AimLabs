import type { Span, Zone } from "../api/types";

/** Une marque sur la ligne d'un essai. */
export type SheetMark =
  /** Une balle, et ce qu'elle a touché. */
  | { kind: "shot"; at: number; hit: Zone | null }
  /** Le réticule arrive sur la cible. */
  | { kind: "reach"; at: number };

/** Un essai : une ligne de la fiche. */
export interface SheetRow {
  key: string;
  /** À gauche : ce qui distingue cet essai des autres. */
  label: string;
  success: boolean;
  /** Le chemin parcouru, en filet. */
  path: Span | null;
  /** Quand (ou où) la cible est sous le réticule. */
  body: readonly Span[];
  /** Quand (ou où) le bot l'a signalée, à raison. */
  seen: readonly Span[];
  /** Quand (ou où) il l'a signalée alors que le réticule était à côté. `wrong` : assez loin pour lui être compté à tort. */
  beside: readonly (Span & { wrong: boolean })[];
  marks: readonly SheetMark[];
  /** À droite : le chiffre à retenir. */
  note: string;
  /** Sur la ligne même, quand rien ne s'y dessine : pourquoi. */
  remark: string | null;
  /** L'essai raconté en une phrase, montré quand on le pointe. */
  story: string;
}
