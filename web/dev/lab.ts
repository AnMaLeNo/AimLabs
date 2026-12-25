import type {
  BenchConfig,
  BenchPlan,
  BenchPlayer,
  BehaviorReport,
  BotProgram,
  BotSnapshot,
  GameCommand,
  GameSnapshot,
  Interruption,
  LabInfo,
  LiveMessage,
  LogLine,
  ModelInfo,
  ParamValue,
  Place,
  DetectorOverview,
  Reference,
  Run,
  Settings,
  TrainingRequest,
  TrainingStatus,
} from "../src/api/types.ts";
import { DEFAULTS } from "../src/domain/bench.ts";
import { originalBindings } from "../src/domain/keys.ts";
import { VERTICAL_FOV } from "../src/domain/plan.ts";
import { type Author, AUTHORS, bot, evaluate, pastModels, pastRuns, pastSessions, record, REFERENCE_MEASURES, RULES, session, summarize, unreferencedSessions } from "./archive.ts";
import { readCatalogue } from "./catalogue.ts";
import { buildLines, connectedLines, crashLines, defaults, type FakeProgram, fromLab, launchLines, PROGRAMS, TRAINING_LINES } from "./programs.ts";
import { Random } from "./random.ts";
import { play, type Played } from "./trials.ts";

/** Les états du monde que l'interface doit savoir montrer. */
export const SCENARIOS = [
  "vivant",
  "vide",
  "a-l-arret",
  "compile",
  "en-panne",
  "plante",
  "debutant",
  "partie-en-cours",
  "ailleurs",
  "epreuve",
  "bot-parti",
  "modele-manquant",
  "sans-jeu",
  "refus",
  "entrainement",
  "entrainement-compile",
  "entrainement-rate",
  "sans-nvidia",
  "sans-reference",
  "verite",
  "avis",
  "coupe",
  "code",
] as const;
export type Scenario = (typeof SCENARIOS)[number];

export class Refused extends Error {
  readonly status: number;

  constructor(message: string, status = 409) {
    super(message);
    this.status = status;
  }
}

const SETTINGS: Settings = {
  stage: "range",
  range: { target: "jett", path: "line", size: 4, speed: 2, distance: 10 },
  arena: { target: "jett", acts: [], distance: 12, seed: null },
  loadout: { agent: "jett", weapon: "vandal" },
  rules: RULES,
  controls: {
    sensitivity: 0.35,
    bindings: { ...originalBindings(), assistHold: ["AltLeft", "MouseBack"] },
  },
  display: { fullscreen: true, vsync: false, maxFps: null, crosshair: "cross" },
  network: { remoteBots: false, remoteLab: true },
  recording: true,
  botParams: {},
  window: null,
};

/** Un clavier français, sur la machine du jeu : `KeyW` y est la touche « Z ». */
const AZERTY: Record<string, string> = { KeyQ: "a", KeyW: "z", KeyA: "q", KeyZ: "w", KeyM: ",", Semicolon: "m", Comma: ";", Period: ":", Slash: "!", Digit1: "&", Digit2: "é", Digit3: '"', Digit4: "'", Digit5: "(", Digit6: "-" };

const CODES = ["k3m9x2c7tq4z", "p7wd4n8hv2rs", "t6bq9xj3mf5c"];

const NO_NVIDIA = "L'entraînement a besoin d'une carte graphique NVIDIA et de son pilote, que cette machine n'a pas.";
const DISK_FULL = "Les résultats ne s'enregistrent plus dans /home/antoine/.local/share/aimlabs : il n'y a plus de place sur le disque. Ils se lisent ici tant que le jeu est ouvert, et seront écrits dès que possible.";
const NO_MODEL = "Le fichier de « Jett » est abîmé, et il n'a pas pu être téléchargé à nouveau : pas de réseau.";

const START: Place = { x: 0, z: 0, yaw: 0 };

/** Un jeu et un labo de théâtre : il en répond aux demandes, il en envoie le direct. Rien de tout cela n'est mesuré. */
export class FakeLab {
  scenario: Scenario = "vivant";
  readonly #catalogue = readCatalogue();
  #random = new Random(7);
  #settings: Settings = SETTINGS;
  #known: FakeProgram[] = [];
  #programs: BotProgram[] = [];
  #running: FakeProgram | null = null;
  #values: Record<string, ParamValue> = {};
  #armed = true;
  #connected = false;
  #playing = false;
  #stats = { shots: 0, hits: 0, headshots: 0, kills: 0 };
  #commands = 0;
  #refused = 0;
  /** Il a reçu au moins une image. */
  #seeing = false;
  #place = START;
  /** La partie qui s'enregistre : quand elle a commencé (secondes depuis 1970), et combien on y a joué. */
  #recording: { since: number; seconds: number } | null = null;
  #log: LogLine[] = [];
  #bench: { bench: BenchConfig; author: Author; played: Played; done: number; clock: number; fromInterface: boolean } | null = null;
  #stopped: GameSnapshot["stopped"] = null;
  #runs: Run[] = [];
  #sessions: BehaviorReport[] = [];
  #models: ModelInfo[] = [];
  #training: TrainingStatus | null = null;
  #trainingLog: LogLine[] = [];
  /** Combien de fois le code des autres machines a changé. */
  #renewed = 0;
  #open = true;
  #timers = new Set<NodeJS.Timeout>();
  #ticks = 0;
  #send: (message: LiveMessage) => void;

  constructor(send: (message: LiveMessage) => void) {
    this.#send = send;
    this.play("vivant");
  }

  /** Remet tout à zéro et installe une situation. */
  play(scenario: Scenario): void {
    for (const timer of this.#timers) clearTimeout(timer);
    this.#timers.clear();
    this.scenario = scenario;
    this.#random = new Random(7);
    this.#settings = scenario === "verite" ? { ...SETTINGS, rules: { ...RULES, truth: true } } : SETTINGS;
    this.#known = scenario === "vide" ? [] : PROGRAMS;
    this.#programs = this.#known.map(({ program }) => program);
    this.#running = null;
    this.#connected = false;
    this.#playing = false;
    this.#stats = scenario === "vide" ? { shots: 0, hits: 0, headshots: 0, kills: 0 } : { shots: 214, hits: 187, headshots: 41, kills: 66 };
    this.#commands = 0;
    this.#refused = 0;
    this.#recording = null;
    this.#log = [];
    this.#bench = null;
    this.#stopped = null;
    this.#training = null;
    this.#trainingLog = [];
    this.#renewed = 0;
    this.#open = true;
    this.#ticks = 0;
    this.#place = scenario === "ailleurs" ? { x: 2.3, z: -3.2, yaw: 21 } : START;
    const now = Date.now() / 1000;
    this.#runs = scenario === "vide" ? [] : pastRuns(now, this.#random);
    this.#sessions = scenario === "vide" ? [] : (scenario === "sans-reference" ? unreferencedSessions : pastSessions)(now, this.#random);
    this.#models = scenario === "vide" ? pastModels(now, this.#random).filter(({ builtin }) => builtin) : pastModels(now, this.#random);

    if (scenario === "compile") this.#begin("tireur", null);
    else if (scenario === "en-panne") this.#begin("brouillon", 0);
    else if (scenario === "plante") this.#crash("couleur");
    else if (scenario === "debutant") this.#begin("debutant", 0);
    else if (!["vide", "a-l-arret", "sans-jeu"].includes(scenario)) this.#begin("tireur", 0);
    if (scenario === "epreuve") {
      this.command({ do: "startBench", with: { bench: DEFAULTS.crossing, player: "bot" } });
      this.#skip(37);
    }
    if (scenario === "bot-parti") {
      this.command({ do: "startBench", with: { bench: DEFAULTS.crossing, player: "bot" } });
      this.#skip(37);
      this.#connected = false;
      this.#finishBench({ kind: "botLeft", name: "Tireur" });
      this.stop();
    }
    if (scenario === "modele-manquant") {
      this.command({ do: "startBench", with: { bench: DEFAULTS.crossing, player: "bot" } });
      this.#finishBench({ kind: "modelMissing", why: NO_MODEL });
    }
    if (scenario === "partie-en-cours") {
      this.#playing = true;
      this.#recording = { since: now - 134, seconds: 134 };
      this.#settings = { ...this.#settings, stage: "arena" };
    }
    if (scenario.startsWith("entrainement")) {
      this.train({ name: "loin-v3", steps: 40_000, from: "loin-v2" });
      if (scenario !== "entrainement-compile") this.#prepare();
      if (scenario === "entrainement") for (let step = 0; step < 260; step++) this.#learn();
      if (scenario === "entrainement-rate") {
        for (let step = 0; step < 90; step++) this.#learn();
        this.#fail(TRAINING_LINES.failed);
      }
    }
    for (const message of this.greeting(false)) this.#send(message);
  }

  tick(): void {
    this.#ticks++;
    if (this.#bench) this.#advanceBench();
    if (this.scenario !== "entrainement-compile" && this.#training && this.#ticks % 5 === 0) this.#learn();
    if (this.#playing && !this.#bench) {
      const turn = this.#ticks / 40;
      this.#place = { x: 1.6 * Math.sin(turn), z: -1.4 + Math.cos(turn), yaw: 24 * Math.sin(turn * 1.7) };
      if (this.#settings.recording) this.#recording = { since: this.#recording?.since ?? Date.now() / 1000, seconds: (this.#recording?.seconds ?? 0) + 0.1 };
      // Celle qui s'enregistre donne de ses nouvelles toutes les deux secondes, une fois assez longue pour être gardée.
      const played = this.#ticks % 20 === 0 && this.#ongoing();
      if (played) this.#send({ kind: "sessionSaved", session: played.session });
    }
    // La pause n'arrête que la personne : armé, le bot continue de tirer.
    if (this.#connected && this.#random.chance(0.14)) {
      this.#commands++;
      if (!this.#armed || !this.#settings.rules.fire) this.#refused++;
      else if (this.#values["fire"] !== false) this.#stats = { ...this.#stats, shots: this.#stats.shots + 1, hits: this.#stats.hits + (this.#random.chance(0.88) ? 1 : 0) };
    }
    this.#send({ kind: "game", snapshot: this.snapshot() });
  }

  /** À l'ouverture du direct : un message de chaque sorte, le labo d'abord. Un vrai avis ne serait dit qu'à une page. */
  greeting(embedded: boolean): LiveMessage[] {
    return [
      { kind: "lab", info: this.info(embedded) },
      { kind: "game", snapshot: this.snapshot() },
      { kind: "bots", programs: this.#programs },
      { kind: "botLog", reset: true, lines: this.#log },
      { kind: "detector", overview: this.detector() },
      { kind: "trainingLog", reset: true, lines: this.#trainingLog },
      ...(this.scenario === "avis" ? [{ kind: "notice" as const, text: DISK_FULL }] : []),
    ];
  }

  info(embedded: boolean): LabInfo {
    return {
      version: "0.1.0",
      embedded,
      agents: this.#catalogue.agents,
      weapons: this.#catalogue.weapons,
      dataDir: "/home/antoine/.local/share/aimlabs",
      botsDir: "/home/antoine/aimlabs/bots",
      remoteUrls: this.#open ? [`http://192.168.1.10:4646/?code=${CODES[this.#renewed % CODES.length]}`] : [],
    };
  }

  /** Les portes du réseau s'ouvrent et se ferment un instant après le réglage : le labo se présente alors à nouveau. */
  #followNetwork(): void {
    this.#later(300, () => {
      this.#open = this.#settings.network.remoteLab;
      this.#send({ kind: "lab", info: this.info(false) });
    });
  }

  renewCode(): void {
    this.#renewed++;
    this.#later(300, () => this.#send({ kind: "lab", info: this.info(false) }));
  }

  get vision() {
    if (!this.#connected || !this.#running || this.scenario === "sans-jeu") return null;
    return { range: this.#settings.range, side: Math.min(384, this.#running.region), armed: this.#armed };
  }

  snapshot(): GameSnapshot | null {
    if (this.scenario === "sans-jeu") return null;
    const wave = Math.sin(this.#ticks / 9) + this.#random.normal(0, 0.4);
    const bot = this.#bot(wave);
    const resting = !this.#playing && !this.#connected && !this.#bench;
    return {
      settings: this.#inForce(),
      playing: this.#playing,
      place: this.#bench ? START : this.#place,
      view: [1920, 1080],
      gpu: "NVIDIA GeForce RTX 3080",
      fps: resting ? 60 : 412 + 5 * wave,
      resting,
      stats: this.#stats,
      bot,
      bench: this.#benchSnapshot(),
      stopped: this.#stopped,
      recording: this.#recording?.seconds ?? null,
      botAddresses: this.#settings.network.remoteBots ? ["192.168.1.10:7777"] : [],
      verticalFov: VERTICAL_FOV,
      keyboard: AZERTY,
    };
  }

  /** Pendant une épreuve, le terrain, la cible et l'arme sont les siens ; ceux de la personne reviennent à la fin. */
  #inForce(): Settings {
    if (!this.#bench) return this.#settings;
    const { kind, target, weapon } = this.#bench.bench;
    const { range, arena, loadout } = this.#settings;
    const placed = kind === "situations" ? { stage: "arena" as const, arena: { ...arena, target } } : { stage: "range" as const, range: { ...range, target } };
    return { ...this.#settings, ...placed, loadout: { ...loadout, weapon } };
  }

  #bot(wave: number): BotSnapshot | null {
    if (!this.#connected || !this.#running) return null;
    const { program, params, region, think } = this.#running;
    const slower = { n: 1, s: 1.7, m: 3.1 }[String(this.#values["model"])] ?? 1;
    const latency = { capture: 2.1 + 0.05 * wave, think: think * slower + 0.06 * wave, transport: 0.4 + 0.02 * wave };
    const total = latency.capture + latency.think + latency.transport;
    const square = (side: number): [number, number] => (this.#seeing ? [side, side] : [0, 0]);
    return {
      name: program.name,
      version: "0.3.0",
      host: "agent-pc",
      remote: false,
      armed: this.#armed,
      region: square(region),
      image: square(Math.min(384, region)),
      params,
      values: this.#values,
      framesPerSecond: Math.min(405, 1000 / Math.max(2.4, latency.think)) + 2 * wave,
      latency: { ...latency, total, totalP90: total * 1.22 + 0.1 * Math.abs(wave) },
      commands: this.#commands,
      refused: this.#refused,
    };
  }

  // ---------------------------------------------------------------------------------------------- les demandes au jeu

  command(command: GameCommand): void {
    if (this.scenario === "sans-jeu") throw new Refused("Aucun jeu n’est ouvert.");
    if (this.scenario === "refus" && command.do !== "resume" && command.do !== "pause") throw new Refused("Une épreuve est en cours : le jeu garde ses réglages jusqu’à la fin.");
    const set = (change: Partial<Settings>) => {
      if (this.#bench) throw new Refused("Une épreuve est en cours : arrête-la d’abord.");
      this.#settings = { ...this.#settings, ...change };
    };
    const frozen = ["reset", "arm", "startBench"].includes(command.do) || (this.#bench?.author.player.kind !== "human" && ["pause", "setBotParam", "resetBotParams"].includes(command.do));
    if (this.#bench && frozen) throw new Refused("Une épreuve est en cours : arrête-la d’abord.");
    switch (command.do) {
      case "resume":
        this.#playing = true;
        break;
      case "pause":
        this.#playing = false;
        break;
      case "quit":
        this.play("sans-jeu");
        break;
      case "setStage":
        set({ stage: command.with });
        return this.#endSession();
      case "setRange":
        return set({ range: command.with });
      case "setArena":
        return set({ arena: command.with });
      case "setLoadout":
        return set({ loadout: command.with });
      case "setRules":
        return set({ rules: command.with });
      case "setControls":
        return set({ controls: command.with });
      case "setDisplay":
        return set({ display: command.with });
      case "setNetwork":
        set({ network: command.with });
        return this.#followNetwork();
      case "setRecording":
        if (!command.with) this.#endSession();
        return set({ recording: command.with });
      case "reset":
        this.#stats = { shots: 0, hits: 0, headshots: 0, kills: 0 };
        this.#place = START;
        break;
      case "arm":
        if (!this.#connected) throw new Refused("Aucun bot n’est connecté.");
        this.#armed = command.with;
        break;
      case "setBotParam":
        this.#values = { ...this.#values, [command.with.id]: command.with.value };
        break;
      case "resetBotParams":
        this.#values = defaults(this.#running?.params ?? []);
        break;
      case "startBench": {
        const { bench, player } = command.with;
        const author = this.#author(player);
        this.#stopped = null;
        this.#bench = { bench, author, played: play(bench, author.skill, null, this.#random), done: 0, clock: 0, fromInterface: !this.#playing };
        this.#playing = true;
        break;
      }
      case "stopBench":
        this.#finishBench({ kind: "stopped" });
        break;
    }
  }

  /** Changer de terrain, ou ne plus enregistrer, finit la partie : elle est jugée et annoncée. Trop courte, elle est oubliée. */
  #endSession(): void {
    const last = this.#ongoing();
    this.#recording = null;
    if (!last) return;
    const played = { ...last, session: { ...last.session, ongoing: false } };
    this.#sessions = [played, ...this.#sessions];
    this.#later(400, () => this.#send({ kind: "sessionSaved", session: played.session }));
  }

  /** La partie qui s'enregistre, telle qu'elle est à cet instant. Trop courte, elle n'existe pas encore. */
  #ongoing(): BehaviorReport | null {
    if (!this.#recording || this.#recording.seconds < 3) return null;
    const { since, seconds } = this.#recording;
    const { stage, loadout } = this.#settings;
    const who = this.#connected ? (this.#running?.program.name ?? null) : null;
    const seed = { days: 0, minutes: seconds / 60, stage: stage === "range" ? ("range" as const) : ("arena" as const), weapon: loadout.weapon, bot: who, presses: Math.round(seconds / 5), ongoing: true };
    return session(seed, since, new Random(11));
  }

  // ---------------------------------------------------------------------------------------------- les épreuves

  /** Le vrai plan est calculé par `core`. Ici, un compte juste, une durée à la louche, et ses refus les plus courants. */
  plan(bench: BenchConfig): BenchPlan {
    const refuse = (message: string) => {
      throw new Refused(message, 422);
    };
    switch (bench.kind) {
      case "crossing": {
        const { distances, heights, speeds } = bench;
        if (distances.length === 0 || heights.length === 0) refuse("Choisis au moins une distance et une hauteur de visée.");
        if (speeds.kind === "limit" && speeds.slowest >= speeds.fastest) refuse("La vitesse la plus lente doit rester sous la plus rapide.");
        const trials = distances.length * heights.length * speeds.passes;
        return { trials, seconds: 3 + trials * (bench.success === "seen" ? 0.7 : 1.8) };
      }
      case "situations": {
        const trials = bench.cases.length * bench.trials;
        if (trials === 0) refuse("Choisis au moins une situation et un essai.");
        return { trials, seconds: 3 + trials * 2.7 };
      }
      case "aim": {
        const trials = bench.acquisitions + bench.trackingSpeeds.length;
        if (trials === 0) refuse("Choisis au moins une apparition, ou une vitesse de suivi.");
        if (bench.distances.length === 0) refuse("Choisis au moins une distance.");
        return { trials, seconds: 3 + bench.acquisitions * 1.85 + bench.trackingSpeeds.length * (2.75 + bench.trackingSeconds) };
      }
    }
  }

  #author(player: BenchPlayer): Author {
    return player === "bot" ? this.#botAuthor() : AUTHORS[player];
  }

  /** Le bot connecté, avec les réglages du moment ; tous valent le meilleur Tireur. */
  #botAuthor(): Author {
    const id = this.#running?.program.id ?? "tireur";
    return { ...AUTHORS.tireur3, ...bot(id, "0.3.0", this.#values) };
  }

  /** Celui qui passe l'épreuve n'est pas là. */
  get #missing(): boolean {
    return this.#bench?.author.player.kind === "bot" && !this.#connected;
  }

  #benchSnapshot(): GameSnapshot["bench"] {
    if (!this.#bench) return null;
    const { bench, author, played, done, clock } = this.#bench;
    const total = played.steps.length;
    return {
      bench,
      player: author.player.kind,
      progress: done / total,
      remainingSeconds: (total - done) * 2.1,
      step: this.#missing ? { kind: "waitingForBot" } : clock < 6 ? { kind: "loading" } : clock < 12 ? { kind: "settling" } : (played.steps[Math.min(done, total - 1)]?.step ?? { kind: "settling" }),
      done,
      succeeded: played.steps.slice(0, done).filter(({ success }) => success).length,
    };
  }

  #skip(trials: number): void {
    if (this.#bench) this.#bench = { ...this.#bench, done: trials, clock: 12 };
  }

  #advanceBench(): void {
    const running = this.#bench;
    if (!running || this.#missing) return;
    running.clock++;
    if (this.scenario === "epreuve" ? running.clock % 20 === 0 : running.clock > 12 && running.clock % 2 === 0) running.done++;
    if (running.done >= running.played.steps.length) this.#finishBench(null);
  }

  #finishBench(interrupted: Interruption | null): void {
    if (!this.#bench) return;
    const { bench, author, fromInterface, done } = this.#bench;
    const measured = done > 0;
    this.#bench = null;
    this.#playing = !fromInterface;
    const player = author.player.kind === "bot" ? this.#botAuthor() : author;
    const run = record(player, bench, Math.round(Date.now() / 1000), 60, this.#random, { interrupted, rules: this.#settings.rules });
    this.#stopped = interrupted && { at: run.startedAt, bench, player: player.player.kind, why: interrupted, run: measured ? run.id : null };
    // Arrêtée avant son premier essai, elle n'a rien mesuré : il n'y a pas de résultat.
    if (!measured) return;
    this.#runs = [run, ...this.#runs];
    this.#send({ kind: "runSaved", run: summarize(run) });
  }

  // ---------------------------------------------------------------------------------------------- les programmes

  start(id: string): void {
    this.stop();
    this.#begin(id, 2400);
  }

  /** Une copie de l'exemple. Les refus sont ceux du vrai labo. */
  create(name: string): void {
    if (!/^[a-z][a-z0-9-]{0,63}$/.test(name)) throw new Refused(`« ${name} » ne peut pas être le nom d'un bot : il faut des minuscules, des chiffres et des tirets, en commençant par une lettre.`, 422);
    if (this.#known.some(({ program }) => program.id === name)) throw new Refused(`Il y a déjà un bot « ${name} ».`);
    const example = found(PROGRAMS.find(({ program }) => program.id === "debutant"), "L'exemple à copier n'est plus là.");
    const copy: FakeProgram = { ...example, program: { ...example.program, id: name, name, state: { kind: "stopped" } } };
    this.#known = [...this.#known, copy].sort((a, b) => a.program.id.localeCompare(b.program.id));
    this.#programs = this.#known.map(({ program }) => this.#programs.find(({ id }) => id === program.id) ?? program);
    this.#send({ kind: "bots", programs: this.#programs });
  }

  /** `wait` : durée de la compilation, en millisecondes ; nulle, elle ne finit pas. */
  #begin(id: string, wait: number | null): void {
    const found = this.#known.find(({ program }) => program.id === id);
    if (!found) throw new Refused("Ce programme n’existe plus.", 404);
    this.#running = found;
    this.#write(launchLines("build", id), true);
    this.#state(id, { kind: "building" });
    if (wait === null) return this.#write(buildLines(id, false).slice(0, 2));
    this.#later(wait, () => {
      this.#write(buildLines(id, found.broken ?? false));
      if (found.broken) {
        this.#write([fromLab(`${found.program.name} ne se compile pas (code 101).`)]);
        this.#running = null;
        this.#state(id, { kind: "failed", code: 101 });
        return;
      }
      this.#write(launchLines("run", id));
      this.#state(id, { kind: "running" });
      this.#values = { ...defaults(found.params) };
      this.#armed = true;
      this.#later(Math.min(wait, 500), () => {
        this.#connected = true;
        this.#write(connectedLines(found.region));
        this.#seeing = false;
        this.#later(Math.min(wait, 300), () => (this.#seeing = true));
      });
    });
  }

  /** Il s'est lancé, puis il est tombé. */
  #crash(id: string): void {
    this.#begin(id, 0);
    const name = this.#running?.program.name ?? id;
    this.#running = null;
    this.#connected = false;
    this.#write(crashLines(id, name));
    this.#state(id, { kind: "failed", code: 101 });
  }

  stop(): void {
    if (this.#running) {
      this.#write([fromLab(`${this.#running.program.name} est arrêté.`)]);
      this.#state(this.#running.program.id, { kind: "stopped" });
    }
    this.#running = null;
    this.#connected = false;
  }

  #state(id: string, state: BotProgram["state"]): void {
    this.#programs = this.#programs.map((program) => (program.id === id ? { ...program, state } : { ...program, state: { kind: "stopped" } }));
    this.#send({ kind: "bots", programs: this.#programs });
  }

  #write(lines: LogLine[], reset = false): void {
    this.#log = reset ? lines : [...this.#log, ...lines];
    this.#send({ kind: "botLog", reset, lines });
  }

  #later(wait: number, then: () => void): void {
    if (wait === 0) return then();
    const timer = setTimeout(() => {
      this.#timers.delete(timer);
      then();
    }, wait);
    this.#timers.add(timer);
  }

  // ---------------------------------------------------------------------------------------------- ce qui est gardé

  runs() {
    return this.#runs.map(summarize);
  }

  run(id: string): Run {
    return found(this.#runs.find((run) => run.id === id), "Ce résultat n’existe plus.");
  }

  deleteRun(id: string): void {
    this.#runs = this.#runs.filter((run) => run.id !== id);
  }

  /** Celle qui s'enregistre comprise. */
  get #all(): BehaviorReport[] {
    const ongoing = this.#ongoing();
    return ongoing ? [ongoing, ...this.#sessions] : this.#sessions;
  }

  sessions() {
    return this.#all.map(({ session }) => session);
  }

  session(id: string): BehaviorReport {
    return found(this.#all.find(({ session }) => session.id === id), "Cette partie n’existe plus.");
  }

  deleteSession(id: string): void {
    const { session } = this.session(id);
    if (session.ongoing) throw new Refused("Cette partie s'enregistre encore : elle se supprimera quand elle sera finie.");
    if (session.inReference) throw new Refused("Cette partie fait partie de la référence humaine : retire-la d'abord de la référence.");
    this.#sessions = this.#sessions.filter(({ session }) => session.id !== id);
  }

  reference(): Reference {
    const sessions = this.#sessions.filter(({ session }) => session.inReference);
    return {
      sessions: sessions.map(({ session }) => session.id),
      windows: sessions.reduce((sum, { session }) => sum + Math.floor(session.shots / 1.4 / 15), 0),
      measures: sessions.length === 0 ? {} : REFERENCE_MEASURES,
    };
  }

  chooseReference(ids: string[]): Reference {
    const before = this.#sessions;
    this.#sessions = before.map((report) => ({ ...report, session: { ...report.session, inReference: ids.includes(report.session.id) } }));
    // Celles que ce choix change s'annoncent une par une, comme quand le vrai labo les juge à nouveau.
    this.#sessions.forEach(({ session: next }, index) => {
      if (next.inReference !== before[index]?.session.inReference) this.#send({ kind: "sessionSaved", session: next });
    });
    return this.reference();
  }

  // ---------------------------------------------------------------------------------------------- le détecteur

  detector(): DetectorOverview {
    return { models: this.#models, training: this.#training, obstacle: this.scenario === "sans-nvidia" ? NO_NVIDIA : null };
  }

  train(request: TrainingRequest): void {
    if (this.scenario === "sans-nvidia") throw new Refused(NO_NVIDIA);
    if (this.#training && this.#training.state.kind !== "failed") throw new Refused("Un entraînement est déjà en cours.");
    if (this.#models.some(({ id }) => id === request.name)) throw new Refused(`Un modèle s’appelle déjà « ${request.name} ».`);
    this.#training = { request, state: { kind: "building" }, step: 0, stepsPerSecond: 0, loss: [], evaluation: [] };
    this.#announce();
    this.#writeTraining([fromLab("$ cargo build --release -p aimlabs-training"), ...TRAINING_LINES.build], true);
    if (!this.scenario.startsWith("entrainement")) this.#later(3000, () => this.#prepare());
  }

  /** Il est compilé : il se prépare, puis il apprend. */
  #prepare(): void {
    if (!this.#training) return;
    this.#training = { ...this.#training, state: { kind: "running" } };
    this.#announce();
    this.#writeTraining([fromLab("$ aimlabs-training loin-v3"), ...TRAINING_LINES.prepare]);
  }

  #fail(why: string): void {
    if (!this.#training) return;
    this.#training = { ...this.#training, state: { kind: "failed", why } };
    this.#announce();
    this.#writeTraining(why.split("\n").map((text, index) => (index === 0 ? fromLab(text) : { from: "error", text })));
  }

  #writeTraining(lines: LogLine[], reset = false): void {
    this.#trainingLog = reset ? lines : [...this.#trainingLog, ...lines];
    this.#send({ kind: "trainingLog", reset, lines });
  }

  stopTraining(): void {
    this.#training = null;
    this.#announce();
  }

  deleteModel(id: string): void {
    this.#models = this.#models.filter((model) => model.id !== id || model.builtin);
    this.#announce();
  }

  #learn(): void {
    const training = this.#training;
    if (training?.state.kind !== "running") return;
    const step = Math.min(training.request.steps, training.step + 100);
    const loss = 0.34 + 2.3 * Math.exp(-step / 4200) + 0.5 * Math.exp(-step / 21_000) + this.#random.normal(0, 0.05 + 0.1 * Math.exp(-step / 5000));
    this.#training = {
      ...training,
      step,
      stepsPerSecond: 21.4 + this.#random.normal(0, 0.4),
      loss: [...training.loss, [step, loss]],
      evaluation: step % 4000 === 0 ? evaluate(1.36 - 0.9 * Math.exp(-step / 9000), this.#random) : training.evaluation,
    };
    if (step === training.request.steps) {
      this.#models = [{ id: training.request.name, createdAt: Math.round(Date.now() / 1000), builtin: false, parameters: 2.9, steps: step, evaluation: evaluate(1.36, this.#random) }, ...this.#models];
      this.#training = null;
    }
    this.#announce();
  }

  #announce(): void {
    this.#send({ kind: "detector", overview: this.detector() });
  }
}

function found<T>(item: T | undefined, message: string): T {
  if (item === undefined) throw new Refused(message, 404);
  return item;
}
