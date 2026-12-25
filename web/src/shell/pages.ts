import type { IconName } from "../ui/icons";

export interface Page {
  path: string;
  name: string;
  icon: IconName;
}

/** Les pages, dans l'ordre de la barre. Les touches 1 à 6 y mènent. */
export const PAGES: readonly Page[] = [
  { path: "/", name: "Partie", icon: "target" },
  { path: "/epreuves", name: "Épreuves", icon: "gauge" },
  { path: "/resultats", name: "Résultats", icon: "bars" },
  { path: "/comportement", name: "Comportement", icon: "hand" },
  { path: "/detecteur", name: "Détecteur", icon: "net" },
  { path: "/reglages", name: "Réglages", icon: "sliders" },
];
