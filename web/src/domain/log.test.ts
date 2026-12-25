import { describe, expect, it } from "vitest";

import type { LogLine } from "../api/types";
import { faultIn, isExcerpt } from "./log";

const lab = (text: string): LogLine => ({ from: "lab", text });
const said = (...texts: string[]): LogLine[] => texts.map((text) => ({ from: "error", text }));

describe("pourquoi un bot s'est arrêté", () => {
  it("il ne se compile pas : la première erreur, et où elle est", () => {
    const lines = [lab("$ cargo build --release -p essai"), ...said("   Compiling essai v0.1.0", "error[E0425]: cannot find value `conf` in this scope", "  --> bots/essai/src/main.rs:41:32", "error[E0308]: mismatched types", "error: could not compile `essai`"), lab("essai ne se compile pas (code 101).")];
    expect(faultIn(lines)).toEqual({ message: "cannot find value `conf` in this scope", place: "bots/essai/src/main.rs:41:32", index: 2 });
  });

  it("il panique : ce qu'il a dit, pas ce qu'avait écrit la compilation", () => {
    const lines = [lab("$ cargo build -p essai"), ...said("warning: unused variable", "    Finished `release` profile"), lab("$ cargo run -p essai"), ...said("thread 'main' (4242) panicked at bots/essai/src/main.rs:12:9:", "index out of bounds: the len is 3 but the index is 7", "note: run with `RUST_BACKTRACE=1`"), lab("essai s'est arrêté tout seul (code 101).")];
    expect(faultIn(lines)).toEqual({ message: "index out of bounds: the len is 3 but the index is 7", place: "bots/essai/src/main.rs:12:9", index: 4 });
  });

  it("il rend une erreur, ou c'est un programme en Python", () => {
    expect(faultIn([lab("$ cargo run"), ...said("Error: le jeu a refusé ce programme : message trop long")])?.message).toBe("le jeu a refusé ce programme : message trop long");
    const python = [lab("$ python3 bot.py"), ...said("Traceback (most recent call last):", '  File "/bots/python/bot.py", line 31, in <module>', "    play()", "ValueError: too many values to unpack", "")];
    expect(faultIn(python)).toMatchObject({ message: "ValueError: too many values to unpack", place: "/bots/python/bot.py:31" });
  });

  it("il n'a rien dit : ce que le labo en sait, s'il en sait plus que son code", () => {
    expect(faultIn([lab("$ cargoo run"), lab("`cargoo` est introuvable.")])?.message).toBe("`cargoo` est introuvable.");
    expect(faultIn([lab("$ cargo run"), lab("essai s'est arrêté tout seul (tué par le système).")])?.message).toContain("tué par le système");
    expect(faultIn([lab("$ cargo run"), lab("essai s'est arrêté tout seul (code 3).")])).toBeNull();
  });
});

it("ne coupe pas un extrait de code, dont les accents doivent rester sous ce qu'ils montrent", () => {
  for (const line of ["41 |     let sure = score > conf;", "   |                        ^^^^ not found", "   |", "43 +             if near {", "    ^^^^^^^^^"]) expect(isExcerpt(line)).toBe(true);
  for (const line of ["    Finished `release` profile [optimized] target(s) in 2.41s", "Error: le jeu a refusé", "  --> bots/essai/src/main.rs:41:32", "- une liste", ""]) expect(isExcerpt(line)).toBe(false);
});
