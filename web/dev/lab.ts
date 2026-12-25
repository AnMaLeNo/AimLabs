import type {
  BenchConfig,
  BehaviorReport,
  BotProgram,
  BotSnapshot,
  GameCommand,
  GameSnapshot,
  LabInfo,
  LiveMessage,
  LogLine,
  ModelInfo,
  ParamValue,
  Reference,
  Run,
  Settings,
  TrainingRequest,
  TrainingStatus,
} from "../src/api/types.ts";
import { DEFAULTS } from "../src/domain/bench.ts";
import { type Author, AUTHORS, evaluate, pastModels, pastRuns, pastSessions, record, REFERENCE_MEASURES, RULES, summarize } from "./archive.ts";
import { agents, weapons } from "./catalogue.ts";
import { buildLines, connectedLines, defaults, type FakeProgram, fromLab, launchLines, PROGRAMS } from "./programs.ts";
import { Random } from "./random.ts";
import { play, type Played } from "./trials.ts";
import { VERTICAL_FOV } from "./vision.ts";

/** Les états du monde que l'interface doit savoir montrer. */
export const SCENARIOS = ["vivant", "vide", "a-l-arret", "compile", "en-panne", "epreuve", "sans-jeu", "refus", "entrainement", "verite", "coupe", "code"] as const;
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
    bindings: {
      forward: ["KeyW"],
      back: ["KeyS"],
      left: ["KeyA"],
      right: ["KeyD"],
      jump: ["Space"],
      sprint: ["ShiftLeft"],
      fire: ["MouseLeft"],
      reload: ["KeyR"],
      inspect: ["KeyF"],
      resetTargets: ["KeyT"],
      assistToggle: ["CapsLock"],
      assistHold: ["AltLeft", "MouseBack"],
    },
  },
  display: { fullscreen: true, vsync: false, maxFps: null, crosshair: "cross" },
  network: { remoteBots: false, remoteLab: true },
  recording: true,
  botParams: {},
};

/** Un jeu et un labo de théâtre : il en répond aux demandes, il en envoie le direct. Rien de tout cela n'est mesuré. */
export class FakeLab {
  scenario: Scenario = "vivant";
  #random = new Random(7);
  #settings: Settings = SETTINGS;
  #programs: BotProgram[] = [];
  #running: FakeProgram | null = null;
  #values: Record<string, ParamValue> = {};
  #armed = true;
  #connected = false;
  #playing = false;
  #stats = { shots: 0, hits: 0, headshots: 0, kills: 0 };
  #commands = 0;
  #recording: number | null = null;
  #log: LogLine[] = [];
  #bench: { bench: BenchConfig; author: Author; played: Played; done: number; clock: number; fromInterface: boolean } | null = null;
  #runs: Run[] = [];
  #sessions: BehaviorReport[] = [];
  #models: ModelInfo[] = [];
  #training: TrainingStatus | null = null;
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
    this.#programs = scenario === "vide" ? [] : PROGRAMS.map(({ program }) => program);
    this.#running = null;
    this.#connected = false;
    this.#playing = false;
    this.#stats = scenario === "vide" ? { shots: 0, hits: 0, headshots: 0, kills: 0 } : { shots: 214, hits: 187, headshots: 41, kills: 66 };
    this.#commands = 0;
    this.#recording = null;
    this.#log = [];
    this.#bench = null;
    this.#training = null;
    this.#ticks = 0;
    const now = Date.now() / 1000;
    this.#runs = scenario === "vide" ? [] : pastRuns(now, this.#random);
    this.#sessions = scenario === "vide" ? [] : pastSessions(now, this.#random);
    this.#models = scenario === "vide" ? pastModels(now, this.#random).filter(({ builtin }) => builtin) : pastModels(now, this.#random);

    if (scenario === "compile") this.#begin("tireur", null);
    else if (scenario === "en-panne") this.#begin("brouillon", 0);
    else if (!["vide", "a-l-arret", "sans-jeu"].includes(scenario)) this.#begin("tireur", 0);
    if (scenario === "epreuve") {
      this.command({ do: "startBench", with: { bench: DEFAULTS.crossing, oracle: false } });
      this.#skip(37);
    }
    if (scenario === "entrainement") {
      this.train({ name: "loin-v3", steps: 40_000, from: "loin-v2" });
      for (let step = 0; step < 260; step++) this.#learn();
    }
    for (const message of this.greeting()) this.#send(message);
  }

  tick(): void {
    this.#ticks++;
    if (this.#bench) this.#advanceBench();
    if (this.#training && this.#ticks % 5 === 0) this.#learn();
    if (this.#connected) this.#commands += this.#random.chance(0.4) ? 1 : 0;
    if (this.#playing) {
      if (this.#settings.recording && !this.#bench) this.#recording = (this.#recording ?? 0) + 0.1;
      if (this.#armed && this.#connected && this.#random.chance(0.14)) {
        this.#stats = { ...this.#stats, shots: this.#stats.shots + 1, hits: this.#stats.hits + (this.#random.chance(0.88) ? 1 : 0) };
      }
    }
    this.#send({ kind: "game", snapshot: this.snapshot() });
  }

  /** À l'ouverture du direct : un message de chaque sorte. */
  greeting(): LiveMessage[] {
    return [
      { kind: "game", snapshot: this.snapshot() },
      { kind: "bots", programs: this.#programs },
      { kind: "botLog", reset: true, lines: this.#log },
      { kind: "detector", overview: { models: this.#models, training: this.#training } },
    ];
  }

  info(embedded: boolean): LabInfo {
    return {
      version: "0.1.0",
      embedded,
      agents,
      weapons,
      dataDir: "/home/antoine/.local/share/aimlabs",
      remoteUrls: this.#settings.network.remoteLab ? ["http://192.168.1.10:4646/?code=k3m9x2c7tq4z"] : [],
    };
  }

  get vision() {
    if (!this.#connected || !this.#running || this.scenario === "sans-jeu") return null;
    return { range: this.#settings.range, side: Math.min(384, this.#running.region), armed: this.#armed };
  }

  snapshot(): GameSnapshot | null {
    if (this.scenario === "sans-jeu") return null;
    const wave = Math.sin(this.#ticks / 9) + this.#random.normal(0, 0.4);
    const bot = this.#bot(wave);
    return {
      settings: this.#settings,
      playing: this.#playing,
      view: [1920, 1080],
      gpu: "NVIDIA GeForce RTX 3080",
      fps: 412 + 5 * wave,
      stats: this.#stats,
      bot,
      bench: this.#benchSnapshot(),
      recording: this.#recording,
      botAddresses: this.#settings.network.remoteBots ? ["192.168.1.10:7777"] : [],
      verticalFov: VERTICAL_FOV,
    };
  }

  #bot(wave: number): BotSnapshot | null {
    if (!this.#connected || !this.#running) return null;
    const { program, params, region, think } = this.#running;
    const slower = { n: 1, s: 1.7, m: 3.1 }[String(this.#values["model"])] ?? 1;
    const latency = { capture: 2.1 + 0.05 * wave, think: think * slower + 0.06 * wave, transport: 0.4 + 0.02 * wave };
    const total = latency.capture + latency.think + latency.transport;
    return {
      name: program.name,
      version: "0.3.0",
      host: "agent-pc",
      remote: false,
      armed: this.#armed,
      region: [region, region],
      image: [Math.min(384, region), Math.min(384, region)],
      params,
      values: this.#values,
      framesPerSecond: Math.min(405, 1000 / Math.max(2.4, latency.think)) + 2 * wave,
      latency: { ...latency, total, totalP90: total * 1.22 + 0.1 * Math.abs(wave) },
      commands: this.#commands,
      refused: this.#settings.rules.fire ? 0 : 37,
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
    const frozen = ["reset", "arm", "startBench"].includes(command.do) || (this.#bench?.author !== AUTHORS.human && ["pause", "setBotParam", "resetBotParams"].includes(command.do));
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
        return set({ stage: command.with });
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
        return set({ network: command.with });
      case "setRecording":
        if (!command.with) this.#recording = null;
        return set({ recording: command.with });
      case "reset":
        this.#stats = { shots: 0, hits: 0, headshots: 0, kills: 0 };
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
        const { bench, oracle } = command.with;
        const author = this.#author(bench, oracle);
        this.#bench = { bench, author, played: play(bench, author.skill, this.#random), done: 0, clock: 0, fromInterface: !this.#playing };
        this.#playing = true;
        break;
      }
      case "stopBench":
        this.#finishBench(true);
        break;
    }
  }

  /** Viser, une personne le fait aussi ; tirer sans viser est l'affaire d'un bot, on l'attend. */
  #author(bench: BenchConfig, oracle: boolean): Author {
    return oracle ? AUTHORS.oracle : bench.kind === "aim" && !this.#connected ? AUTHORS.human : AUTHORS.tireur3;
  }

  /** Celui qui passe l'épreuve n'est pas là. */
  get #missing(): boolean {
    return this.#bench?.author === AUTHORS.tireur3 && !this.#connected;
  }

  #benchSnapshot(): GameSnapshot["bench"] {
    if (!this.#bench) return null;
    const { bench, played, done, clock } = this.#bench;
    const total = played.steps.length;
    return {
      bench,
      progress: done / total,
      remainingSeconds: (total - done) * 2.1,
      step: this.#missing ? { kind: "waitingForBot" } : clock < 12 ? { kind: "settling" } : (played.steps[Math.min(done, total - 1)]?.step ?? { kind: "settling" }),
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
    if (running.done >= running.played.steps.length) this.#finishBench(false);
  }

  #finishBench(interrupted: boolean): void {
    if (!this.#bench) return;
    const { bench, author, fromInterface } = this.#bench;
    this.#bench = null;
    this.#playing = !fromInterface;
    const run = record(author, bench, Math.round(Date.now() / 1000), 60, this.#random, { interrupted, rules: this.#settings.rules });
    this.#runs = [run, ...this.#runs];
    this.#send({ kind: "runSaved", run: summarize(run) });
  }

  // ---------------------------------------------------------------------------------------------- les programmes

  start(id: string): void {
    this.stop();
    this.#begin(id, 2400);
  }

  /** `wait` : durée de la compilation, en millisecondes ; nulle, elle ne finit pas. */
  #begin(id: string, wait: number | null): void {
    const found = PROGRAMS.find(({ program }) => program.id === id);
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
      });
    });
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

  sessions() {
    return this.#sessions.map(({ session }) => session);
  }

  session(id: string): BehaviorReport {
    return found(this.#sessions.find(({ session }) => session.id === id), "Cette partie n’existe plus.");
  }

  deleteSession(id: string): void {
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
    this.#sessions = this.#sessions.map((report) => ({ ...report, session: { ...report.session, inReference: ids.includes(report.session.id) } }));
    return this.reference();
  }

  // ---------------------------------------------------------------------------------------------- le détecteur

  detector() {
    return { models: this.#models, training: this.#training };
  }

  train(request: TrainingRequest): void {
    if (this.#training && this.#training.failure === null) throw new Refused("Un entraînement est déjà en cours.");
    if (this.#models.some(({ id }) => id === request.name)) throw new Refused(`Un modèle s’appelle déjà « ${request.name} ».`);
    this.#training = { request, step: 0, stepsPerSecond: 21.4, loss: [], evaluation: [], failure: null };
    this.#announce();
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
    if (!training || training.failure) return;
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
