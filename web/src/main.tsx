import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { request, socketUrl } from "./api/http";
import { Live } from "./api/live";
import { App } from "./App";
import "./styles.css";

const live = new Live({
  open: () => new WebSocket(socketUrl("/api/live")),
  command: (command) => request("POST", "/api/game", command),
  now: () => performance.now(),
});
live.start();

const root = document.getElementById("root");
if (root)
  createRoot(root).render(
    <StrictMode>
      <App live={live} />
    </StrictMode>,
  );
