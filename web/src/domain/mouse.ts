/** Rotation de la vue par point de souris quand la sensibilité vaut 1 (`DEGREES_PER_COUNT` dans `core`). */
const DEGREES_PER_COUNT = 0.07;
const CM_PER_INCH = 2.54;

/** De combien il faut pousser la souris, en centimètres, pour faire un tour complet. */
export function cmPerTurn(sensitivity: number, dpi: number): number {
  return (360 / (DEGREES_PER_COUNT * sensitivity) / dpi) * CM_PER_INCH;
}

/** La sensibilité qui donne ce nombre de centimètres pour un tour. */
export function sensitivityFor(cm: number, dpi: number): number {
  return (360 * CM_PER_INCH) / (DEGREES_PER_COUNT * dpi * cm);
}
