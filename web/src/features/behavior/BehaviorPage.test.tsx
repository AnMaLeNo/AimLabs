import { act, screen, waitFor, within } from "@testing-library/react";
import { Route, Routes } from "react-router";
import { expect, it } from "vitest";

import { useKeptUpToDate } from "../../api/hooks";
import type { BehaviorReport, SessionSummary } from "../../api/types";
import { fakeLive, GAME, LAB, serve, session, show } from "../../test/world";
import { BehaviorPage } from "./BehaviorPage";

const report = (own: SessionSummary): BehaviorReport => ({
  session: own,
  reactions: { appearances: 0, hit: 0, prefired: 0, delaysMs: [], impossible: 0, doubtful: 0, score: null },
  measures: [],
  likeness: null,
});

function Page() {
  useKeptUpToDate();
  return (
    <Routes>
      <Route path="/comportement/:id?" element={<BehaviorPage />} />
    </Routes>
  );
}

function open(sessions: SessionSummary[], path = "/comportement") {
  const reports = Object.fromEntries(sessions.map((own) => [`GET /api/sessions/${own.id}`, report(own)]));
  serve({ "GET /api/lab": LAB, "GET /api/runs": [], "GET /api/sessions": sessions, "GET /api/reference": { sessions: [], windows: 0, measures: {} }, ...reports });
  const world = fakeLive();
  show(<Page />, world.live, path);
  act(() => world.say(GAME));
  return world;
}

const finished = session({ id: "finie", startedAt: 10, shots: 40 });
const ongoing = session({ id: "encours", startedAt: 20, shots: 7, score: null, ongoing: true });

it("une partie qui s'enregistre se voit dans la liste, mais n'est ni une référence ni à supprimer", async () => {
  open([ongoing, finished], "/comportement/encours");
  expect(await screen.findByText(/Cette partie s’enregistre encore/)).toBeVisible();
  expect(screen.queryByRole("button", { name: "Supprimer" })).not.toBeInTheDocument();
  const [first, second] = screen.getAllByRole("listitem");
  expect(within(first!).getByText("en cours")).toBeVisible();
  expect(within(first!).queryByRole("checkbox")).not.toBeInTheDocument();
  expect(within(second!).getByRole("checkbox")).toBeEnabled();
});

it("ouvre la dernière partie finie, et une nouvelle ne prend pas sa place pendant qu'on la lit", async () => {
  const { live } = open([finished]);
  expect(await screen.findByText(/40 tirs/)).toBeVisible();
  act(() => live.receive({ kind: "sessionSaved", session: ongoing }));
  expect(await screen.findByText("en cours")).toBeVisible();
  act(() => live.receive({ kind: "sessionSaved", session: { ...ongoing, ongoing: false } }));
  await waitFor(() => expect(screen.queryByText("en cours")).not.toBeInTheDocument());
  expect(screen.getByText(/40 tirs/)).toBeVisible();
});

it("une partie de la référence ne se propose pas à la suppression : le labo la refuserait", async () => {
  open([{ ...finished, inReference: true }]);
  expect(await screen.findByText(/Décoche-la de la référence/)).toBeVisible();
  expect(screen.queryByRole("button", { name: "Supprimer" })).not.toBeInTheDocument();
});
