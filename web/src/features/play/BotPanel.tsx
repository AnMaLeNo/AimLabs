import { useState } from "react";

import { useBenchRunning, useLive, useSection, useStartBot, useStopBot } from "../../api/hooks";
import { armed as armedSection, sections } from "../../api/sections";
import type { BotProgram } from "../../api/types";
import { fixed, list, plural } from "../../domain/format";
import { keyName } from "../../domain/keys";
import { Button } from "../../ui/Button";
import { cx } from "../../ui/classes";
import { CopyText } from "../../ui/CopyText";
import { Kbd } from "../../ui/Kbd";
import { useLayout } from "../../ui/layout";
import { Notice } from "../../ui/Notice";
import { type Option, Segmented } from "../../ui/Segmented";
import { Switch } from "../../ui/Switch";
import { Journal } from "./Journal";
import { Params } from "./Params";

type Tab = "params" | "journal" | "programs";

/** Le bot : lequel tourne, ce qu'on y règle, ce qu'il écrit. */
export function BotPanel() {
  const connected = useLive(({ snapshot }) => snapshot?.bot != null);
  const active = useLive(({ programs }) => programs?.find(({ state }) => state.kind !== "stopped") ?? null);
  const situation = active?.state.kind === "failed" || active?.state.kind === "building" ? active.state.kind : connected ? "connected" : active ? "running" : "none";

  // L'onglet suit ce qui arrive au bot (il se compile, il tombe, il se connecte), jusqu'à ce qu'on en choisisse un.
  const [chosen, setChosen] = useState<{ tab: Tab; during: string } | null>(null);
  const expected: Tab = situation === "connected" ? "params" : situation === "none" ? "programs" : "journal";
  const tab = chosen?.during === situation ? chosen.tab : expected;

  const tabs: Option<Tab>[] = [
    { value: "params", label: "Paramètres" },
    { value: "journal", label: "Journal" },
    { value: "programs", label: "Bots" },
  ];
  return (
    // Sur un téléphone, il passe devant l'image tant qu'il n'y a pas d'image à voir.
    <section aria-label="Bot" className={cx("flex min-h-0 min-w-0 flex-col bg-panel max-lg:min-h-[30rem]", connected && "max-md:order-3")}>
      <div className="space-y-3 p-3">
        <Identity active={active} />
        <Segmented label="Ce que montre ce panneau" value={tab} options={connected ? tabs : tabs.slice(1)} onChange={(next) => setChosen({ tab: next, during: situation })} fill />
      </div>
      {tab === "params" && <Params />}
      {tab === "journal" && <Journal failed={situation === "failed"} />}
      {tab === "programs" && <Programs />}
    </section>
  );
}

/** Qui joue en ce moment, et l'armer. */
function Identity({ active }: { active: BotProgram | null }) {
  const name = useLive(({ snapshot }) => snapshot?.bot?.name ?? null);
  const stop = useStopBot();
  const start = useStartBot();
  const error = start.error ?? stop.error;
  return (
    <div>
      <div className="flex items-start justify-between gap-3">
        <div className="min-w-0">
          <h2 className="truncate text-xl font-[660] [font-stretch:84%]">{name ?? active?.name ?? "Aucun bot"}</h2>
          <Status active={active} />
        </div>
        {active && (
          <div className="flex gap-1.5">
            <Button small icon="restart" onClick={() => start.mutate(active.id)}>
              Relancer
            </Button>
            {active.state.kind !== "failed" && (
              <Button small icon="stop" onClick={() => stop.mutate()}>
                Arrêter
              </Button>
            )}
          </div>
        )}
      </div>
      {error && <Notice error className="mt-2">{error.message}</Notice>}
      {name && <Arming />}
    </div>
  );
}

function Status({ active }: { active: BotProgram | null }) {
  const details = useLive(({ snapshot }) => {
    const bot = snapshot?.bot;
    return bot ? `Version ${bot.version}, sur ${bot.host}${bot.remote ? " (autre machine)" : ""}` : null;
  });
  const rate = useLive(({ snapshot }) => Math.round((snapshot?.bot?.framesPerSecond ?? 0) / 5) * 5);
  if (details)
    return (
      <p className="tabular text-sm text-ink-2">
        {details}, {fixed(rate, 0)} images/s
      </p>
    );
  switch (active?.state.kind) {
    case "building":
      return <p className="text-sm text-ink-2">Il se compile…</p>;
    case "running":
      return <p className="text-sm text-ink-2">Il tourne, mais ne s’est pas encore connecté au jeu.</p>;
    case "failed":
      return <p className="text-sm text-kill-ink">Arrêté sur une erreur{active.state.code === null ? "" : ` (code ${active.state.code})`}.</p>;
    default:
      return <p className="text-sm text-ink-2">Choisis-en un, ou lance le tien.</p>;
  }
}

function Arming() {
  const { value: armed, set, refusal } = useSection(armedSection);
  const { value: controls } = useSection(sections.controls);
  const taken = useBenchRunning();
  const refused = useLive(({ snapshot }) => snapshot?.bot?.refused ?? 0);
  const { value: rules } = useSection(sections.rules);
  const layout = useLayout();
  const key = controls?.bindings.assistToggle?.[0];
  // Désarmé, il parle aussi dans le vide, et c'est normal : seul ce que les règles arrêtent mérite d'être dit.
  const forbidden = rules ? [!rules.look && "tourner la vue", !rules.fire && "tirer"].filter((what) => what !== false) : [];
  return (
    <div className="mt-3">
      <Switch live disabled={taken} label={taken ? "Armé le temps de l’épreuve" : armed ? "Armé : il joue" : "Désarmé : le jeu ignore ce qu’il décide"} checked={armed ?? false} onChange={set} aside={key && <Kbd className="text-ink-2">{keyName(key, layout)}</Kbd>} />
      {refusal && <Notice error className="mt-1.5">{refusal}</Notice>}
      {armed && refused > 0 && forbidden.length > 0 && (
        <Notice className="mt-1.5">
          Il n’a pas le droit de {list(forbidden)}. {plural(refused, "commande")} sans effet depuis qu’il est connecté.
        </Notice>
      )}
    </div>
  );
}

function Programs() {
  const programs = useLive((state) => state.programs);
  const start = useStartBot();
  return (
    <div className="min-h-0 flex-1 space-y-4 overflow-y-auto px-3 pb-3">
      {programs && programs.length > 0 && (
        <ul className="divide-y divide-line">
          {programs.map(({ id, name, description, state }) => (
            <li key={id} className="flex items-center gap-3 py-2 first:pt-0">
              <div className="min-w-0 flex-1">
                <p className="font-[560]">{name}</p>
                <p className="text-sm text-ink-3">{description}</p>
              </div>
              {state.kind === "stopped" || state.kind === "failed" ? (
                <Button small icon="play" aria-label={`Lancer ${name}`} disabled={start.isPending} onClick={() => start.mutate(id)} className="[&_svg]:text-tracer">
                  Lancer
                </Button>
              ) : (
                <span className="text-sm text-ink-2">{state.kind === "building" ? "se compile" : "tourne"}</span>
              )}
            </li>
          ))}
        </ul>
      )}
      {start.error && <Notice error>{start.error.message}</Notice>}
      <YourOwn alone={programs?.length === 0} />
    </div>
  );
}

/** Comment brancher son propre programme, d'ici ou d'une autre machine. */
function YourOwn({ alone }: { alone: boolean }) {
  const { value: network, set, refusal } = useSection(sections.network);
  const addresses = useLive(({ snapshot }) => snapshot?.botAddresses ?? null);
  return (
    <div className={cx("space-y-2.5 text-sm", !alone && "border-t border-line pt-3")}>
      <h3 className="text-base">Lancer le tien</h3>
      <p className="text-ink-2">
        Un dossier dans <code className="font-mono text-xs text-ink">bots/</code> avec un <code className="font-mono text-xs text-ink">bot.toml</code> apparaît dans cette liste. Lancé dans un terminal de cette machine, il se connecte au jeu tout seul.
      </p>
      <CopyText name="la commande" text="cargo run --release -p mon-bot" />
      {addresses && addresses.length > 0 ? (
        <>
          <p className="text-ink-2">D’une autre machine du réseau, dis-lui où est le jeu :</p>
          {addresses.map((address) => (
            <CopyText key={address} name="l’adresse du jeu" text={`--game ${address}`} />
          ))}
        </>
      ) : (
        network && (
          <>
            <p className="text-ink-2">D’une autre machine, il faut d’abord l’y autoriser.</p>
            <Button small onClick={() => set({ ...network, remoteBots: true })}>
              Accepter les bots du réseau
            </Button>
          </>
        )
      )}
      {refusal && <Notice error>{refusal}</Notice>}
    </div>
  );
}
