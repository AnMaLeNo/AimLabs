/** Une part entre zéro et un. Verte seulement si elle mesure du temps passé sur la cible. */
export function Meter({ share, onTarget = false }: { share: number; onTarget?: boolean }) {
  return (
    <div aria-hidden="true" className="h-2 bg-press">
      <div className={onTarget ? "h-full bg-reticle" : "h-full bg-horizon"} style={{ width: `${Math.min(1, Math.max(0, share)) * 100}%` }} />
    </div>
  );
}
