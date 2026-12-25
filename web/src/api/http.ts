import type { Refusal } from "./types";

/** Une demande qui n'a pas abouti. Son message se montre tel quel. */
export class RequestError extends Error {
  /** Code HTTP. Absent : le labo n'a pas répondu du tout. */
  readonly status: number | null;

  constructor(message: string, status: number | null) {
    super(message);
    this.name = "RequestError";
    this.status = status;
  }
}

export async function request<T>(method: "GET" | "POST" | "PUT" | "DELETE", path: string, body?: unknown): Promise<T> {
  let response: Response;
  try {
    response = await fetch(path, {
      method,
      ...(body === undefined ? {} : { headers: { "content-type": "application/json" }, body: JSON.stringify(body) }),
    });
  } catch {
    throw new RequestError("Le labo ne répond pas. Vérifie qu'AimLabs tourne toujours.", null);
  }
  const text = await response.text();
  if (!response.ok) throw new RequestError(refusal(text) ?? `Le labo a répondu une erreur (${response.status}).`, response.status);
  return (text === "" ? undefined : JSON.parse(text)) as T;
}

function refusal(text: string): string | null {
  try {
    const { message } = JSON.parse(text) as Partial<Refusal>;
    return typeof message === "string" && message !== "" ? message : null;
  } catch {
    return null;
  }
}

/** Ouvre l'interface depuis une autre machine : le labo retient que ce navigateur a donné le bon code. */
export function accessUrl(code: string): string {
  return `/?code=${encodeURIComponent(code)}`;
}

/** L'adresse d'un WebSocket du labo : même machine, même port que la page. */
export function socketUrl(path: string): string {
  return `${location.protocol === "https:" ? "wss" : "ws"}://${location.host}${path}`;
}

export function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}
