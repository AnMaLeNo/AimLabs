import { type FormEvent, useId, useState } from "react";

import { accessUrl } from "../api/http";
import { Button } from "../ui/Button";
import { CopyText } from "../ui/CopyText";
import { Empty } from "../ui/Notice";

/** Le labo n'a jamais répondu : la page n'a encore rien à montrer. */
export function Unreachable() {
  return (
    <div className="p-6 max-sm:p-4">
      <Empty title="Le labo ne répond pas">
        <p>AimLabs n’est peut-être pas lancé, ou plus à cette adresse. Dans son dossier, lance le jeu, ou le labo seul pour relire ce qui est gardé :</p>
        <CopyText name="la commande qui lance le jeu" text="cargo run --release" />
        <CopyText name="la commande qui lance le labo" text="cargo run --release -- lab" />
        <p>La page se connectera toute seule dès qu’il répondra.</p>
      </Empty>
    </div>
  );
}

/** Le code a changé pendant que la page était ouverte sur une autre machine. */
export function Locked({ reason }: { reason: string }) {
  const id = useId();
  const [code, setCode] = useState("");
  function submit(event: FormEvent) {
    event.preventDefault();
    location.assign(accessUrl(code.trim()));
  }
  return (
    <form onSubmit={submit} className="max-w-[26rem] p-6 max-sm:p-4">
      <h1 className="text-lg">Un code protège cette interface</h1>
      <p className="mt-1.5 text-ink-2">{reason} Il est aussi dans l’adresse que donne la page Réglages, sur la machine du jeu.</p>
      <label htmlFor={id} className="mt-4 mb-0.5 block text-xs text-ink-2">
        Code
      </label>
      <div className="flex gap-2">
        <input
          id={id}
          value={code}
          onChange={(event) => setCode(event.target.value)}
          autoFocus
          autoComplete="off"
          autoCapitalize="none"
          spellCheck={false}
          className="tabular h-[2.3rem] min-w-0 flex-1 rounded-sm border border-line-strong bg-page px-3 text-lg font-[600] tracking-[0.12em] focus:border-focus focus:outline-none max-sm:h-11"
        />
        <Button type="submit" look="action" disabled={code.trim() === ""}>
          Entrer
        </Button>
      </div>
    </form>
  );
}
