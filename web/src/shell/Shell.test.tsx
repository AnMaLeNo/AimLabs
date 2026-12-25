import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Route, Routes, useLocation } from "react-router";
import { describe, expect, it, vi } from "vitest";

import { RequestError } from "../api/http";
import type { GameSnapshot, LabInfo } from "../api/types";
import { DEFAULTS } from "../domain/bench";
import { BOT, fakeLive, GAME, LAB, run, serve, show } from "../test/world";
import { NumberField } from "../ui/NumberField";
import { Shell } from "./Shell";

function Page() {
  return (
    <>
      <p>page {useLocation().pathname}</p>
      <NumberField label="Sensibilité" value={0.5} min={0} max={10} step={0.05} onChange={() => {}} />
      <button type="button">ailleurs</button>
    </>
  );
}

function open({ path = "/reglages", lab = {}, snapshot = GAME }: { path?: string; lab?: Partial<LabInfo>; snapshot?: GameSnapshot } = {}) {
  const asked = serve({ "GET /api/lab": { ...LAB, ...lab }, "GET /api/runs": [], "POST /api/game": null });
  const world = fakeLive();
  show(
    <Routes>
      <Route element={<Shell />}>
        <Route path="*" element={<Page />} />
      </Route>
    </Routes>,
    world.live,
    path,
  );
  act(() => world.say(snapshot));
  return { ...world, asked, user: userEvent.setup() };
}

const bench = { bench: DEFAULTS.crossing, player: "bot", progress: 0.4, remainingSeconds: 60, step: { kind: "settling" }, done: 10, succeeded: 7 } as const;

describe("les chiffres mènent aux pages", () => {
  it("de partout", async () => {
    const { user } = open();
    await user.keyboard("[Digit3]");
    expect(screen.getByText("page /resultats")).toBeVisible();
  });

  it("sauf quand on tape un nombre dans un champ, à côté, ou juste après l'avoir quitté", async () => {
    const { user } = open();
    const field = screen.getByRole("spinbutton", { name: "Sensibilité" });
    await user.click(field);
    await user.keyboard("[Digit3]");
    await user.tab();
    await user.keyboard("[Digit3]");
    expect(screen.getByText("page /reglages")).toBeVisible();

    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue({ left: 100, right: 220, top: 50, bottom: 80 } as DOMRect);
    fireEvent.click(screen.getByText("page /reglages"), { clientX: 230, clientY: 60 });
    await user.keyboard("[Digit0][Comma][Digit3][Digit5]");
    expect(screen.getByText("page /reglages")).toBeVisible();
  });

  it("et de nouveau dès qu'on a cliqué franchement ailleurs", async () => {
    const { user } = open();
    await user.click(screen.getByRole("spinbutton", { name: "Sensibilité" }));
    await user.click(screen.getByRole("button", { name: "ailleurs" }));
    await user.keyboard("[Digit3]");
    expect(screen.getByText("page /resultats")).toBeVisible();
  });
});

it("dans la fenêtre du jeu, Échap reprend toujours, même si la page croit encore qu'on joue", async () => {
  const { asked, user } = open({ lab: { embedded: true }, snapshot: { ...GAME, playing: true } });
  await screen.findByRole("button", { name: "Quitter" });
  await user.keyboard("{Escape}");
  await waitFor(() => expect(asked.at(-1)?.body).toEqual({ do: "resume" }));
});

describe("ce qui survient se loge dans la barre", () => {
  it("un nouveau résultat s'y annonce, et l'avoir ouvert suffit à l'effacer", async () => {
    const { live, user } = open();
    act(() => live.receive({ kind: "runSaved", run: run({ id: "neuf", startedAt: 20 }) }));
    await user.click(screen.getByRole("link", { name: /^Traversée : 40,0/ }));
    expect(screen.getByText("page /resultats/neuf")).toBeVisible();
    await user.keyboard("[Digit1]");
    expect(screen.queryByRole("link", { name: /40,0/ })).not.toBeInTheDocument();
  });

  it("une épreuve s'y suit et s'y arrête, sauf sur sa page, qui le permet déjà", async () => {
    const { asked, user } = open({ snapshot: { ...GAME, playing: true, bot: BOT, bench } });
    await user.click(screen.getByRole("button", { name: /Arrêter/ }));
    await waitFor(() => expect(asked.at(-1)?.body).toEqual({ do: "stopBench" }));
    await user.click(screen.getByRole("link", { name: /Traversée 40/ }));
    expect(screen.getByText("page /epreuves")).toBeVisible();
    expect(screen.queryByRole("button", { name: /Arrêter/ })).not.toBeInTheDocument();
  });

  it("une épreuve qu'on passe à la souris se reprend quand le jeu est en pause", async () => {
    const aimed = { ...bench, bench: DEFAULTS.aim, player: "human" } as const;
    const { asked, say, user } = open({ path: "/epreuves", snapshot: { ...GAME, playing: false, bench: aimed } });
    await user.click(screen.getByRole("button", { name: "Reprendre" }));
    await waitFor(() => expect(asked.at(-1)?.body).toEqual({ do: "resume" }));
    act(() => say({ ...GAME, playing: true, bench: aimed }));
    expect(screen.queryByRole("button", { name: /Reprendre|pause/ })).not.toBeInTheDocument();
  });

  it("une épreuve qui s'arrête toute seule sans rien laisser le dit, celle qu'on arrête non", async () => {
    const stopped = { at: 5, bench: DEFAULTS.crossing, player: "bot", why: { kind: "modelMissing", why: "Fichier abîmé." }, run: null } as const;
    const { say, user } = open({ snapshot: { ...GAME, stopped: { ...stopped, why: { kind: "stopped" } } } });
    expect(screen.queryByTitle("Voir pourquoi")).not.toBeInTheDocument();
    act(() => say({ ...GAME, stopped }));
    await user.click(screen.getByRole("link", { name: "Traversée : modèle manquant" }));
    expect(screen.getByText("page /epreuves")).toBeVisible();
    await user.keyboard("[Digit1]");
    expect(screen.queryByTitle("Voir pourquoi")).not.toBeInTheDocument();
    // Son résultat partiel l'annonce déjà.
    act(() => say({ ...GAME, stopped: { ...stopped, at: 9, run: "partiel" } }));
    expect(screen.queryByTitle("Voir pourquoi")).not.toBeInTheDocument();
  });
});

it("un avis du labo se lit sur toutes les pages, tel quel, jusqu'à ce qu'on le ferme", async () => {
  const { live, user } = open();
  act(() => live.receive({ kind: "notice", text: "Les résultats ne s'enregistrent plus." }));
  await user.keyboard("[Digit3]");
  expect(screen.getByRole("alert")).toHaveTextContent("Les résultats ne s'enregistrent plus.");
  await user.click(screen.getByRole("button", { name: "Fermer cet avis" }));
  expect(screen.getByRole("alert")).toBeEmptyDOMElement();
});

it("quand le code change, la page déjà ouverte le demande au lieu d'annoncer une panne", async () => {
  const { live, sockets } = open();
  expect(await screen.findByText("page /reglages")).toBeVisible();
  serve({ "GET /api/lab": new RequestError("Le code a changé : entre le nouveau, que le jeu affiche dans ses réglages.", 401) });
  act(() => {
    live.start();
    sockets.at(-1)?.onclose?.();
  });
  expect(await screen.findByRole("textbox", { name: "Code" })).toBeVisible();
  expect(screen.getByText(/^Le code a changé/)).toBeVisible();
  expect(screen.queryByText(/ne répond plus/)).not.toBeInTheDocument();
});
