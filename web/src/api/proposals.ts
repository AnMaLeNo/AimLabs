/**
 * CE QUE L'INTERFACE ATTEND ET QUE L'API NE DIT PAS ENCORE.
 *
 * Tout ce qui n'est pas dans `types.ts` est ici, et nulle part ailleurs. Chaque champ est facultatif : sans lui, ce
 * qu'il permet de montrer n'apparaît pas. Quand Rust le donne, `types.ts` le porte et la ligne d'ici s'efface.
 */
import type { GameSnapshot, RunSummary } from "./types";

export interface ProposedSnapshot {
  /** `GameSnapshot.vertical_fov: f32`. Champ de vision vertical, en degrés : dessine sur le plan ce que voit le bot. */
  verticalFov?: number;
}

export interface ProposedRunSummary {
  /** `RunSummary.seconds: f32`, déjà dans `Run`. La vraie durée d'une épreuve déjà passée, plutôt qu'une estimation. */
  seconds?: number;
}

/**
 * `GET /?code=<code>` : le labo reconnaît le code affiché par le jeu, laisse un témoin au navigateur et le ramène à `/`.
 * C'est la forme supposée des adresses de `LabInfo.remote_urls`. Sans témoin, l'API répond 401 et un `Refusal`.
 */
export function accessUrl(code: string): string {
  return `/?code=${encodeURIComponent(code)}`;
}

export function verticalFov(snapshot: GameSnapshot): number | null {
  return (snapshot as ProposedSnapshot).verticalFov ?? null;
}

export function secondsOf(run: RunSummary): number | null {
  return (run as ProposedRunSummary).seconds ?? null;
}
