import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Link, Route, Routes } from "react-router";
import { expect, it } from "vitest";

import { fakeLive, LAB, run, serve, show } from "../../test/world";
import { ResultsPage } from "./ResultsPage";

function open(path = "/resultats") {
  serve({ "GET /api/lab": LAB, "GET /api/runs": [run({ id: "neuf", startedAt: 30 }), run({ id: "vieux", startedAt: 20, headline: { value: 30, unit: "metresPerSecond" } })] });
  show(
    <Routes>
      <Route path="/resultats" element={<ResultsPage />} />
      <Route path="/resultats/:id" element={<Link to="/resultats">Résultats</Link>} />
    </Routes>,
    fakeLive().live,
    path,
  );
  return userEvent.setup();
}

it("au retour d'un résultat, la liste est telle qu'on l'avait laissée : par date, cases cochées", async () => {
  const user = open();
  await user.click(await screen.findByRole("radio", { name: "Par date" }));
  await user.click(screen.getAllByRole("checkbox")[1]!);
  await user.click(screen.getAllByRole("link", { name: /Tireur/ })[0]!);
  await user.click(screen.getByRole("link", { name: "Résultats" }));
  expect(await screen.findByRole("radio", { name: "Par date" })).toBeChecked();
  expect(screen.getAllByRole("checkbox")[1]).toBeChecked();
  expect(screen.getByText(/1 résultat choisi/)).toBeVisible();
});

it("ne compte pas une case dont le résultat a été supprimé", async () => {
  open("/resultats?vue=date&choix=vieux,disparu");
  expect(await screen.findByText(/1 résultat choisi/)).toBeVisible();
  expect(screen.queryByRole("link", { name: "Comparer" })).not.toBeInTheDocument();
});

it("dans le classement, toute la ligne d'un bot mène à son dernier résultat", async () => {
  open();
  const row = (await screen.findAllByRole("listitem"))[0]!;
  const [name, ...dots] = within(row).getAllByRole("link");
  expect(name).toHaveTextContent("Tireur 0.3.0");
  expect(name).toHaveAttribute("href", "/resultats/neuf");
  expect(dots.map((dot) => dot.getAttribute("href"))).toEqual(["/resultats/neuf", "/resultats/vieux"]);
});
