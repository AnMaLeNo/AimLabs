import { useState } from "react";

import { useBenchRunning, useLive, useSection, useStartBot, useStopBot } from "../../api/hooks";
import { useKeyName } from "../../api/keyboard";
import { armed as armedSection, sections } from "../../api/sections";
import type { BotProgram } from "../../api/types";
import { list, plural } from "../../domain/format";
import { faultIn } from "../../domain/log";
import { Button } from "../../ui/Button";
import { cx } from "../../ui/classes";
import { CopyText } from "../../ui/CopyText";
import { Kbd } from "../../ui/Kbd";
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
      {tab === "journal" && <Journal />}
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
      {active?.state.kind === "failed" && <Reason />}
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
  const rate = useLive(({ snapshot }) => rateText(snapshot?.bot?.framesPerSecond ?? 0));
  if (details)
    return (
      <p className="tabular text-sm text-ink-2">
        {details}, {rate}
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

/** Une cadence qui saute ne se lit pas : au pas de cinq. Celle d'un bot lent se compte, elle. */
function rateText(rate: number): string {
  return `${rate < 20 ? plural(rate, "image", "images", rate < 10 ? 1 : 0) : plural(Math.round(rate / 5) * 5, "image")}/s`;
}

/** Pourquoi il est tombé, quel que soit l'onglet ouvert. Le journal dit le reste. */
function Reason() {
  const fault = faultIn(useLive((state) => state.log));
  if (!fault) return null;
  return (
    <Notice error className="mt-2">
      <p className="line-clamp-4 font-[560] wrap-anywhere">{fault.message}</p>
      {fault.place && <p className="font-mono text-xs break-all text-ink-2">{fault.place}</p>}
    </Notice>
  );
}

function Arming() {
  const { value: armed, set, refusal } = useSection(armedSection);
  const { value: controls } = useSection(sections.controls);
  const taken = useBenchRunning();
  const playing = useLive(({ snapshot }) => snapshot?.playing ?? false);
  const nameOf = useKeyName();
  const key = controls?.bindings.assistToggle?.[0];
  const label = taken ? "Armé le temps de l’épreuve" : !armed ? "Désarmé : le jeu ignore ce qu’il décide" : playing ? "Armé : il joue" : "Armé : il joue, même en pause";
  return (
    <div className="mt-3">
      <Switch live disabled={taken} label={label} checked={armed ?? false} onChange={set} aside={key && <Kbd className="text-ink-2">{nameOf(key)}</Kbd>} />
      {refusal && <Notice error className="mt-1.5">{refusal}</Notice>}
      {/* Désarmé, il parle aussi dans le vide, et c'est normal : seul ce que les règles arrêtent mérite d'être dit. */}
      {armed && <Forbidden />}
    </div>
  );
}

/** Ce qu'il tente et que les règles lui interdisent. */
function Forbidden() {
  const { value: rules } = useSection(sections.rules);
  const forbidden = rules ? [!rules.look && "tourner la vue", !rules.fire && "tirer"].filter((what) => what !== false) : [];
  const total = useLive(({ snapshot }) => snapshot?.bot?.refused ?? 0);
  // Le jeu compte tous les refus depuis que le bot est là : ceux d'avant ces règles, ou d'un autre bot, ne leur doivent rien.
  const cause = forbidden.join();
  const [since, setSince] = useState({ cause, total });
  if (since.cause !== cause || total < since.total) setSince({ cause, total });
  if (forbidden.length === 0 || total <= since.total) return null;
  return (
    <Notice className="mt-1.5">
      Il n’a pas le droit de {list(forbidden)} : {plural(total - since.total, "commande")} sans effet.
    </Notice>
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
      <h3 className="text-base">Écrire le tien</h3>
      <p className="text-ink-2">
        Cette commande copie l’exemple dans <code className="font-mono text-xs text-ink">bots/mon-bot</code>. Il apparaît aussitôt dans cette liste : change son code, puis lance-le d’ici.
      </p>
      <CopyText name="la commande" text="cargo run --release -- new-bot mon-bot" />
      <p className="text-ink-2">Lancé dans un terminal de cette machine, un bot se connecte au jeu tout seul.</p>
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
