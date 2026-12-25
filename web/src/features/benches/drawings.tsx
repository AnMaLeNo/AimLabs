import type { BenchKind } from "../../domain/bench";
import { Mannequin } from "../../ui/Mannequin";

/** Chaque épreuve en un croquis : ce qui bouge, et ce qui ne bouge pas. */
export function BenchDrawing({ kind }: { kind: BenchKind }) {
  return (
    <svg viewBox="0 0 96 64" className="block h-[4rem] w-[6rem] shrink-0" aria-hidden="true">
      <path d="M0 58.5H96" stroke="var(--color-line-strong)" />
      {kind === "crossing" && (
        <>
          <Person x={20} opacity={0.22} />
          <Person x={34} opacity={0.4} />
          <Person x={48} />
          <path d="M60 50h26M81 46.5l5 3.5-5 3.5" stroke="var(--color-ink-2)" fill="none" />
          <Reticle x={48} y={28} />
        </>
      )}
      {kind === "situations" && (
        <>
          <Person x={52} />
          <path d="M8 12h36v46H8z" fill="var(--color-body)" />
          <path d="M66 50h16M78 46.5l4 3.5-4 3.5" stroke="var(--color-ink-2)" fill="none" />
          <Reticle x={58} y={28} />
        </>
      )}
      {kind === "aim" && (
        <>
          <Person x={76} />
          <path d="M22 26Q48 8 68 24" stroke="var(--color-ink-2)" strokeDasharray="3 3" fill="none" />
          <path d="M62.5 23.5l6 1-2-5.6" stroke="var(--color-ink-2)" fill="none" />
          <Reticle x={16} y={29} />
        </>
      )}
    </svg>
  );
}

function Person({ x, opacity = 1 }: { x: number; opacity?: number }) {
  return (
    <g transform={`translate(${x} 58) scale(0.235)`} opacity={opacity} className="text-ink-2">
      <Mannequin />
    </g>
  );
}

function Reticle({ x, y }: { x: number; y: number }) {
  return <path d={`M${x - 9} ${y}h5M${x + 4} ${y}h5M${x} ${y - 9}v5M${x} ${y + 4}v5`} stroke="var(--color-reticle)" strokeWidth="1.5" />;
}
