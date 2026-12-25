import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { createContext, use, useSyncExternalStore } from "react";

import { request } from "./http";
import type { Live, LiveState } from "./live";
import type { Section } from "./sections";
import type { BehaviorReport, GameCommand, LabInfo, Reference, ReferenceChoice, Run, RunSummary, SessionSummary, TrainingRequest } from "./types";

// ------------------------------------------------------------------------------------------------ le direct

export const LiveContext = createContext<Live | null>(null);

export function useLiveStore(): Live {
  const live = use(LiveContext);
  if (!live) throw new Error("LiveContext manque au-dessus de ce composant");
  return live;
}

/**
 * Une partie du direct. Le composant ne se redessine que si ce que rend `select` change : elle doit rendre un morceau
 * de l'état ou une valeur simple, pas un objet neuf.
 */
export function useLive<T>(select: (state: LiveState) => T): T {
  const live = useLiveStore();
  return useSyncExternalStore(live.subscribe, () => select(live.getState()));
}

/** Pendant une épreuve, le terrain, l'arme, les règles et les paramètres du bot sont figés : le jeu refuse d'y toucher. */
export function useBenchRunning(): boolean {
  return useLive(({ snapshot }) => snapshot?.bench != null);
}

export interface Setting<T> {
  /** `null` : aucun jeu. */
  value: T | null;
  set(value: T): void;
  /** Pourquoi le jeu a refusé la dernière valeur demandée. */
  refusal: string | null;
}

export function useSection<T>(section: Section<T>): Setting<T> {
  const live = useLiveStore();
  const value = useLive(({ snapshot }) => (snapshot ? section.read(snapshot) : null));
  const refusal = useLive(({ refusals }) => refusals[section.key] ?? null);
  return { value, set: (next) => live.change(section, next), refusal };
}

// ------------------------------------------------------------------------------------------------ les demandes

export function useCommand() {
  return useMutation({ mutationFn: (command: GameCommand) => request<void>("POST", "/api/game", command) });
}

export function useStartBot() {
  return useMutation({ mutationFn: (id: string) => request<void>("POST", `/api/bots/${encodeURIComponent(id)}/start`) });
}

export function useStopBot() {
  return useMutation({ mutationFn: () => request<void>("POST", "/api/bots/stop") });
}

export function useStartTraining() {
  return useMutation({ mutationFn: (training: TrainingRequest) => request<void>("POST", "/api/detector/training", training) });
}

export function useStopTraining() {
  return useMutation({ mutationFn: () => request<void>("DELETE", "/api/detector/training") });
}

export function useDeleteModel() {
  return useMutation({ mutationFn: (id: string) => request<void>("DELETE", `/api/detector/models/${encodeURIComponent(id)}`) });
}

// ------------------------------------------------------------------------------------------------ ce qui est gardé

const labQuery = { queryKey: ["lab"], queryFn: () => request<LabInfo>("GET", "/api/lab"), staleTime: Infinity };

export function useLab() {
  return useQuery(labQuery);
}

/** Où ouvrir l'interface depuis une autre machine. Les adresses suivent les réseaux : on les relit tant qu'on les montre. */
export function useRemoteUrls(): string[] | undefined {
  return useQuery({ ...labQuery, refetchInterval: 1000 }).data?.remoteUrls;
}

export function useRuns() {
  return useQuery({ queryKey: ["runs"], queryFn: () => request<RunSummary[]>("GET", "/api/runs") });
}

export const runQuery = (id: string) => ({
  queryKey: ["run", id],
  queryFn: () => request<Run>("GET", `/api/runs/${encodeURIComponent(id)}`),
  staleTime: Infinity,
});

export function useRun(id: string) {
  return useQuery(runQuery(id));
}

export function useDeleteRun() {
  const queries = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => request<void>("DELETE", `/api/runs/${encodeURIComponent(id)}`),
    onSuccess: () => queries.invalidateQueries({ queryKey: ["runs"] }),
  });
}

/** Rien n'annonce une partie qui vient d'être enregistrée : la liste se relit tant qu'on la montre. */
export function useSessions() {
  return useQuery({ queryKey: ["sessions"], queryFn: () => request<SessionSummary[]>("GET", "/api/sessions"), refetchInterval: 3000 });
}

export function useSession(id: string) {
  return useQuery({ queryKey: ["session", id], queryFn: () => request<BehaviorReport>("GET", `/api/sessions/${encodeURIComponent(id)}`) });
}

export function useDeleteSession() {
  const queries = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => request<void>("DELETE", `/api/sessions/${encodeURIComponent(id)}`),
    onSuccess: () => queries.invalidateQueries({ queryKey: ["sessions"] }),
  });
}

export function useReference() {
  return useQuery({ queryKey: ["reference"], queryFn: () => request<Reference>("GET", "/api/reference") });
}

/** Changer la référence change toutes les notes : tout ce qui parle de comportement est relu. */
export function useChooseReference() {
  const queries = useQueryClient();
  return useMutation({
    mutationFn: (choice: ReferenceChoice) => request<Reference>("PUT", "/api/reference", choice),
    onMutate: ({ sessions }) => {
      queries.setQueryData<SessionSummary[]>(["sessions"], (known) => known?.map((session) => ({ ...session, inReference: sessions.includes(session.id) })));
    },
    onSettled: () => Promise.all([["reference"], ["sessions"], ["session"]].map((queryKey) => queries.invalidateQueries({ queryKey }))),
  });
}
