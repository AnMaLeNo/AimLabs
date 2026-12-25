import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useEffectEvent } from "react";
import { Outlet, useLocation, useNavigate } from "react-router";

import { useCommand, useLab, useLive, useLiveStore } from "../api/hooks";
import { RequestError } from "../api/http";
import { useEscapeListener } from "../ui/escape";
import { watchLayout } from "../ui/layout";
import { Locked, Unreachable } from "./Barriers";
import { BottomBar, TopBar } from "./Bars";
import { PAGES } from "./pages";
import { Strip } from "./Strip";

export function Shell() {
  const { pathname } = useLocation();
  const page = PAGES.findLast(({ path }) => (path === "/" ? pathname === "/" : pathname.startsWith(path)));
  const unreachable = useLive(({ ready, connection }) => !ready && connection === "lost");
  const { error } = useLab();
  const locked = error instanceof RequestError && error.status === 401;
  useEmbedding();
  useKeyboard();
  useFreshLists();

  useEffect(() => {
    document.title = page && page.path !== "/" ? `${page.name}, AimLabs` : "AimLabs";
  }, [page]);

  return (
    <div className="grid h-dvh grid-cols-[minmax(0,1fr)] grid-rows-[auto_auto_minmax(0,1fr)] max-sm:grid-rows-[auto_auto_minmax(0,1fr)_auto]">
      <TopBar />
      <Strip />
      <main className="min-h-0 overflow-y-auto overscroll-contain bg-page">
        {locked ? <Locked reason={error.message} /> : unreachable ? <Unreachable /> : <Outlet />}
      </main>
      <BottomBar />
    </div>
  );
}

/** Dans la fenêtre du jeu, la page laisse deviner la scène et ne redessine rien pendant qu'on joue. */
function useEmbedding() {
  const live = useLiveStore();
  const embedded = useLab().data?.embedded ?? false;
  useEffect(() => {
    live.embedded = embedded;
    document.documentElement.toggleAttribute("data-embedded", embedded);
  }, [live, embedded]);
}

function useKeyboard() {
  const navigate = useNavigate();
  const live = useLiveStore();
  const command = useCommand();
  const embedded = useLab().data?.embedded ?? false;

  useEscapeListener(() => {
    const snapshot = live.getState().snapshot;
    if (embedded && snapshot) command.mutate({ do: snapshot.playing ? "pause" : "resume" });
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

/** Relit ce qui est gardé quand le direct dit que cela a changé, ou quand le labo revient après une coupure. */
function useFreshLists() {
  const queries = useQueryClient();
  const connection = useLive((state) => state.connection);
  const lastRun = useLive((state) => state.lastRun);
  const recording = useLive(({ snapshot }) => snapshot?.recording != null);

  useEffect(() => {
    if (lastRun) void queries.invalidateQueries({ queryKey: ["runs"] });
  }, [queries, lastRun]);
  useEffect(() => {
    if (!recording) void queries.invalidateQueries({ queryKey: ["sessions"] });
  }, [queries, recording]);
  useEffect(() => {
    if (connection === "open") void queries.invalidateQueries();
  }, [queries, connection]);
}
