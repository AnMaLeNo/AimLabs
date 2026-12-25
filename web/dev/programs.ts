import type { BotProgram, LogLine, ParamSpec, ParamValue } from "../src/api/types.ts";

export interface FakeProgram {
  program: BotProgram;
  params: ParamSpec[];
  region: number;
  think: number;
  /** Il ne se compile pas. */
  broken?: boolean;
}

const slider = (id: string, label: string, help: string, min: number, max: number, step: number, unit: string, value: number): ParamSpec => ({
  id,
  label,
  help,
  kind: { type: "slider", min, max, step, unit },
  default: value,
  key: null,
});

const toggle = (id: string, label: string, help: string, value: boolean, key: string | null = null): ParamSpec => ({ id, label, help, kind: { type: "toggle" }, default: value, key });

const choice = (id: string, label: string, help: string, options: [string, string][], key: string | null = null): ParamSpec => ({
  id,
  label,
  help,
  kind: { type: "choice", options: options.map(([value, label]) => ({ value, label })) },
  default: options[0]?.[0] ?? "",
  key,
});

const program = (id: string, name: string, description: string): BotProgram => ({ id, name, description, state: { kind: "stopped" } });

export const PROGRAMS: FakeProgram[] = [
  {
    program: program("tireur", "Tireur", "Tire quand la cible passe sous le réticule. Ne touche jamais à la vue."),
    region: 384,
    think: 1.7,
    params: [
      choice("zone", "Zone visée", "Ce qui doit être sous le réticule pour que la balle parte.", [["body", "Corps"], ["head", "Tête"]], "KeyH"),
      toggle("anticipate", "Anticiper", "Tire là où la cible sera quand la balle partira.", true, "KeyV"),
      slider("confidence", "Confiance minimale", "En dessous, il ignore ce qu’il a vu.", 0, 1, 0.05, "", 0.5),
      slider("margin", "Largeur utile du corps", "La part du corps, autour de son axe, où il accepte de tirer.", 0.2, 1, 0.05, "", 0.6),
      slider("settle", "Attente avant de tirer", "Le temps que la cible doit rester sous le réticule.", 0, 200, 5, "ms", 0),
      toggle("single", "Une balle à la fois", "Attend que la cible ressorte avant de tirer à nouveau.", true),
      choice("model", "Modèle", "Le petit va plus vite, le grand voit plus loin.", [["n", "Petit"], ["s", "Moyen"], ["m", "Grand"]]),
      toggle("draw", "Dessiner ce qu’il voit", "Les cadres montrés ici et par-dessus la partie.", true),
    ],
  },
  {
    program: program("viseur", "Viseur", "Amène le réticule sur la tête la plus proche, puis la suit."),
    region: 640,
    think: 4.1,
    params: [
      slider("smoothing", "Douceur", "À zéro, la vue saute sur la cible ; à un, elle la rejoint lentement.", 0, 1, 0.05, "", 0.35),
      choice("zone", "Où viser", "", [["head", "Tête"], ["chest", "Poitrine"]], "KeyH"),
      toggle("lead", "Devancer la cible", "Vise là où elle sera, d’après sa vitesse.", true),
    ],
  },
  {
    // Le vrai, réglages compris : « Tirer » est éteint d'origine.
    program: program("debutant", "Débutant", "Trouve les têtes sans réseau de neurones : ce qui dépasse de l’horizon et n’est pas lisse. L’exemple à lire pour écrire le sien."),
    region: 384,
    think: 0.1,
    params: [
      toggle("aim", "Viser", "Amène le réticule sur la tête la plus proche.", true, "KeyB"),
      toggle("fire", "Tirer", "Tire quand une tête est sous le réticule.", false, "KeyV"),
      slider("contrast", "Contraste", "Écart entre deux pixels voisins qui n’est plus du décor.", 4, 60, 1, "", 20),
    ],
  },
  { program: program("couleur", "Couleur", "Cherche les pixels de peau. L’exemple le plus court à lire."), region: 480, think: 9.8, params: [slider("hue", "Teinte cherchée", "En degrés sur le cercle des couleurs.", 0, 60, 1, "°", 24)] },
  { program: program("brouillon", "Brouillon", "Mon essai en cours."), region: 384, think: 2, params: [], broken: true },
];

/** Un réglage et sa valeur, en clair, comme les écrit le jeu (`ParamSpec::told`). */
export function told({ label, kind }: ParamSpec, value: ParamValue): string {
  const number = (text: number) => String(text).replace(".", ",");
  if (typeof value === "boolean") return `${label} : ${value ? "oui" : "non"}`;
  if (typeof value === "number") return `${label} : ${number(value)}${kind.type === "slider" && kind.unit ? `\u00a0${kind.unit}` : ""}`;
  return `${label} : ${(kind.type === "choice" && kind.options.find((option) => option.value === value)?.label) || value}`;
}

export function defaults(params: readonly ParamSpec[]): Record<string, ParamValue> {
  return Object.fromEntries(params.map((param) => [param.id, param.default]));
}

export const fromLab = (text: string): LogLine => ({ from: "lab", text });
const error = (text: string): LogLine => ({ from: "error", text });
const output = (text: string): LogLine => ({ from: "output", text });

/** Le labo compile d'abord, à part, puis lance. */
export function launchLines(step: "build" | "run", id: string): LogLine[] {
  return [fromLab(`$ cargo ${step} --release ${step === "run" ? "--quiet " : ""}-p ${id}`)];
}

export function buildLines(id: string, broken: boolean): LogLine[] {
  const compiling = [error("   Compiling aimlabs-bridge v0.1.0 (/home/antoine/aimlabs/crates/bridge)"), error(`   Compiling ${id} v0.3.0 (/home/antoine/aimlabs/bots/${id})`)];
  if (!broken) return [...compiling, error("    Finished `release` profile [optimized + debuginfo] target(s) in 2.41s")];
  return [
    ...compiling,
    error("error[E0425]: cannot find value `conf` in this scope"),
    error("  --> bots/brouillon/src/main.rs:41:32"),
    error("   |"),
    error("41 |         let sure = detection.score > conf;"),
    error("   |                                      ^^^^ help: a local variable with a similar name exists: `config`"),
    error(""),
    error("error[E0308]: mismatched types"),
    error("  --> bots/brouillon/src/main.rs:58:27"),
    error("   |"),
    error("58 |             game.fire_at(frame.id, lead)?;"),
    error("   |                  -------           ^^^^ expected `u32`, found `f32`"),
    error("   |                  |"),
    error("   |                  arguments to this method are incorrect"),
    error(""),
    error("Some errors have detailed explanations: E0308, E0425."),
    error("For more information about an error, try `rustc --explain E0308`."),
    error("error: could not compile `brouillon` (bin \"brouillon\") due to 2 previous errors"),
  ];
}

/** Ce qu'écrit l'entraînement : il se compile, il se prépare, il apprend. */
export const TRAINING_LINES = {
  build: [error("   Compiling cubecl-cuda v0.7.0"), error("   Compiling burn-cuda v0.19.1"), error("   Compiling burn-fusion v0.19.1"), error("   Compiling aimlabs-training v0.1.0 (/home/antoine/aimlabs/crates/training)")],
  prepare: [output("29 personnages, 22 armes et 41 décors chargés"), output("compile les calculs pour cette carte, une seule fois : quelques minutes")],
  failed: "L'entraînement s'est arrêté (code 101).\nthread 'main' panicked at crates/detector/src/train/trainer.rs:214:22:\nCUDA out of memory: 1.21 GiB demandés, 0.83 GiB libres",
};

/** Un programme qui panique, et ce que le labo en dit. */
export function crashLines(id: string, name: string): LogLine[] {
  return [
    error(`thread 'main' (48213) panicked at bots/${id}/src/main.rs:58:21:`),
    error("index out of bounds: the len is 230400 but the index is 230401"),
    error("note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace"),
    fromLab(`${name} s'est arrêté tout seul (code 101).`),
  ];
}

export function connectedLines(region: number): LogLine[] {
  return [
    output("modèle base-384 chargé en 312 ms (CUDA)"),
    output(`relié au jeu 127.0.0.1:7777, protocole 1`),
    output(`je regarde un carré de ${region} px au milieu de l’écran`),
  ];
}
