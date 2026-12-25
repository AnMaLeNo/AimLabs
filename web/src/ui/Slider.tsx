import { type CSSProperties } from "react";

interface SliderProps {
  id?: string;
  label?: string;
  describedBy?: string;
  value: number;
  min: number;
  max: number;
  step: number;
  /** La valeur dite à voix haute, avec son unité. */
  text: string;
  /** La valeur d'origine, marquée d'une encoche. */
  origin?: number;
  disabled?: boolean;
  onChange(value: number): void;
}

export function Slider({ id, label, describedBy, value, min, max, step, text, origin, disabled, onChange }: SliderProps) {
  const share = (of: number) => (max > min ? (of - min) / (max - min) : 0);
  /** La barre s'arrête à ses propres bords : son milieu ne parcourt pas toute la largeur. */
  const along = (of: number) => `calc(4px + (100% - 8px) * ${share(of)})`;
  return (
    <div className="relative flex items-center">
      {origin !== undefined && (
        <span aria-hidden="true" className="pointer-events-none absolute top-1/2 h-[0.8rem] w-px -translate-y-1/2 bg-line-strong" style={{ left: along(origin) }} />
      )}
      <input
        id={id}
        type="range"
        className="slider relative"
        aria-label={label}
        aria-describedby={describedBy}
        aria-valuetext={text}
        min={min}
        max={max}
        step={step}
        value={value}
        disabled={disabled}
        onChange={(event) => onChange(Number(event.target.value))}
        style={{ "--fill": along(value) } as CSSProperties}
      />
    </div>
  );
}
