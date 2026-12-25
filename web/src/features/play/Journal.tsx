import { useLive } from "../../api/hooks";
import { faultIn } from "../../domain/log";
import { LogView } from "../../ui/LogView";

/** Ce que le bot et son compilateur écrivent. S'il est tombé, le journal s'ouvre sur son erreur. */
export function Journal() {
  const lines = useLive((state) => state.log);
  const failed = useLive(({ programs }) => programs?.some(({ state }) => state.kind === "failed") ?? false);
  return (
    <LogView label="Journal du bot" lines={lines} fault={failed ? (faultIn(lines)?.index ?? null) : null} className="min-h-[12rem] flex-1">
      Rien n’est écrit pour l’instant. Ce que ton bot affiche arrivera ici.
    </LogView>
  );
}
