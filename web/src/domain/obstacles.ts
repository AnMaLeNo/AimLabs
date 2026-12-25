import type { BenchConfig, BenchResult, BotSnapshot, ParamSpec, ParamValue, Rules, Run } from "../api/types";
import { HEIGHT_NAMES } from "./bench";
import { list } from "./format";

// Ce qui gâche une épreuve : dit avant de la lancer, quand on peut, et sinon par son résultat.

const SWITCHES = { fire: /^tirer?$/i, aim: /^viser?$/i };

/**
 * L'interrupteur par lequel un bot se laisse tirer, ou viser, s'il est éteint. Rien n'oblige un bot à en avoir un : ceux
 * du dépôt, et leurs copies, les nomment ainsi.
 */
export function switchedOff(what: keyof typeof SWITCHES, { params, values }: { params: readonly ParamSpec[]; values: Record<string, ParamValue> }): ParamSpec | null {
  const found = params.find(({ id, label, kind }) => kind.type === "toggle" && (id === what || SWITCHES[what].test(label)));
  return found && (values[found.id] ?? found.default) === false ? found : null;
}

/** Faut-il tirer pour réussir cette épreuve ? Une traversée qui juge la vue seule s'en passe, un suivi aussi. */
export function asksToFire(bench: BenchConfig): boolean {
  return bench.kind === "crossing" ? bench.success !== "seen" : bench.kind === "situations" || bench.acquisitions > 0;
}

// ------------------------------------------------------------------------------------------------ avant de la lancer

export interface Objection {
  text: string;
  /** Ce qui la lève (des règles à changer, ou un réglage du bot à allumer), et comment le dire sur un bouton. */
  fix: { label: string } & ({ rules: Partial<Rules> } | { param: string });
  /** Le jeu refuserait de la lancer. */
  blocking: boolean;
}

/** Ce qui gâcherait l'épreuve, dit avant de la lancer plutôt qu'après trois minutes. Rien de tout cela ne lie une personne. */
export function objections(bench: BenchConfig, rules: Rules, player: "bot" | "human", bot: Pick<BotSnapshot, "params" | "values"> | null): Objection[] {
  if (player === "human") return [];
  const fire = bot && asksToFire(bench) && switchedOff("fire", bot);
  const aim = bot && bench.kind === "aim" && switchedOff("aim", bot);
  return [
    !rules.fire && (asksToFire(bench) || bench.kind === "aim") && { text: "Le bot n’a pas le droit de tirer, et cette épreuve le lui demande.", fix: { rules: { fire: true }, label: "L’autoriser à tirer" }, blocking: true },
    !rules.look && bench.kind === "aim" && { text: "Le bot n’a pas le droit de tourner la vue, et cette épreuve le lui demande.", fix: { rules: { look: true }, label: "L’autoriser à viser" }, blocking: true },
    fire && { text: `Son réglage « ${fire.label} » est éteint : il ne tirera pas une seule balle.`, fix: { param: fire.id, label: `Allumer « ${fire.label} »` }, blocking: false },
    aim && { text: `Son réglage « ${aim.label} » est éteint : il ne rejoindra aucune cible.`, fix: { param: aim.id, label: `Allumer « ${aim.label} »` }, blocking: false },
    rules.truth && { text: "Le jeu dit au bot où sont les cibles. Le résultat servira à le mettre au point, il n’entrera pas au classement.", fix: { rules: { truth: false }, label: "Ne plus le lui dire" }, blocking: false },
    rules.vision !== "native" && { text: "Son image est réduite : il passera l’épreuve avec ce handicap.", fix: { rules: { vision: "native" as const }, label: "Lui rendre l’image intacte" }, blocking: false },
  ].filter((objection) => !!objection);
}

// ------------------------------------------------------------------------------------------------ après coup

/** Combien de balles sont parties dans chaque essai où il fallait tirer. */
function shotsIn(result: BenchResult): number[] {
  switch (result.kind) {
    case "crossing":
      return result.series.flatMap(({ passes }) => passes.map(({ shots }) => shots.length));
    case "situations":
      return result.trials.map(({ shots }) => shots);
    case "aim":
      return result.acquisitions.map(({ shots }) => shots);
  }
}

/** Un bot qui devait tirer et n'a pas tiré une seule balle : ce qu'on peut en dire. `null` : il a tiré, ou n'avait pas à le faire. */
export function silence({ bench, result, player }: Pick<Run, "bench" | "result" | "player">): string | null {
  const shots = shotsIn(result);
  if (player.kind !== "bot" || !asksToFire(bench) || shots.length === 0 || shots.some((count) => count > 0)) return null;
  const fire = switchedOff("fire", player);
  if (fire) return `Il n’a pas tiré une seule balle : son réglage « ${fire.label} » était éteint. Allume-le, puis repasse l’épreuve.`;
  const aim = bench.kind === "aim" && switchedOff("aim", player);
  if (aim) return `Il n’a pas tiré une seule balle : son réglage « ${aim.label} » était éteint, et personne d’autre n’amène le réticule sur la cible.`;
  const where =
    bench.kind === "situations"
      ? "La main simulée visait la poitrine"
      : bench.kind === "crossing" && !bench.heights.includes("head")
        ? `Le réticule passait à hauteur de ${list(bench.heights.map((height) => HEIGHT_NAMES[height]))}`
        : null;
  return `Il n’a pas tiré une seule balle.${where ? ` ${where} : un bot qui ne cherche que les têtes n’y tire pas.` : ""}`;
}
