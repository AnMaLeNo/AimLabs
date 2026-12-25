import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useState } from "react";
import { createBrowserRouter, RouterProvider } from "react-router";

import { LiveContext } from "./api/hooks";
import type { Live } from "./api/live";
import { BehaviorPage } from "./features/behavior/BehaviorPage";
import { BenchesPage } from "./features/benches/BenchesPage";
import { DetectorPage } from "./features/detector/DetectorPage";
import { PlayPage } from "./features/play/PlayPage";
import { ComparePage } from "./features/results/ComparePage";
import { ResultsPage } from "./features/results/ResultsPage";
import { RunPage } from "./features/results/RunPage";
import { SettingsPage } from "./features/settings/SettingsPage";
import { Broken } from "./shell/Broken";
import { NotFound } from "./shell/NotFound";
import { Shell } from "./shell/Shell";

const pages = [
  { path: "/", element: <PlayPage /> },
  { path: "/epreuves", element: <BenchesPage /> },
  { path: "/resultats", element: <ResultsPage /> },
  { path: "/resultats/comparer", element: <ComparePage /> },
  { path: "/resultats/:id", element: <RunPage /> },
  { path: "/comportement/:id?", element: <BehaviorPage /> },
  { path: "/detecteur", element: <DetectorPage /> },
  { path: "/reglages", element: <SettingsPage /> },
  { path: "*", element: <NotFound /> },
];

const routes = [{ element: <Shell />, children: [{ errorElement: <Broken />, children: pages }] }];

export function App({ live }: { live: Live }) {
  const [router] = useState(() => createBrowserRouter(routes));
  const [queries] = useState(() => new QueryClient({ defaultOptions: { queries: { retry: 1, staleTime: 30_000 } } }));
  return (
    <QueryClientProvider client={queries}>
      <LiveContext value={live}>
        {/* Sans transition : le direct, dix fois par seconde, interromprait le rendu de la page demandée et le ferait attendre. */}
        <RouterProvider router={router} useTransitions={false} />
      </LiveContext>
    </QueryClientProvider>
  );
}
