import { act, screen, waitFor } from "@testing-library/react";
import { expect, it } from "vitest";

import { fakeLive, LAB, run, serve, session, show } from "../test/world";
import { useKeptUpToDate, useLab, useReference, useRuns, useSession, useSessions } from "./hooks";
import type { RunSummary } from "./types";

/** Une page qui montre tout ce que le labo garde, et ses adresses. */
function Page() {
  useKeptUpToDate();
  useReference();
  useSession("p");
  return (
    <>
      <p>résultats : {useRuns().data?.map(({ id }) => id).join(" ")}</p>
      <p>parties : {useSessions().data?.map(({ id, score }) => `${id}=${score}`).join(" ")}</p>
      <p>adresses : {useLab()?.remoteUrls.join(" ")}</p>
    </>
  );
}

function open(answers: Record<string, unknown> = {}) {
  const asked = serve({
    "GET /api/lab": LAB,
    "GET /api/runs": [run({ id: "ancien", startedAt: 10 })],
    "GET /api/sessions": [session({ id: "p", startedAt: 10, score: 90 })],
    "GET /api/sessions/p": {},
    "GET /api/reference": {},
    ...answers,
  });
  const world = fakeLive();
  show(<Page />, world.live);
  const times = (path: string) => asked.filter((one) => one.path === path).length;
  return { ...world, asked, times };
}

it("range une nouveauté à sa place sans relire la liste ; une partie fait relire son rapport et la référence", async () => {
  const { live, times } = open();
  await screen.findByText("parties : p=90");
  const before = { list: times("/api/sessions"), report: times("/api/sessions/p"), reference: times("/api/reference") };
  // La première parole du labo ouvre le direct : tout est relu une fois.
  act(() => live.receive({ kind: "lab", info: LAB }));
  await waitFor(() => expect(times("/api/sessions")).toBe(before.list + 1));

  act(() => live.receive({ kind: "sessionSaved", session: session({ id: "neuve", startedAt: 20, score: 40 }) }));
  act(() => live.receive({ kind: "sessionSaved", session: session({ id: "p", startedAt: 10, score: 75 }) }));
  act(() => live.receive({ kind: "runSaved", run: run({ id: "neuf", startedAt: 20 }) }));
  expect(await screen.findByText("parties : neuve=40 p=75")).toBeVisible();
  expect(screen.getByText("résultats : neuf ancien")).toBeVisible();
  expect(times("/api/sessions")).toBe(before.list + 1);
  await waitFor(() => expect(times("/api/sessions/p")).toBeGreaterThan(before.report + 1));
  expect(times("/api/reference")).toBeGreaterThan(before.reference + 1);
});

it("une liste partie juste avant une nouvelle ne l'efface pas", async () => {
  const waiting: ((runs: RunSummary[]) => void)[] = [];
  const { live } = open({ "GET /api/runs": () => new Promise((resolve) => waiting.push(resolve)) });
  await waitFor(() => expect(waiting).toHaveLength(1));
  act(() => live.receive({ kind: "runSaved", run: run({ id: "neuf", startedAt: 20 }) }));
  // Le direct s'ouvre : la liste est redemandée, et la première réponse n'intéresse plus personne.
  await waitFor(() => expect(waiting).toHaveLength(2));
  act(() => live.receive({ kind: "runSaved", run: run({ id: "encore", startedAt: 30 }) }));
  waiting[1]?.([run({ id: "neuf", startedAt: 20 }), run({ id: "ancien", startedAt: 10 })]);
  expect(await screen.findByText("résultats : encore neuf ancien")).toBeVisible();
});

it("relit ce qui est gardé après une coupure : ce qui a été annoncé entre-temps ne se répète pas", async () => {
  const { live, sockets, times } = open();
  live.start();
  const speak = (index: number) => act(() => sockets[index]?.onmessage?.({ data: JSON.stringify({ kind: "lab", info: { ...LAB, remoteUrls: ["ici"] } }) }));
  speak(0);
  expect(await screen.findByText("adresses : ici")).toBeVisible();
  await screen.findByText("parties : p=90");
  const before = times("/api/sessions");
  act(() => sockets[0]?.onclose?.());
  live.start();
  speak(1);
  await waitFor(() => expect(times("/api/sessions")).toBe(before + 1));
});
