import { expect, it } from "vitest";

import { BOT } from "../test/world";
import { bind, conflicts, keyName, mouseBinding, unbind } from "./keys";

it("écrit une touche comme elle est imprimée sur ce clavier", () => {
  expect(keyName("KeyW")).toBe("W");
  expect(keyName("KeyW", new Map([["KeyW", "z"]]))).toBe("Z");
  expect(keyName("Digit1", new Map([["Digit1", "&"]]))).toBe("&");
  expect(keyName("CapsLock", new Map())).toBe("Verr. Maj");
  expect(keyName("MouseBack")).toBe("Souris, précédent");
});

it("nomme les boutons de la souris comme le jeu", () => {
  expect([0, 1, 2, 3, 4, 9].map(mouseBinding)).toEqual(["MouseLeft", "MouseMiddle", "MouseRight", "MouseBack", "MouseForward", null]);
});

it("remplace une touche, en ajoute une, sans jamais la mettre deux fois", () => {
  const bindings = { jump: ["Space", "KeyN"] };
  expect(bind(bindings, "jump", "KeyB", "Space")).toEqual({ jump: ["KeyB", "KeyN"] });
  expect(bind(bindings, "jump", "KeyB", null)).toEqual({ jump: ["Space", "KeyN", "KeyB"] });
  expect(bind(bindings, "jump", "KeyN", "Space")).toEqual({ jump: ["KeyN"] });
  expect(unbind(bindings, "jump", "Space")).toEqual({ jump: ["KeyN"] });
});

it("signale une touche qui fait deux choses, réglages du bot compris", () => {
  expect(conflicts({ jump: ["Space"], reload: ["KeyR"] }, BOT)).toEqual([]);
  expect(conflicts({ jump: ["KeyR"], reload: ["KeyR"] }, null)).toEqual([{ key: "KeyR", uses: ["Sauter", "Recharger"] }]);
  expect(conflicts({ reload: ["KeyV"] }, BOT)).toEqual([{ key: "KeyV", uses: ["Recharger", "Anticiper (Tireur)"] }]);
});
