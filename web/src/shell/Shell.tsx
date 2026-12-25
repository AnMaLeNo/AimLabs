import { type UIEvent, useEffect, useLayoutEffect, useRef } from "react";
import { Outlet, useLocation } from "react-router";

import { useCommand, useKeptUpToDate, useLab, useLive, useLiveStore, useLocked } from "../api/hooks";
import { useEscapeListener } from "../ui/escape";
import { watchLayout } from "../ui/layout";
import { useAwake } from "../ui/useAwake";
import { Locked, Unreachable } from "./Barriers";
import { BottomBar, TopBar } from "./Bars";
import { Notices } from "./Notices";
import { PAGES } from "./pages";
import { useShortcuts } from "./useShortcuts";

export function Shell() {
  const { pathname } = useLocation();
  const page = PAGES.findLast(({ path }) => (path === "/" ? pathname === "/" : pathname.startsWith(path)));
  const unreachable = useLive(({ ready, connection }) => !ready && connection === "lost");
  const locked = useLocked();
  const scrolling = useScrollMemory();
  useLiveConnection();
  useEmbedding();
  useShortcuts();
  useKeptUpToDate();
  useEffect(watchLayout, []);

  useEffect(() => {
    document.title = page && page.path !== "/" ? `${page.name}, AimLabs` : "AimLabs";
  }, [page]);

  return (
    <div className="grid h-dvh grid-cols-[minmax(0,1fr)] grid-rows-[auto_minmax(0,1fr)] max-sm:grid-rows-[auto_minmax(0,1fr)_auto]">
      <TopBar />
      <main {...scrolling} className="min-h-0 overflow-y-auto overscroll-contain bg-page">
        {locked ? <Locked reason={locked} /> : unreachable ? <Unreachable /> : <Outlet />}
      </main>
      <BottomBar />
      <Notices />
    </div>
  );
}

/** Une page de la barre se retrouve là où on l'avait laissée. Les autres (un résultat, une partie) s'ouvrent en haut. */
function useScrollMemory() {
  const { pathname } = useLocation();
  const main = useRef<HTMLElement>(null);
  const places = useRef(new Map<string, number>());
  useLayoutEffect(() => {
    if (main.current) main.current.scrollTop = places.current.get(pathname) ?? 0;
  }, [pathname]);
  return {
    ref: main,
    onScroll({ currentTarget }: UIEvent<HTMLElement>) {
      if (PAGES.some(({ path }) => path === pathname)) places.current.set(pathname, currentTarget.scrollTop);
    },
  };
}

/** Le direct n'est branché que tant que quelqu'un peut voir la page. */
function useLiveConnection() {
  const live = useLiveStore();
  const awake = useAwake();
  useEffect(() => {
    if (!awake) return;
    live.start();
    return () => live.stop();
  }, [live, awake]);
}

/** Recharger la page dans la fenêtre du jeu n'a pas de sens, et le menu du navigateur n'a rien à y faire. */
const isReload = ({ key, ctrlKey, metaKey }: KeyboardEvent) => key === "F5" || ((ctrlKey || metaKey) && key.toLowerCase() === "r");

/** Dans la fenêtre du jeu, la page laisse deviner la scène, ne se conduit pas comme un navigateur, et Échap rend la main. */
function useEmbedding() {
  const embedded = useLab()?.embedded ?? false;
  const command = useCommand();
  // Toujours reprendre, sans regarder ce que la page sait : juste après une pause, elle croit encore qu'on joue.
  useEscapeListener(() => {
    if (embedded) command.mutate({ do: "resume" });
  });
  useEffect(() => {
    document.documentElement.toggleAttribute("data-embedded", embedded);
    if (!embedded) return;
    const refuse = (event: Event) => event.preventDefault();
    const refuseReload = (event: KeyboardEvent) => {
      if (isReload(event)) event.preventDefault();
    };
    window.addEventListener("contextmenu", refuse);
    window.addEventListener("keydown", refuseReload);
    return () => {
      window.removeEventListener("contextmenu", refuse);
      window.removeEventListener("keydown", refuseReload);
    };
  }, [embedded]);
}
