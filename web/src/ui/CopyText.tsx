import { useEffect, useState } from "react";

import { cx } from "./classes";
import { Icon } from "./icons";

/** Hors de `https` et de cette machine, le navigateur ne donne pas le presse-papiers : on passe par une sélection. */
async function copy(text: string): Promise<boolean> {
  if (navigator.clipboard) {
    try {
      await navigator.clipboard.writeText(text);
      return true;
    } catch {
      // Refusé (page sans focus) : l'autre façon marche encore.
    }
  }
  const area = document.createElement("textarea");
  area.value = text;
  area.style.position = "fixed";
  document.body.append(area);
  area.select();
  const copied = document.execCommand("copy");
  area.remove();
  return copied;
}

/** Un chemin se coupe entre deux dossiers. */
const byFolder = (path: string) => (path.match(/[^/\\]*[/\\]?/g) ?? []).flatMap((folder, index) => [folder, <wbr key={index} />]);

/** Un texte à recopier ailleurs : un clic et il est dans le presse-papiers. `whole` : sa fin compte, il passe à la ligne. */
export function CopyText({ text, name, whole = false }: { text: string; name: string; whole?: boolean }) {
  const [copied, setCopied] = useState<boolean | null>(null);
  useEffect(() => {
    if (copied === null) return;
    const timer = setTimeout(() => setCopied(null), 1800);
    return () => clearTimeout(timer);
  }, [copied]);
  return (
    <button
      type="button"
      aria-label={`Copier ${name} : ${text}`}
      onClick={() => void copy(text).then(setCopied)}
      className="flex w-full max-w-full items-center gap-2 rounded-sm border border-line-strong bg-page px-2.5 py-1.5 text-left hover:bg-press max-sm:min-h-11"
    >
      <code className={cx("min-w-0 flex-1 font-mono text-xs", whole ? "wrap-anywhere" : "overflow-x-auto whitespace-nowrap [scrollbar-width:none]")}>{whole ? byFolder(text) : text}</code>
      <span aria-live="polite" className="flex shrink-0 items-center gap-1 text-xs text-ink-2">
        <Icon name={copied ? "check" : "copy"} />
        {copied === null ? "Copier" : copied ? "Copié" : "Impossible, sélectionne-le"}
      </span>
    </button>
  );
}
