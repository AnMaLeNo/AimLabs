import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { BOT, fakeLive, GAME, LAB, run, session } from "../test/world";
import { DEFAULTS } from "../domain/bench";
import { RequestError } from "./http";
import { armed, botParam, sections } from "./sections";
import type { BenchSnapshot, GameSnapshot } from "./types";

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

const settle = () => vi.advanceTimersByTimeAsync(0);

describe("la connexion", () => {
  it("se refait toute seule, de moins en moins souvent, et repart vite une fois revenue", async () => {
    const { live, sockets } = fakeLive();
    const speak = (index: number) => sockets[index]?.onmessage?.({ data: JSON.stringify({ kind: "lab", info: LAB }) });
    live.start();
    expect(live.getState().connection).toBe("connecting");
    speak(0);
    expect(live.getState().connection).toBe("open");

    sockets[0]?.onclose?.();
    expect(live.getState().connection).toBe("lost");
    await vi.advanceTimersByTimeAsync(499);
    expect(sockets).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(1);
    expect(sockets).toHaveLength(2);

    sockets[1]?.onclose?.();
    await vi.advanceTimersByTimeAsync(999);
    expect(sockets).toHaveLength(2);
    await vi.advanceTimersByTimeAsync(1);
    expect(sockets).toHaveLength(3);

    speak(2);
    expect(live.getState().connection).toBe("open");
    sockets[2]?.onclose?.();
    await vi.advanceTimersByTimeAsync(500);
    expect(sockets).toHaveLength(4);
  });

  it("garde ce qu'on savait pendant la coupure", () => {
    const { live, sockets, say } = fakeLive();
    live.start();
    say(GAME);
    sockets[0]?.onclose?.();
    expect(live.getState()).toMatchObject({ connection: "lost", ready: true, snapshot: GAME });
  });

  it("ne se refait pas quand c'est la page qui l'a fermée", async () => {
    const { live, sockets } = fakeLive();
    live.start();
    live.stop();
    await vi.advanceTimersByTimeAsync(10_000);
    expect(sockets).toHaveLength(1);
  });
});

describe("le direct", () => {
  it("garde les avis jusqu'à ce qu'on les ferme, même le même texte deux fois", () => {
    const { live } = fakeLive();
    const texts = () => live.getState().notices.map(({ text }) => text);
    for (const text of ["plein", "abîmé", "plein"]) live.receive({ kind: "notice", text });
    expect(texts()).toEqual(["plein", "abîmé", "plein"]);
    live.dismiss(live.getState().notices[0]?.id ?? -1);
    expect(texts()).toEqual(["abîmé", "plein"]);
  });

  it("suit le journal de l'entraînement à part de celui du bot", () => {
    const { live } = fakeLive();
    const line = (text: string) => ({ from: "output" as const, text });
    live.receive({ kind: "botLog", reset: true, lines: [line("bot")] });
    live.receive({ kind: "trainingLog", reset: true, lines: [line("un")] });
    live.receive({ kind: "trainingLog", reset: false, lines: [line("deux")] });
    expect(live.getState().trainingLog.map(({ text }) => text)).toEqual(["un", "deux"]);
    live.receive({ kind: "trainingLog", reset: true, lines: [line("neuf")] });
    expect(live.getState().trainingLog.map(({ text }) => text)).toEqual(["neuf"]);
    expect(live.getState().log.map(({ text }) => text)).toEqual(["bot"]);
  });

  it("ne change que ce qui a changé : le reste garde ses objets", () => {
    const { live, say } = fakeLive();
    say(GAME);
    const before = live.getState().snapshot;
    say(structuredClone({ ...GAME, fps: 380 }));
    const after = live.getState().snapshot;
    expect(after?.fps).toBe(380);
    expect(after?.settings).toBe(before?.settings);
  });

  it("suit les adresses du labo, qui changent quand on l'ouvre au réseau", () => {
    const { live } = fakeLive();
    live.receive({ kind: "lab", info: LAB });
    live.receive({ kind: "lab", info: { ...LAB, remoteUrls: ["http://192.168.1.10:4646/?code=x"] } });
    expect(live.getState().lab).toEqual({ ...LAB, remoteUrls: ["http://192.168.1.10:4646/?code=x"] });
  });

  it("annonce chaque nouvelle, même quand elles se suivent de près", () => {
    const { live } = fakeLive();
    const heard: string[] = [];
    const stop = live.onNews((news) => heard.push(news.kind === "runSaved" ? news.run.id : news.session.id));
    live.receive({ kind: "sessionSaved", session: session({ id: "a" }) });
    live.receive({ kind: "sessionSaved", session: session({ id: "b" }) });
    live.receive({ kind: "runSaved", run: run({ id: "c" }) });
    stop();
    live.receive({ kind: "sessionSaved", session: session({ id: "d" }) });
    expect(heard).toEqual(["a", "b", "c"]);
  });

  it("apprend de la liste un résultat enregistré pendant qu'il se taisait", () => {
    const { live } = fakeLive();
    const older = run({ id: "avant", startedAt: 10 });
    live.noteRuns([older]);
    expect(live.getState().lastRun).toBeNull();
    const newer = run({ id: "pendant", startedAt: 20 });
    live.noteRuns([newer, older]);
    expect(live.getState().lastRun?.id).toBe("pendant");
    live.receive({ kind: "runSaved", run: run({ id: "annoncé", startedAt: 30 }) });
    live.noteRuns([run({ id: "annoncé", startedAt: 30 }), newer, older]);
    expect(live.getState().lastRun?.id).toBe("annoncé");
  });

  it("ajoute au journal, ou le reprend de zéro", () => {
    const { live } = fakeLive();
    const line = (text: string) => ({ from: "output" as const, text });
    live.receive({ kind: "botLog", reset: true, lines: [line("a")] });
    live.receive({ kind: "botLog", reset: false, lines: [line("b")] });
    expect(live.getState().log.map(({ text }) => text)).toEqual(["a", "b"]);
    live.receive({ kind: "botLog", reset: true, lines: [line("c")] });
    expect(live.getState().log.map(({ text }) => text)).toEqual(["c"]);
  });

  it("reconstitue les essais d'une épreuve d'après ses compteurs", () => {
    const { live, say } = fakeLive();
    const step = (speed: number) => ({ kind: "crossing", height: "chest", distance: 10, speed }) as const;
    const bench = (done: number, succeeded: number, speed: number): GameSnapshot => {
      const running: BenchSnapshot = { bench: DEFAULTS.crossing, player: "bot", progress: 0, remainingSeconds: null, step: step(speed), done, succeeded };
      return { ...GAME, bench: running };
    };
    say(GAME);
    say(bench(0, 0, 3));
    say(bench(0, 0, 3));
    say(bench(1, 1, 6));
    say(bench(2, 1, 5));
    expect(live.getState().trail).toEqual([
      { step: step(3), success: true },
      { step: step(6), success: false },
    ]);
    say(GAME);
    expect(live.getState().trail).toHaveLength(2);
    say(bench(0, 0, 3));
    expect(live.getState().trail).toEqual([]);
  });

  it("n'attribue à aucun essai ce qui s'est passé pendant une coupure", () => {
    const { live, say } = fakeLive();
    const bench = (done: number, succeeded: number): GameSnapshot => ({
      ...GAME,
      bench: { bench: DEFAULTS.crossing, player: "bot", progress: 0, remainingSeconds: null, step: { kind: "crossing", height: "chest", distance: 10, speed: 3 }, done, succeeded },
    });
    live.start();
    say(bench(0, 0));
    say(bench(1, 1));
    live.stop();
    live.start();
    say(bench(9, 5));
    expect(live.getState().trail).toHaveLength(1);
    say(bench(10, 6));
    expect(live.getState().trail).toHaveLength(2);
  });
});

describe("un réglage demandé au jeu", () => {
  const farther = { ...GAME.settings.range, distance: 20 };
  const distance = (live: ReturnType<typeof fakeLive>["live"]) => live.getState().snapshot?.settings.range.distance;

  it("se voit tout de suite, et tient pendant que le jeu montre encore l'ancien", async () => {
    const { live, say, sent } = fakeLive();
    say(GAME);
    live.change(sections.range, farther);
    expect(distance(live)).toBe(20);
    expect(sent).toHaveBeenCalledWith({ do: "setRange", with: farther });
    await settle();
    say(GAME);
    expect(distance(live)).toBe(20);
    say({ ...GAME, settings: { ...GAME.settings, range: farther } });
    say(GAME);
    expect(distance(live)).toBe(10);
  });

  it("revient à ce que dit le jeu s'il le refuse, avec la raison", async () => {
    const { live, say } = fakeLive(() => Promise.reject(new RequestError("Une épreuve est en cours.", 409)));
    say(GAME);
    live.change(sections.range, farther);
    expect(distance(live)).toBe(20);
    await settle();
    expect(distance(live)).toBe(10);
    expect(live.getState().refusals).toEqual({ range: "Une épreuve est en cours." });
    live.change(sections.range, farther);
    expect(live.getState().refusals).toEqual({});
  });

  it("oublie un refus quand ce qui l'a causé est passé : la coupure, ou l'épreuve", async () => {
    const { live, say, sockets } = fakeLive(() => Promise.reject(new RequestError("Le labo ne répond pas.", null)));
    const refused = async () => {
      live.change(sections.range, farther);
      await settle();
      expect(live.getState().refusals).toHaveProperty("range");
    };
    live.start();
    say(GAME);
    await refused();
    sockets[0]?.onclose?.();
    live.start();
    say(GAME);
    expect(live.getState().refusals).toEqual({});

    say({ ...GAME, bench: { bench: DEFAULTS.crossing, player: "bot", progress: 0, remainingSeconds: null, step: { kind: "settling" }, done: 0, succeeded: 0 } });
    await refused();
    say(GAME);
    expect(live.getState().refusals).toEqual({});
  });

  it("cède au bout d'une seconde si le jeu a accepté mais décidé autre chose", async () => {
    const { live, say } = fakeLive();
    say(GAME);
    live.change(sections.range, { ...farther, distance: 500 });
    await settle();
    const clamped = { ...GAME, settings: { ...GAME.settings, range: { ...farther, distance: 60 } } };
    say(clamped);
    expect(distance(live)).toBe(500);
    await vi.advanceTimersByTimeAsync(1100);
    say(clamped);
    expect(distance(live)).toBe(60);
  });

  it("n'envoie que la dernière valeur d'un curseur qu'on tire", async () => {
    const waiting: (() => void)[] = [];
    const { live, say, sent } = fakeLive(() => new Promise((resolve) => waiting.push(resolve)));
    say({ ...GAME, bot: BOT });
    const confidence = botParam("confidence");
    for (const value of [0.55, 0.6, 0.65, 0.7]) live.change(confidence, value);
    expect(sent).toHaveBeenCalledTimes(1);
    waiting[0]?.();
    await vi.advanceTimersByTimeAsync(60);
    expect(sent).toHaveBeenCalledTimes(2);
    expect(sent).toHaveBeenLastCalledWith({ do: "setBotParam", with: { id: "confidence", value: 0.7 } });
    expect(live.getState().snapshot?.bot?.values["confidence"]).toBe(0.7);
  });

  it("n'invente pas de bot quand il se déconnecte pendant la demande", () => {
    const { live, say } = fakeLive();
    say({ ...GAME, bot: BOT });
    live.change(armed, false);
    expect(live.getState().snapshot?.bot?.armed).toBe(false);
    say(GAME);
    expect(live.getState().snapshot?.bot).toBeNull();
  });
});
