import { readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, it } from "vitest";

import { originalBindings } from "../src/domain/keys.ts";

it("les touches d'origine de l'interface sont celles du jeu", () => {
  const source = readFileSync(join(import.meta.dirname, "../../crates/core/src/settings.rs"), "utf8");
  const written = [...source.matchAll(/binding\(Action::(\w)(\w+), &\[(.*?)\]\)/g)].map(([, first = "", rest = "", keys = ""]) => [first.toLowerCase() + rest, JSON.parse(`[${keys}]`)]);
  expect(Object.fromEntries(written)).toEqual(originalBindings());
});
