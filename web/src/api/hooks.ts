import { keepPreviousData, useMutation, type UseMutationOptions, useQuery, useQueryClient } from "@tanstack/react-query";
import { createContext, use, useEffect, useEffectEvent, useSyncExternalStore } from "react";

import { benchKey } from "../domain/bench";
import { request, RequestError } from "./http";
import type { Live, LiveState, News } from "./live";
import type { Section } from "./sections";
import type { BehaviorReport, BenchConfig, BenchPlan, GameCommand, LabInfo, NewBot, Reference, ReferenceChoice, Run, RunSummary, SessionSummary, TrainingRequest } from "./types";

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

/** Une demande au labo. Quand la connexion revient, son échec s'efface : il datait de la coupure. */
function useRequest<Answer, Asked = void>(options: UseMutationOptions<Answer, Error, Asked>) {
  const asked = useMutation(options);
  const connection = useLive((state) => state.connection);
  const forget = useEffectEvent(() => {
    if (asked.isError) asked.reset();
  });
  useEffect(() => {
    if (connection === "open") forget();
  }, [connection]);
  return asked;
}

export function useCommand() {
  return useRequest({ mutationFn: (command: GameCommand) => request<void>("POST", "/api/game", command) });
}

export function useStartBot() {
  return useRequest({ mutationFn: (id: string) => request<void>("POST", `/api/bots/${encodeURIComponent(id)}/start`) });
}

export function useCreateBot() {
  return useRequest({ mutationFn: (bot: NewBot) => request<void>("POST", "/api/bots", bot) });
}

export function useStopBot() {
  return useRequest({ mutationFn: () => request<void>("POST", "/api/bots/stop") });
}

export function useStartTraining() {
  return useRequest({ mutationFn: (training: TrainingRequest) => request<void>("POST", "/api/detector/training", training) });
}

export function useStopTraining() {
  return useRequest({ mutationFn: () => request<void>("DELETE", "/api/detector/training") });
}

export function useDeleteModel() {
  return useRequest({ mutationFn: (id: string) => request<void>("DELETE", `/api/detector/models/${encodeURIComponent(id)}`) });
}

// ------------------------------------------------------------------------------------------------ le labo

const labQuery = {
  queryKey: ["lab"],
  queryFn: () => request<LabInfo>("GET", "/api/lab"),
  staleTime: Infinity,
  retry: (count: number, failure: Error) => count < 1 && refusalOf(failure, 401) === null,
};

/** Ce que le labo dit de lui-même : au chargement, puis par le direct quand ses adresses changent. */
export function useLab(): LabInfo | undefined {
  const { data } = useQuery(labQuery);
  return useLive(({ lab }) => lab) ?? data;
}

/** Pourquoi il refuse d'ouvrir l'interface à ce navigateur. */
export function useLocked(): string | null {
  const { error } = useQuery(labQuery);
  return refusalOf(error, 401);
}

/** Un nouveau code pour les autres machines : elles sortent toutes, sauf celle qui le demande. */
export function useRenewCode() {
  return useRequest({ mutationFn: () => request<void>("POST", "/api/lab/code") });
}

/** Ce que demande une épreuve, calculé par le jeu : ses essais et sa durée, ou pourquoi elle ne peut pas se jouer. */
export function useBenchPlan(bench: BenchConfig): { plan: BenchPlan | null; refusal: string | null } {
  const { data, error } = useQuery({
    queryKey: ["plan", benchKey(bench)],
    queryFn: () => request<BenchPlan>("POST", "/api/bench/plan", bench),
    staleTime: Infinity,
    retry: (count, failure) => count < 1 && refusalOf(failure, 422) === null,
    placeholderData: keepPreviousData,
  });
  return { plan: data ?? null, refusal: refusalOf(error, 422) };
}

function refusalOf(error: Error | null, status: number): string | null {
  return error instanceof RequestError && error.status === status ? error.message : null;
}

// ------------------------------------------------------------------------------------------------ ce qui est gardé

/** Les plus récents d'abord, comme les range le labo. Ce qui porte le même nom est remplacé. */
function placed<T extends { id: string; startedAt: number }>(list: readonly T[], item: T): T[] {
  return [item, ...list.filter(({ id }) => id !== item.id)].sort((a, b) => b.startedAt - a.startedAt || (a.id < b.id ? 1 : -1));
}

const withRun = (list: RunSummary[], news: News) => (news.kind === "runSaved" ? placed(list, news.run) : list);
const withSession = (list: SessionSummary[], news: News) => (news.kind === "sessionSaved" ? placed(list, news.session) : list);

/** Lit une liste, et y ajoute ce que le labo a annoncé pendant ce temps : la réponse a pu partir juste avant. */
async function readList<T>(live: Live, path: string, add: (list: T[], news: News) => T[]): Promise<T[]> {
  const known = live.news.length;
  const list = await request<T[]>("GET", path);
  return live.news.slice(known).reduce(add, list);
}

/** Ce qui change pendant que la page est ouverte. */
const KEPT = ["runs", "sessions", "session", "reference"];

/** Tient à jour ce qui est gardé : par les nouvelles, et en relisant tout quand il a pu en manquer. */
export function useKeptUpToDate(): void {
  const queries = useQueryClient();
  const live = useLiveStore();
  const { data: runs } = useRuns();
  const connection = useLive((state) => state.connection);
  const retryAt = useLive((state) => state.retryAt);

  useEffect(
    () =>
      live.onNews((news) => {
        queries.setQueryData<RunSummary[]>(["runs"], (list) => list && withRun(list, news));
        queries.setQueryData<SessionSummary[]>(["sessions"], (list) => list && withSession(list, news));
        if (news.kind !== "sessionSaved") return;
        void queries.invalidateQueries({ queryKey: ["session", news.session.id] });
        // Celle qui s'enregistre donne des nouvelles toutes les deux secondes, et ne peut pas faire partie de la référence.
        if (news.session.ongoing) return;
        // Une autre référence en fait juger des dizaines à nouveau, une par une : une lecture en cours les vaut toutes.
        void queries.invalidateQueries({ queryKey: ["reference"] }, { cancelRefetch: false });
      }),
    [queries, live],
  );
  useEffect(() => {
    if (connection !== "open") return;
    // Ce qui a été annoncé avant ne se répète pas : tout est relu, une lecture déjà partie comprise.
    for (const kept of KEPT) void queries.cancelQueries({ queryKey: [kept] }).then(() => queries.invalidateQueries({ queryKey: [kept] }));
    // Le reste ne change pas, mais ce qui a échoué pendant la coupure se redemande.
    void queries.refetchQueries({ type: "active", predicate: ({ queryKey, state }) => state.status === "error" && !KEPT.includes(String(queryKey[0])) });
  }, [queries, connection]);
  useEffect(() => {
    // Quand le code change, le direct se ferme sans pouvoir dire pourquoi. Une demande, elle, reçoit la raison.
    if (retryAt !== null) void queries.refetchQueries({ queryKey: labQuery.queryKey });
  }, [queries, retryAt]);
  useEffect(() => {
    if (runs) live.noteRuns(runs);
  }, [live, runs]);
}

export function useRuns() {
  const live = useLiveStore();
  return useQuery({ queryKey: ["runs"], queryFn: () => readList(live, "/api/runs", withRun) });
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
  return useRequest({
    mutationFn: (id: string) => request<void>("DELETE", `/api/runs/${encodeURIComponent(id)}`),
    onSuccess: () => queries.invalidateQueries({ queryKey: ["runs"] }),
  });
}

export function useSessions() {
  const live = useLiveStore();
  return useQuery({ queryKey: ["sessions"], queryFn: () => readList(live, "/api/sessions", withSession) });
}

export function useSession(id: string) {
  return useQuery({ queryKey: ["session", id], queryFn: () => request<BehaviorReport>("GET", `/api/sessions/${encodeURIComponent(id)}`) });
}

export function useDeleteSession() {
  const queries = useQueryClient();
  return useRequest({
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
  return useRequest({
    mutationFn: (choice: ReferenceChoice) => request<Reference>("PUT", "/api/reference", choice),
    onMutate: ({ sessions }) => {
      queries.setQueryData<SessionSummary[]>(["sessions"], (known) => known?.map((session) => ({ ...session, inReference: sessions.includes(session.id) })));
    },
    onSettled: () => Promise.all([["reference"], ["sessions"], ["session"]].map((queryKey) => queries.invalidateQueries({ queryKey }))),
  });
}
