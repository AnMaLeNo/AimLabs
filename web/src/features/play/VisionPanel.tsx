import { useRef } from "react";

import { useBenchRunning, useLive, useSection } from "../../api/hooks";
import { sections } from "../../api/sections";
import type { VisionLimit } from "../../api/types";
import { cx } from "../../ui/classes";
import { Frozen } from "../../ui/Frozen";
import { Icon } from "../../ui/icons";
import { Notice } from "../../ui/Notice";
import { type Option, Segmented } from "../../ui/Segmented";
import { Switch } from "../../ui/Switch";
import { useAwake } from "../../ui/useAwake";
import { useVision } from "./useVision";

/** Ce que voit le bot, avec ce qu'il y a trouvé, puis ce que les règles lui permettent. */
export function VisionPanel() {
  const connected = useLive(({ snapshot }) => snapshot?.bot != null);
  return (
    <section aria-label="Ce que voit le bot" className={cx("flex min-h-0 min-w-0 flex-col bg-panel max-md:order-1", !connected && "md:max-lg:order-1 md:max-lg:col-span-2")}>
      <Picture />
      <div className="p-3">
        <RulesControls />
      </div>
    </section>
  );
}

function Picture() {
  const canvas = useRef<HTMLCanvasElement>(null);
  const connected = useLive(({ snapshot }) => snapshot?.bot != null);
  const name = useLive(({ snapshot }) => snapshot?.bot?.name ?? null);
  /** Vide tant qu'il n'a reçu aucune image : le jeu ne sait pas encore ce qu'il regarde. */
  const region = useLive(({ snapshot }) => (snapshot?.bot?.region[0] ? snapshot.bot.region.join(" × ") : ""));
  const image = useLive(({ snapshot }) => snapshot?.bot?.image.join(" × ") ?? "");
  const truth = useLive(({ snapshot }) => snapshot?.settings.rules.truth ?? false);
  const seeing = useVision(canvas, useAwake() && connected);
  return (
    <figure className={cx("relative flex min-h-0 flex-1 flex-col bg-page", connected ? "max-lg:min-h-[25rem]" : "max-lg:min-h-[8rem]")}>
      <div className="relative min-h-0 flex-1">
        <canvas
          ref={canvas}
          role="img"
          aria-label={`L’image que reçoit ${name ?? "le bot"} et ce qu’il y a trouvé`}
          className={`absolute inset-0 block size-full ${seeing ? "" : "invisible"}`}
        />
        {seeing && <Reticle />}
        {truth && connected && (
          <p className="absolute top-4 left-1/2 flex -translate-x-1/2 items-center gap-1.5 bg-ink px-2.5 py-1 text-sm font-[600] whitespace-nowrap text-page">
            <Icon name="warning" />
            Il sait où sont les cibles
          </p>
        )}
        {!seeing && (
          <p className="absolute inset-0 grid place-content-center px-8 text-center text-sm text-ink-2">
            {connected ? `En attente d’une image de ${name}.` : "Dès qu’un bot se connecte, son image s’affiche ici, avec ce qu’il y trouve."}
          </p>
        )}
      </div>
      <figcaption className="tabular flex min-h-[1.9rem] items-center justify-between gap-3 px-3 text-xs text-ink-2">
        {region && <span>{region === image ? `${region} px au milieu de l’écran, pixels intacts` : `${region} px au milieu de l’écran, réduits à ${image}`}</span>}
      </figcaption>
    </figure>
  );
}

/** Le milieu de l'image. Le bot ne le voit pas : le jeu ne dessine jamais le réticule dans ce qu'il lui donne. */
function Reticle() {
  return (
    <svg aria-hidden="true" viewBox="-16 -16 32 32" className="pointer-events-none absolute top-1/2 left-1/2 size-8 -translate-1/2">
      <path d="M-9 0h5M4 0h5M0 -9v5M0 4v5" stroke="var(--color-reticle)" strokeWidth="1.25" />
    </svg>
  );
}

const FINENESS: readonly Option<VisionLimit>[] = [
  { value: "native", label: "Intacte" },
  { value: "low", label: "360 lignes" },
  { value: "tiny", label: "180 lignes" },
];

function RulesControls() {
  const { value: rules, set, refusal } = useSection(sections.rules);
  const taken = useBenchRunning();
  if (!rules) return null;
  return (
    <Frozen when={taken} className="space-y-2.5">
      <div className="flex items-center justify-between gap-3">
        <span className="font-[540]">Finesse de son image</span>
        <Segmented label="Finesse de l’image donnée au bot" value={rules.vision} options={FINENESS} onChange={(vision) => set({ ...rules, vision })} />
      </div>
      <div className="grid grid-cols-2 gap-3">
        <Switch label="Peut tourner la vue" checked={rules.look} onChange={(look) => set({ ...rules, look })} />
        <Switch label="Peut tirer" checked={rules.fire} onChange={(fire) => set({ ...rules, fire })} />
      </div>
      <Switch
        label="Lui dire où sont les cibles"
        help={rules.truth ? "Pour le mettre au point seulement : ce qu’il obtient ainsi ne se compare à rien." : "Pour le mettre au point. Ses résultats ne se compareront plus aux autres."}
        checked={rules.truth}
        onChange={(truth) => set({ ...rules, truth })}
      />
      {refusal && <Notice error>{refusal}</Notice>}
    </Frozen>
  );
}
