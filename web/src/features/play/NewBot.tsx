import { type FormEvent, useId, useState } from "react";

import { useCreateBot, useLab, useLive, useStartBot } from "../../api/hooks";
import { Button } from "../../ui/Button";
import { CopyText } from "../../ui/CopyText";
import { Notice } from "../../ui/Notice";

/** Écrire le sien : une copie de l'exemple, sous le nom qu'on lui donne, puis ce qu'il y a à faire pour la suite. */
export function NewBot() {
  const id = useId();
  const create = useCreateBot();
  const [name, setName] = useState("");
  const [made, setMade] = useState<string | null>(null);

  function submit(event: FormEvent) {
    event.preventDefault();
    create.mutate(
      { name },
      {
        onSuccess: () => {
          setMade(name);
          setName("");
        },
      },
    );
  }

  return (
    <div className="space-y-2.5">
      <h3 className="text-base">Écrire le tien</h3>
      {made ? <Next name={made} /> : <p className="text-ink-2">Il part d’une copie de l’exemple, qui marche déjà. Son nom : des minuscules, des chiffres et des tirets.</p>}
      <form onSubmit={submit} className="flex gap-2">
        <label htmlFor={id} className="sr-only">
          Nom du nouveau bot
        </label>
        <input
          id={id}
          value={name}
          // Une majuscule ou une espace ne valent pas un refus.
          onChange={(event) => setName(event.target.value.toLowerCase().replaceAll(/[\s_]/g, "-"))}
          required
          autoComplete="off"
          autoCapitalize="none"
          spellCheck={false}
          placeholder={made ? "encore-un" : "mon-bot"}
          className="h-[1.95rem] min-w-0 flex-1 rounded-sm border border-line-strong bg-page px-2.5 font-[540] placeholder:text-ink-3 focus:border-focus focus:outline-none max-sm:h-11"
        />
        <Button type="submit" disabled={name === "" || create.isPending}>
          Créer le bot
        </Button>
      </form>
      {create.error && <Notice error>{create.error.message}</Notice>}
    </div>
  );
}

function Next({ name }: { name: string }) {
  const folder = useLab()?.botsDir;
  const start = useStartBot();
  const stopped = useLive(({ programs }) => programs?.find(({ id }) => id === name)?.state.kind === "stopped");
  if (folder === undefined) return null;
  const separator = folder.includes("\\") ? "\\" : "/";
  return (
    <div role="status" className="space-y-2 border-l-2 border-focus pl-3">
      <p>
        <strong className="font-[620]">{name}</strong> est dans la liste. Son programme est là, sur la machine du jeu :
      </p>
      <CopyText whole name="où est son programme" text={[folder, name, "src", "main.rs"].join(separator)} />
      <p className="text-ink-2">Change-le, puis lance-le : il se compile à chaque lancement, et son erreur s’affiche ici s’il y en a une. Augmente la version de son Cargo.toml quand il progresse : le classement les sépare.</p>
      {stopped && (
        <Button small icon="play" disabled={start.isPending} onClick={() => start.mutate(name)} className="[&_svg]:text-tracer">
          Lancer {name}
        </Button>
      )}
      {start.error && <Notice error>{start.error.message}</Notice>}
    </div>
  );
}
