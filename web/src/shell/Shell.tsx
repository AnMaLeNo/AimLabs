import { useEffect, useEffectEvent } from "react";
import { Outlet, useLocation, useNavigate } from "react-router";

import { useCommand, useKeptUpToDate, useLab, useLive, useLiveStore, useLocked } from "../api/hooks";
import { useEscapeListener } from "../ui/escape";
import { watchLayout } from "../ui/layout";
import { useAwake } from "../ui/useAwake";
import { Locked, Unreachable } from "./Barriers";
import { BottomBar, TopBar } from "./Bars";
import { PAGES } from "./pages";
import { Strip } from "./Strip";

export function Shell() {
  const { pathname } = useLocation();
  const page = PAGES.findLast(({ path }) => (path === "/" ? pathname === "/" : pathname.startsWith(path)));
  const unreachable = useLive(({ ready, connection }) => !ready && connection === "lost");
  const locked = useLocked();
  useLiveConnection();
  useEmbedding();
  useKeyboard();
  useKeptUpToDate();

  useEffect(() => {
    document.title = page && page.path !== "/" ? `${page.name}, AimLabs` : "AimLabs";
  }, [page]);

  return (
    <div className="grid h-dvh grid-cols-[minmax(0,1fr)] grid-rows-[auto_auto_minmax(0,1fr)] max-sm:grid-rows-[auto_auto_minmax(0,1fr)_auto]">
      <TopBar />
      <Strip />
      <main className="min-h-0 overflow-y-auto overscroll-contain bg-page">
        {locked ? <Locked reason={locked} /> : unreachable ? <Unreachable /> : <Outlet />}
      </main>
      <BottomBar />
    </div>
  );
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

/** Dans la fenêtre du jeu, la page laisse deviner la scène et ne se conduit pas comme un navigateur. */
function useEmbedding() {
  const embedded = useLab()?.embedded ?? false;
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

function useKeyboard() {
  const navigate = useNavigate();
  const live = useLiveStore();
  const command = useCommand();
  const embedded = useLab()?.embedded ?? false;

  // Dans la fenêtre du jeu, la page ne se voit qu'en pause ; le direct, lui, peut encore montrer l'instant d'avant.
  useEscapeListener(() => {
    if (embedded && live.getState().snapshot) command.mutate({ do: "resume" });
  });

  const onKeyDown = useEffectEvent((event: KeyboardEvent) => {
    const typing = event.target instanceof HTMLElement && event.target.closest("input, textarea, [contenteditable]");
    if (typing || event.defaultPrevented || event.ctrlKey || event.metaKey || event.altKey) return;
    const page = PAGES[Number(/^Digit(\d)$/.exec(event.code)?.[1] ?? 0) - 1];
    if (page) void navigate(page.path);
  });
  useEffect(() => {
    const listener = (event: KeyboardEvent) => onKeyDown(event);
    window.addEventListener("keydown", listener);
    return () => window.removeEventListener("keydown", listener);
  }, []);
  useEffect(watchLayout, []);
}
