import { replaceEqualDeep } from "@tanstack/react-query";

import { messageOf } from "./http";
import type { Section } from "./sections";
import type { BenchStep, BotProgram, DetectorOverview, GameCommand, GameSnapshot, LabInfo, Latency, LiveMessage, LogLine, RunSummary } from "./types";

export type Connection = "connecting" | "open" | "lost";

/** Ce qui vient d'être gardé, ou jugé autrement : des évènements, pas des états. */
export type News = Extract<LiveMessage, { kind: "runSaved" | "sessionSaved" }>;

export interface LiveState {
  /** `open` : le labo a parlé, et tout ce qu'il annonce désormais nous arrivera. */
  connection: Connection;
  /** Quand le prochain essai de connexion aura lieu (horloge de la page). */
  retryAt: number | null;
  /** Le labo a dit au moins une fois s'il y a un jeu. */
  ready: boolean;
  /**
   * L'état du jeu, avec par-dessus ce qu'on vient de lui demander et qu'il n'a pas encore confirmé. `null` : aucun jeu.
   * Les morceaux qui n'ont pas changé d'un message à l'autre restent les mêmes objets.
   */
  snapshot: GameSnapshot | null;
  lab: LabInfo | null;
  programs: BotProgram[] | null;
  log: LogLine[];
  detector: DetectorOverview | null;
  trainingLog: LogLine[];
  /** Ce que le labo veut qu'on sache, où qu'on soit, tant qu'on ne l'a pas fermé. */
  notices: readonly { id: number; text: string }[];
  /** Le dernier résultat enregistré depuis que la page est ouverte. */
  lastRun: RunSummary | null;
  /** Les essais de l'épreuve en cours, tels que la page les a vus passer. */
  trail: TrailEntry[];
  /** Pourquoi le jeu a refusé un réglage, par section. */
  refusals: Readonly<Record<string, string>>;
}

export interface TrailEntry {
  step: BenchStep;
  success: boolean;
}

/** `latency` nul : aucun bot ne répondait à cet instant. */
export interface LatencySample {
  at: number;
  latency: Latency | null;
}

/** Ce que le magasin prend au monde extérieur, pour que les tests lui en donnent un autre. */
export interface LiveOutlets {
  open(): WebSocket;
  command(command: GameCommand): Promise<void>;
  now(): number;
}

interface Pending {
  section: Section<unknown>;
  value: unknown;
  sending: boolean;
  /** La valeur a changé depuis le dernier envoi. */
  again: boolean;
  acceptedAt: number | null;
}

const RETRY_MS = [500, 1000, 2000, 4000];
/** Un curseur qu'on tire ne demande rien au jeu plus souvent. */
const SEND_EVERY_MS = 50;
/** Une demande acceptée que le jeu ne montre pas au bout de ce temps : il a décidé autre chose, on montre la sienne. */
const CONFIRM_WITHIN_MS = 1000;
const HISTORY_MS = 60_000;
const LOG_LINES = 2000;

/**
 * Tout ce qui arrive en direct du labo, et les réglages demandés au jeu.
 *
 * Un réglage changé se voit tout de suite. Il reste affiché tant que le jeu ne l'a pas confirmé ; s'il le refuse,
 * l'affichage revient à ce que dit le jeu et la raison est gardée dans `refusals`.
 */
export class Live {
  /** Le trajet des décisions depuis une minute, hors de l'état : seul le tracé qui le montre le lit. */
  readonly latencies: LatencySample[] = [];
  /** Tout ce que le labo a annoncé depuis que la page est ouverte, dans l'ordre. */
  readonly news: News[] = [];

  #outlets: LiveOutlets;
  #state: LiveState = {
    connection: "connecting",
    retryAt: null,
    ready: false,
    snapshot: null,
    lab: null,
    programs: null,
    log: [],
    detector: null,
    trainingLog: [],
    notices: [],
    lastRun: null,
    trail: [],
    refusals: {},
  };
  #raw: GameSnapshot | null = null;
  /** Quand a commencé le résultat le plus récent. `null` : la liste n'a pas encore été lue. */
  #newestRun: number | null = null;
  #pending = new Map<string, Pending>();
  #listeners = new Set<() => void>();
  #readers = new Set<(news: News) => void>();
  #socket: WebSocket | null = null;
  #retry: ReturnType<typeof setTimeout> | undefined;
  #attempts = 0;
  /** Combien d'avis ont été donnés : le numéro du prochain. */
  #given = 0;
  /** Des messages ont manqué depuis le dernier état du jeu : ce qui a changé entre-temps ne s'explique pas. */
  #blind = true;

  constructor(outlets: LiveOutlets) {
    this.#outlets = outlets;
  }

  getState = (): LiveState => this.#state;

  subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => this.#listeners.delete(listener);
  };

  /** Lit chaque nouvelle, une par une : deux qui se suivent ne se confondent pas, comme le feraient deux états. */
  onNews(reader: (news: News) => void): () => void {
    this.#readers.add(reader);
    return () => this.#readers.delete(reader);
  }

  start(): void {
    clearTimeout(this.#retry);
    const socket = this.#outlets.open();
    this.#socket = socket;
    this.#blind = true;
    socket.onmessage = (event) => this.receive(JSON.parse(String(event.data)) as LiveMessage);
    socket.onclose = () => {
      if (this.#socket !== socket) return;
      const wait = RETRY_MS[Math.min(this.#attempts++, RETRY_MS.length - 1)] ?? 0;
      this.#retry = setTimeout(() => this.start(), wait);
      this.#publish({ connection: "lost", retryAt: this.#outlets.now() + wait });
    };
  }

  /** Se tait : personne ne regarde la page, elle ne demande plus rien au jeu. `start` reprend où l'on en était. */
  stop(): void {
    clearTimeout(this.#retry);
    const socket = this.#socket;
    this.#socket = null;
    socket?.close();
    this.latencies.push({ at: this.#outlets.now(), latency: null });
    this.#publish({ connection: "connecting", retryAt: null });
  }

  /**
   * La liste des résultats vient d'être lue. Un résultat enregistré pendant que la page se taisait n'a pas été annoncé :
   * c'est ici qu'on l'apprend.
   */
  noteRuns(runs: readonly RunSummary[]): void {
    const newest = runs.reduce<RunSummary | null>((latest, run) => (latest && latest.startedAt >= run.startedAt ? latest : run), null);
    const known = this.#newestRun;
    this.#newestRun = newest?.startedAt ?? 0;
    if (known !== null && newest && newest.startedAt > known) this.#publish({ lastRun: newest });
  }

  receive(message: LiveMessage): void {
    if (this.#state.connection !== "open") {
      this.#attempts = 0;
      // Ce qui a été refusé l'a été avant la coupure, ou par elle.
      this.#publish({ connection: "open", retryAt: null, refusals: {} });
    }
    switch (message.kind) {
      case "lab":
        this.#publish({ lab: replaceEqualDeep(this.#state.lab, message.info) });
        break;
      case "game":
        this.#receiveGame(message.snapshot);
        break;
      case "bots":
        this.#publish({ programs: replaceEqualDeep(this.#state.programs, message.programs) });
        break;
      case "botLog":
        this.#publish({ log: written(this.#state.log, message) });
        break;
      case "trainingLog":
        this.#publish({ trainingLog: written(this.#state.trainingLog, message) });
        break;
      case "notice":
        this.#publish({ notices: [...this.#state.notices, { id: this.#given++, text: message.text }] });
        break;
      case "runSaved":
        if (this.#newestRun !== null) this.#newestRun = Math.max(this.#newestRun, message.run.startedAt);
        this.#tell(message);
        this.#publish({ lastRun: message.run });
        break;
      case "sessionSaved":
        this.#tell(message);
        break;
      case "detector":
        this.#publish({ detector: replaceEqualDeep(this.#state.detector, message.overview) });
        break;
    }
  }

  /** Un avis lu ne revient pas. */
  dismiss(id: number): void {
    this.#publish({ notices: this.#state.notices.filter((notice) => notice.id !== id) });
  }

  /** Demande au jeu une nouvelle valeur. Pendant qu'une demande est en route, seule la dernière valeur voulue compte. */
  change<T>(section: Section<T>, value: T): void {
    const pending = this.#pending.get(section.key) ?? { section: section as Section<unknown>, value, sending: false, again: false, acceptedAt: null };
    pending.value = value;
    pending.acceptedAt = null;
    this.#pending.set(section.key, pending);
    if (pending.sending) pending.again = true;
    else void this.#send(pending);
    this.#publish({ snapshot: this.#merged(), refusals: without(this.#state.refusals, section.key) });
  }

  async #send(pending: Pending): Promise<void> {
    const { section } = pending;
    const sentAt = this.#outlets.now();
    pending.sending = true;
    pending.again = false;
    let refusal: string | null = null;
    try {
      await this.#outlets.command(section.command(pending.value));
    } catch (error) {
      refusal = messageOf(error);
    }
    if (pending.again) {
      const rest = SEND_EVERY_MS - (this.#outlets.now() - sentAt);
      if (rest > 0) await new Promise((resolve) => setTimeout(resolve, rest));
      return this.#send(pending);
    }
    pending.sending = false;
    if (refusal === null) {
      pending.acceptedAt = this.#outlets.now();
      return;
    }
    this.#pending.delete(section.key);
    this.#publish({ snapshot: this.#merged(), refusals: { ...this.#state.refusals, [section.key]: refusal } });
  }

  #receiveGame(raw: GameSnapshot | null): void {
    const previous = this.#raw;
    const now = this.#outlets.now();
    this.#raw = raw;
    for (const [key, { section, value, acceptedAt }] of this.#pending) {
      if (acceptedAt === null) continue;
      if (raw === null || same(section.read(raw), value) || now - acceptedAt > CONFIRM_WITHIN_MS) this.#pending.delete(key);
    }
    this.latencies.push({ at: now, latency: raw?.bot?.latency ?? null });
    while ((this.latencies[0]?.at ?? now) < now - HISTORY_MS) this.latencies.shift();
    const trail = this.#trail(previous, raw);
    this.#blind = false;
    // Une épreuve finie rend les réglages qu'elle gardait : ses refus n'ont plus lieu d'être.
    const freed = previous?.bench != null && raw?.bench == null;
    this.#publish({ ready: true, snapshot: this.#merged(), trail, ...(freed ? { refusals: {} } : {}) });
  }

  /** L'épreuve ne donne que des compteurs : ce qui s'y est ajouté depuis le message d'avant concerne l'essai d'avant. */
  #trail(previous: GameSnapshot | null, raw: GameSnapshot | null): TrailEntry[] {
    const { trail } = this.#state;
    const before = previous?.bench;
    const after = raw?.bench;
    if (!after) return trail;
    if (!before || after.done < before.done || !same(before.bench, after.bench)) return trail.length === 0 ? trail : [];
    if (this.#blind) return trail;
    const finished = after.done - before.done;
    if (finished === 0) return trail;
    const succeeded = after.succeeded - before.succeeded;
    return [...trail, ...Array.from({ length: finished }, (_, index) => ({ step: before.step, success: index < succeeded }))];
  }

  #tell(news: News): void {
    this.news.push(news);
    for (const reader of this.#readers) reader(news);
  }

  #merged(): GameSnapshot | null {
    let snapshot = this.#raw;
    if (snapshot) for (const { section, value } of this.#pending.values()) snapshot = section.write(snapshot, value);
    return replaceEqualDeep(this.#state.snapshot, snapshot);
  }

  #publish(change: Partial<LiveState>): void {
    this.#state = { ...this.#state, ...change };
    for (const listener of this.#listeners) listener();
  }
}

/** Un journal et ce qui vient de s'y écrire. */
function written(known: readonly LogLine[], { reset, lines }: { reset: boolean; lines: LogLine[] }): LogLine[] {
  return (reset ? lines : [...known, ...lines]).slice(-LOG_LINES);
}

export function same(a: unknown, b: unknown): boolean {
  return replaceEqualDeep(a, b) === a;
}

function without(record: Readonly<Record<string, string>>, key: string): Readonly<Record<string, string>> {
  if (!(key in record)) return record;
  const { [key]: _, ...rest } = record;
  return rest;
}
