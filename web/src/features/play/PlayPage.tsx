import { Link } from "react-router";

import { useLive, useRuns } from "../../api/hooks";
import { buttonClass } from "../../ui/Button";
import { CopyText } from "../../ui/CopyText";
import { Empty } from "../../ui/Notice";
import { RunList } from "../results/RunList";
import { BotPanel } from "./BotPanel";
import { Decision } from "./Decision";
import { TerrainPanel } from "./TerrainPanel";
import { VisionPanel } from "./VisionPanel";

/**
 * Le poste de pilotage, dans l'ordre où passe l'information : le terrain, l'image qu'en reçoit le bot, le bot, et en
 * bas le temps que tout cela prend.
 */
export function PlayPage() {
  const ready = useLive((state) => state.ready);
  const game = useLive(({ snapshot }) => snapshot !== null);
  if (!ready) return null;
  if (!game) return <NoGame />;
  return (
    <div className="flex min-h-full flex-col gap-px bg-line lg:h-full">
      <h1 className="sr-only">Partie</h1>
      <div className="grid min-h-0 flex-1 gap-px max-md:contents lg:grid-cols-[minmax(0,1.12fr)_minmax(384px,0.9fr)_minmax(0,1fr)] md:max-lg:grid-cols-2">
        <TerrainPanel />
        <VisionPanel />
        <BotPanel />
      </div>
      <Decision />
    </div>
  );
}

function NoGame() {
  const { data: runs } = useRuns();
  return (
    <div className="space-y-9 p-6 max-sm:p-4">
      <h1 className="sr-only">Partie</h1>
      <Empty title="Aucun jeu ouvert">
        <p>Lance AimLabs depuis son dossier : le terrain, l’image du bot et ses réglages apparaîtront ici d’eux-mêmes. En attendant, tout ce qui a été gardé reste lisible.</p>
        <CopyText name="la commande" text="cargo run --release" />
      </Empty>
      {runs && runs.length > 0 && (
        <section aria-labelledby="latest">
          <div className="mb-1 flex items-baseline justify-between gap-4">
            <h2 id="latest" className="text-lg">
              Les derniers résultats
            </h2>
            <Link className={buttonClass("quiet", true)} to="/resultats">
              Voir le classement
            </Link>
          </div>
          <RunList runs={runs.slice(0, 8)} />
        </section>
      )}
    </div>
  );
}
