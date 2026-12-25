import { useState } from "react";

import { useDeleteModel, useLive } from "../../api/hooks";
import type { ModelInfo } from "../../api/types";
import { fixed, plain, when } from "../../domain/format";
import { toggled } from "../../domain/stats";
import { ConfirmButton } from "../../ui/Button";
import { cx } from "../../ui/classes";
import { Drawing } from "../../ui/Drawing";
import { Empty, Notice } from "../../ui/Notice";
import { RUN_COLORS } from "../results/colors";
import { Accuracy, type ShownModel } from "./Accuracy";
import { TrainingForm, TrainingLive } from "./Training";

/** Au-delà de trois, des courbes qui se croisent ne se suivent plus. */
const MOST_SHOWN = 3;

/** Le réseau de neurones qui trouve les cibles pour les bots : ce que valent ses modèles, et en apprendre un autre. */
export function DetectorPage() {
  const overview = useLive((state) => state.detector);
  const [chosen, setChosen] = useState<string[] | null>(null);
  if (!overview) return null;
  const { models, training, obstacle } = overview;
  const failed = training?.state.kind === "failed";
  const measured = models.filter(({ evaluation }) => evaluation.length > 0);
  // Sans choix : le plus récent, contre celui livré avec le jeu.
  const usual = [...new Set([measured.toSorted((a, b) => b.createdAt - a.createdAt)[0]?.id, measured.find(({ builtin }) => builtin)?.id])].filter((id) => id !== undefined);
  const shown = (chosen ?? usual).filter((id) => measured.some((model) => model.id === id));
  const colorOf = (id: string) => RUN_COLORS[shown.indexOf(id)] ?? "var(--color-ink-3)";

  const compared: ShownModel[] = shown.flatMap((id) => {
    const model = measured.find((candidate) => candidate.id === id);
    return model ? [{ id, color: colorOf(id), evaluation: model.evaluation }] : [];
  });
  if (training && training.evaluation.length > 0) compared.push({ id: `${training.request.name} (${failed ? "arrêté" : "en cours"})`, color: "var(--color-ink)", evaluation: training.evaluation });

  return (
    <div className="grid gap-px bg-line lg:min-h-full lg:grid-cols-[20rem_minmax(0,1fr)]">
      <div className="bg-panel max-lg:order-2">
        <Models models={models} shown={shown} colorOf={colorOf} onToggle={(id) => setChosen(toggled(shown, id))} />
        <section aria-labelledby="new-model" className="border-t border-line p-4">
          <h2 id="new-model" className="mb-2 text-lg">
            Entraîner un modèle
          </h2>
          {training && !failed ? (
            <p className="text-sm text-ink-2">Un seul entraînement à la fois : celui de {training.request.name} est en cours.</p>
          ) : obstacle ? (
            <Notice>{obstacle}</Notice>
          ) : (
            <TrainingForm models={models} fallen={failed ? training.request : null} />
          )}
        </section>
      </div>
      <div className="min-w-0 space-y-6 bg-page p-5 max-sm:px-4">
        <h1 className="sr-only">Détecteur</h1>
        {training && <TrainingLive training={training} />}
        <section aria-labelledby="accuracy">
          <h2 id="accuracy" className="text-lg">
            La justesse selon la distance
          </h2>
          <p className="mb-2 max-w-[52rem] text-sm text-ink-2">Mesurée sur des images qu’aucun modèle n’a vues en apprenant. Les bots prennent une décision à chaque image : ce que le modèle rate, ils le ratent.</p>
          {compared.length > 0 ? (
            <>
              {compared.length > 1 && (
                <ul className="mb-4 flex flex-wrap gap-x-5 gap-y-1 text-sm">
                  {compared.map(({ id, color }) => (
                    <li key={id} className="flex items-center gap-2">
                      <Drawing width={22} height={10} aria-hidden="true">
                        <path d="M0 5h22" stroke={color} strokeWidth="2" />
                        <circle cx="11" cy="5" r="4" fill={color} />
                      </Drawing>
                      {id}
                    </li>
                  ))}
                </ul>
              )}
              <Accuracy models={compared} />
            </>
          ) : (
            <Empty title="Rien à montrer">
              <p>{measured.length === 0 ? "Aucun modèle n’a été mesuré pour l’instant. Entraînes-en un : sa justesse s’affichera ici." : "Coche un modèle dans la liste pour voir ce qu’il vaut."}</p>
            </Empty>
          )}
        </section>
      </div>
    </div>
  );
}

function Models({ models, shown, colorOf, onToggle }: { models: readonly ModelInfo[]; shown: readonly string[]; colorOf(id: string): string; onToggle(id: string): void }) {
  const remove = useDeleteModel();
  return (
    <section aria-labelledby="models" className="p-4">
      <h2 id="models" className="mb-2 text-lg">
        Modèles
      </h2>
      <ul className="border-t border-line">
        {models.map(({ id, createdAt, builtin, parameters, steps, evaluation }) => {
          const on = shown.includes(id);
          const unmeasured = evaluation.length === 0;
          return (
            <li key={id} className="flex items-start gap-2.5 border-b border-line py-2">
              <label className="flex min-w-0 flex-1 cursor-pointer items-start gap-2.5">
                <input type="checkbox" checked={on} disabled={unmeasured || (!on && shown.length >= MOST_SHOWN)} onChange={() => onToggle(id)} aria-label={`Montrer ${id}`} className="mt-[0.2rem] size-[1.05rem] accent-focus" />
                <span className="min-w-0">
                  <span className="flex items-center gap-2">
                    <span className="truncate font-[580]">{id}</span>
                    {on && <span aria-hidden="true" className="size-2.5 shrink-0 rounded-full" style={{ backgroundColor: colorOf(id) }} />}
                  </span>
                  <span className={cx("tabular block text-xs text-ink-2")}>
                    {builtin ? "Livré avec le jeu" : when(createdAt)}, {fixed(parameters, 1)} M de paramètres, {plain(steps, 0)} pas
                    {unmeasured && ". Sa justesse n’a pas été mesurée."}
                  </span>
                </span>
              </label>
              {!builtin && (
                <ConfirmButton look="quiet" small icon="trash" confirm="Supprimer ?" aria-label={`Supprimer ${id}`} onConfirm={() => remove.mutate(id)}>
                  <span className="sr-only">Supprimer</span>
                </ConfirmButton>
              )}
            </li>
          );
        })}
      </ul>
      {remove.error && <Notice error className="mt-2">{remove.error.message}</Notice>}
    </section>
  );
}
