import type { SVGProps } from "react";

/** Des traits droits sur une grille de 16 : le dessin des plans et des fiches. */
const PATHS = {
  play: "M4.5 2.5v11l9-5.5z",
  stop: "M3.5 3.5h9v9h-9z",
  restart: "M13 8a5 5 0 1 1-1.5-3.6M13 2v3h-3",
  check: "M3 8.5l3.2 3.2L13 4.5",
  cross: "M4 4l8 8M12 4l-8 8",
  chevron: "M4 6l4 4 4-4",
  forward: "M6 3.5L10.5 8 6 12.5",
  copy: "M5.5 5.5v-3h8v8h-3M2.5 5.5h8v8h-8z",
  warning: "M8 2.2L14.2 13.2H1.8zM8 6.5v3.2M8 11.2v.6",
  trash: "M2.5 4.5h11M6 4.5v-2h4v2M4 4.5l.7 9h6.6l.7-9M6.7 7v4M9.3 7v4",
  right: "M2 8h11M9.5 4.5L13 8l-3.5 3.5",
  left: "M14 8H3M6.5 4.5L3 8l3.5 3.5",
  search: "M7 11.5a4.5 4.5 0 1 0 0-9 4.5 4.5 0 0 0 0 9zM10.3 10.3L14 14",
  target: "M8 1.5v4M8 10.5v4M1.5 8h4M10.5 8h4",
  gauge: "M2.5 12.5a6 6 0 1 1 11 0M8 9.5l3-4",
  bars: "M2.5 13.5v-5M6.2 13.5v-11M9.8 13.5V6M13.5 13.5V4",
  hand: "M2 8h2.2l1.6-4.5L8.6 12l1.8-6 1.1 2H14",
  net: "M3.5 3.5h.01M3.5 12.5h.01M8 8h.01M12.5 3.5h.01M12.5 12.5h.01M3.5 3.5L8 8l-4.5 4.5M12.5 3.5L8 8l4.5 4.5",
  sliders: "M2 4.5h7M12 4.5h2M9 2.5v4M2 11.5h2M7 11.5h7M7 9.5v4",
} as const;

export type IconName = keyof typeof PATHS;

const FILLED: ReadonlySet<IconName> = new Set(["play", "stop"]);

export function Icon({ name, ...props }: { name: IconName } & SVGProps<SVGSVGElement>) {
  return (
    <svg
      viewBox="0 0 16 16"
      width="1.15em"
      height="1.15em"
      aria-hidden="true"
      fill={FILLED.has(name) ? "currentColor" : "none"}
      stroke={FILLED.has(name) ? "none" : "currentColor"}
      strokeWidth="1.5"
      {...props}
    >
      <path d={PATHS[name]} />
    </svg>
  );
}
