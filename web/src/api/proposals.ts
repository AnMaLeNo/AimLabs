/**
 * CE QUE L'INTERFACE ATTEND ET QUE L'API NE DIT PAS ENCORE.
 *
 * Tout ce qui n'est ni dans `types.ts` ni dans la table de `crates/lab/src/api.rs` est ici, et nulle part ailleurs.
 */

/**
 * `GET /?code=<code>` : le labo reconnaît le code affiché par le jeu, laisse un témoin (cookie) au navigateur et le
 * ramène à `/`. C'est la forme supposée des adresses de `LabInfo.remoteUrls`. Sans témoin, l'API répond 401 et un
 * `Refusal`, et l'interface demande le code.
 */
export function accessUrl(code: string): string {
  return `/?code=${encodeURIComponent(code)}`;
}
