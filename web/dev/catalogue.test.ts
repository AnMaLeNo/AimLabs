import { expect, it } from "vitest";

import { SHOWCASE, weaponPlaces } from "../src/domain/plan.ts";
import { readCatalogue } from "./catalogue.ts";

it("la rangée d'armes du plan est celle que pose la scène, d'après le vrai catalogue", () => {
  const { weapons, laid } = readCatalogue();
  const places = weaponPlaces(weapons.map(({ slug }) => slug));
  expect([...places.keys()]).toEqual(laid);
  // Comme `laid_weapons` dans `crates/scene` : centrée devant le joueur, de gauche à droite.
  const left = ((laid.length - 1) / 2) * SHOWCASE.weapons.spacing;
  expect([...places.values()]).toEqual(laid.map((_, index) => expect.closeTo(index * SHOWCASE.weapons.spacing - left)));
});
