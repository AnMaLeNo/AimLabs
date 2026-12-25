import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render } from "@testing-library/react";
import type { ReactNode } from "react";
import { MemoryRouter } from "react-router";
import { vi } from "vitest";

import { LiveContext } from "../api/hooks";
import { RequestError } from "../api/http";
import { Live } from "../api/live";
import type { BotSnapshot, GameCommand, GameSnapshot, LabInfo, RunSummary, SessionSummary } from "../api/types";
import { DEFAULTS } from "../domain/bench";

export const LAB: LabInfo = {
  version: "0.1.0",
  embedded: false,
  agents: [
    { slug: "jett", name: "Jett" },
    { slug: "reyna", name: "Reyna" },
  ],
  weapons: [
    { slug: "vandal", name: "Vandal", automatic: true, shotsPerSecond: 9.75, reach: null },
    { slug: "operator", name: "Operator", automatic: false, shotsPerSecond: 0.6, reach: null },
    { slug: "melee", name: "Melee", automatic: true, shotsPerSecond: 2, reach: 1.4 },
  ],
  dataDir: "/data",
  botsDir: "/aimlabs/bots",
  remoteUrls: [],
};

export const BOT: BotSnapshot = {
  name: "Tireur",
  version: "0.3.0",
  host: "ici",
  remote: false,
  armed: true,
  region: [384, 384],
  image: [384, 384],
  params: [
    { id: "anticipate", label: "Anticiper", help: "", kind: { type: "toggle" }, default: true, key: "KeyV" },
    { id: "confidence", label: "Confiance minimale", help: "", kind: { type: "slider", min: 0, max: 1, step: 0.05, unit: "" }, default: 0.5, key: null },
  ],
  values: { anticipate: true, confidence: 0.5 },
  framesPerSecond: 400,
  latency: { capture: 2, think: 1.5, transport: 0.5, total: 4, totalP90: 5 },
  commands: 0,
  refused: 0,
};

export const GAME: GameSnapshot = {
  settings: {
    stage: "range",
    range: { target: "jett", path: "line", size: 4, speed: 2, distance: 10 },
    arena: { target: "jett", acts: [], distance: 12, seed: null },
    loadout: { agent: "jett", weapon: "vandal" },
    rules: { look: true, fire: true, vision: "native", truth: false },
    controls: { sensitivity: 1, bindings: { fire: ["MouseLeft"], reload: ["KeyR"], jump: ["Space"] } },
    display: { fullscreen: false, vsync: false, maxFps: null, crosshair: "cross" },
    network: { remoteBots: false, remoteLab: false },
    recording: false,
    botParams: {},
    window: null,
  },
  playing: false,
  place: { x: 0, z: 0, yaw: 0 },
  view: [1920, 1080],
  verticalFov: 75,
  keyboard: {},
  gpu: "",
  fps: 400,
  resting: false,
  stats: { shots: 0, hits: 0, headshots: 0, kills: 0 },
  bot: null,
  bench: null,
  stopped: null,
  recording: null,
  botAddresses: [],
};

export function run(change: Partial<RunSummary> = {}): RunSummary {
  return {
    id: "a",
    startedAt: 1_000_000,
    seconds: 200,
    player: { kind: "bot", name: "Tireur", version: "0.3.0", changed: [], remote: false },
    rules: GAME.settings.rules,
    view: [1920, 1080],
    gpu: "RTX 3080",
    fps: 400,
    bench: DEFAULTS.crossing,
    headline: { value: 40, unit: "metresPerSecond" },
    interrupted: null,
    ...change,
  };
}

export function session(change: Partial<SessionSummary> = {}): SessionSummary {
  return { id: "p", startedAt: 1_000_000, seconds: 300, stage: "arena", weapon: "vandal", bot: null, shots: 40, hits: 30, score: 90, inReference: false, ongoing: false, ...change };
}

/** Un WebSocket que le test ouvre, coupe et fait parler lui-même. */
export class FakeSocket {
  onmessage: ((event: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  close = vi.fn(() => this.onclose?.());
}

/** Un direct sans réseau : `sockets` garde chaque connexion, `command` reçoit chaque demande au jeu. */
export function fakeLive(command: (command: GameCommand) => Promise<void> = () => Promise.resolve()) {
  const sockets: FakeSocket[] = [];
  const sent = vi.fn(command);
  const live = new Live({
    open: () => {
      const socket = new FakeSocket();
      sockets.push(socket);
      return socket as unknown as WebSocket;
    },
    command: sent,
    now: () => Date.now(),
  });
  return { live, sockets, sent, say: (snapshot: GameSnapshot | null) => live.receive({ kind: "game", snapshot }) };
}

/** Répond aux demandes de la page par adresse ; tout le reste est refusé. Une fonction répond à chaque demande, quand elle veut. */
export function serve(answers: Record<string, unknown>) {
  const asked: { method: string; path: string; body: unknown }[] = [];
  vi.stubGlobal("fetch", async (path: string, { method = "GET", body }: { method?: string; body?: string } = {}) => {
    const sent: unknown = body === undefined ? undefined : JSON.parse(body);
    asked.push({ method, path, body: sent });
    const found = answers[`${method} ${path}`];
    const answer: unknown = await (typeof found === "function" ? found(sent) : found);
    if (answer instanceof RequestError) return new Response(JSON.stringify({ message: answer.message }), { status: answer.status ?? 500 });
    return answer === undefined ? new Response(JSON.stringify({ message: "inconnu" }), { status: 404 }) : new Response(JSON.stringify(answer));
  });
  return asked;
}

export function show(page: ReactNode, live: Live, path = "/") {
  const queries = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={queries}>
      <LiveContext value={live}>
        <MemoryRouter initialEntries={[path]} useTransitions={false}>{page}</MemoryRouter>
      </LiveContext>
    </QueryClientProvider>,
  );
}
