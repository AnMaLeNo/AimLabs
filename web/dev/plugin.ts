import type { IncomingMessage, ServerResponse } from "node:http";

import type { Plugin } from "vite";
import { WebSocket, WebSocketServer } from "ws";

import type { BenchConfig, GameCommand, LiveMessage, NewBot, ReferenceChoice, TrainingRequest } from "../src/api/types.ts";
import { FakeLab, Refused, type Scenario, SCENARIOS } from "./lab.ts";
import { drawVision } from "./vision.ts";

const EMBEDDED = "aimlabs-embedded";
const isEmbedded = (request: IncomingMessage) => request.headers.cookie?.includes(EMBEDDED) ?? false;

/**
 * Un faux labo, le temps du développement : la même API que le vrai, des données plausibles et vivantes. Il ne part
 * jamais dans la version construite.
 *
 * `POST /api/faux/<situation>` le met dans un état donné (`SCENARIOS`). Comme pour le vrai, ouvrir `/?embedded` fait
 * croire à la page qu'elle est dans la fenêtre du jeu.
 */
export function fakeLab(): Plugin {
  return {
    name: "aimlabs-faux-labo",
    apply: "serve",
    configureServer(server) {
      if (process.env.VITEST) return;
      /** Ceux qui suivent le direct, et s'ils sont dans la fenêtre du jeu. */
      const live = new Map<WebSocket, boolean>();
      const vision = new Set<WebSocket>();
      const broadcast = (message: LiveMessage) => {
        for (const [socket, embedded] of live) socket.send(JSON.stringify(message.kind === "lab" ? { ...message, info: { ...message.info, embedded } } : message));
      };
      const lab = new FakeLab(broadcast);

      const ticking = setInterval(() => lab.scenario !== "coupe" && lab.tick(), 100);
      const started = Date.now();
      const looking = setInterval(() => {
        const seen = lab.vision;
        if (!seen || vision.size === 0) return;
        const frame = drawVision(seen.range, (Date.now() - started) / 1000, seen.side, 1080, seen.armed);
        for (const socket of vision) if (socket.bufferedAmount === 0) socket.send(frame);
      }, 66);

      const sockets = new WebSocketServer({ noServer: true });
      server.httpServer?.on("upgrade", (request, socket, head) => {
        const path = request.url?.split("?")[0];
        if (path !== "/api/live" && path !== "/api/vision") return;
        if (lab.scenario === "coupe" || lab.scenario === "code") {
          socket.destroy();
          return;
        }
        sockets.handleUpgrade(request, socket, head, (opened) => {
          if (path === "/api/vision") {
            vision.add(opened);
            opened.on("close", () => vision.delete(opened));
            return;
          }
          const embedded = isEmbedded(request);
          live.set(opened, embedded);
          opened.on("close", () => live.delete(opened));
          for (const message of lab.greeting(embedded)) opened.send(JSON.stringify(message));
        });
      });
      server.httpServer?.on("close", () => {
        clearInterval(ticking);
        clearInterval(looking);
      });

      server.middlewares.use((request, response, next) => {
        if (request.url !== "/?embedded") return next();
        response.writeHead(303, { location: "/", "set-cookie": `${EMBEDDED}=1; Path=/; HttpOnly; SameSite=Lax` });
        response.end();
      });
      server.middlewares.use("/api", (request, response) => {
        // Un labo arrêté ne répond pas une erreur : il ne répond pas.
        if (lab.scenario === "coupe" && !request.url?.startsWith("/faux")) return void request.socket.destroy();
        void answer(lab, request, (scenario) => {
          if (scenario === "coupe") for (const socket of [...live.keys(), ...vision]) socket.terminate();
        })
          .then((body) => send(response, 200, body))
          .catch((error: unknown) => send(response, error instanceof Refused ? error.status : 500, { message: error instanceof Error ? error.message : String(error) }));
      });
    },
  };
}

function send(response: ServerResponse, status: number, body: unknown): void {
  response.writeHead(status, { "content-type": "application/json" });
  response.end(body === undefined ? "" : JSON.stringify(body));
}

async function answer(lab: FakeLab, request: IncomingMessage, changed: (scenario: Scenario) => void): Promise<unknown> {
  const { method = "GET", url = "/" } = request;
  const path = decodeURIComponent(url.split("?")[0] ?? "/");
  const [, first = "", second = "", third = ""] = path.split("/");
  const body = await read(request);

  if (first === "faux") {
    const scenario = SCENARIOS.find((name) => name === second);
    if (!scenario) throw new Refused(`Situations : ${SCENARIOS.join(", ")}`, 404);
    lab.play(scenario);
    changed(scenario);
    return undefined;
  }
  if (lab.scenario === "code") throw new Refused("Il faut le code affiché par le jeu.", 401);

  switch (`${method} /${first}`) {
    case "GET /lab":
      return lab.info(isEmbedded(request));
    case "POST /lab":
      return lab.renewCode();
    case "POST /game":
      return lab.command(body as GameCommand);
    case "POST /bench":
      return lab.plan(body as BenchConfig);
    case "POST /bots":
      return second === "" ? lab.create((body as NewBot).name) : second === "stop" ? lab.stop() : lab.start(second);
    case "GET /runs":
      return second ? lab.run(second) : lab.runs();
    case "DELETE /runs":
      return lab.deleteRun(second);
    case "GET /sessions":
      return second ? lab.session(second) : lab.sessions();
    case "DELETE /sessions":
      return lab.deleteSession(second);
    case "GET /reference":
      return lab.reference();
    case "PUT /reference":
      return lab.chooseReference((body as ReferenceChoice).sessions);
    case "GET /detector":
      return lab.detector();
    case "POST /detector":
      return lab.train(body as TrainingRequest);
    case "DELETE /detector":
      return second === "training" ? lab.stopTraining() : lab.deleteModel(third);
    default:
      throw new Refused(`Adresse inconnue : ${method} /api${path}`, 404);
  }
}

async function read(request: IncomingMessage): Promise<unknown> {
  let text = "";
  for await (const chunk of request) text += String(chunk);
  return text === "" ? undefined : JSON.parse(text);
}
