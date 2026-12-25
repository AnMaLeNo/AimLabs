import { type ReactNode, useId, useState } from "react";

import { Button } from "../ui/Button";
import { cx } from "../ui/classes";

export interface Table {
  columns: readonly string[];
  rows: readonly (readonly string[])[];
}

interface FigureProps {
  title: ReactNode;
  /** Le rang du titre dans la page. */
  level?: 2 | 3;
  /** Ce que le dessin dit, ou comment le lire. */
  note?: ReactNode;
  /** Les mêmes données en chiffres : un clic remplace le dessin. */
  table?: Table;
  /** Le détail de ce qui est pointé. */
  readout?: ReactNode;
  className?: string;
  children: ReactNode;
}

export function Figure({ title, level = 3, note, table, readout, className, children }: FigureProps) {
  const [asTable, setAsTable] = useState(false);
  const id = useId();
  const Title = level === 2 ? "h2" : "h3";
  return (
    <figure aria-labelledby={id} className={cx("min-w-0", className)}>
      <figcaption className="mb-1.5 flex items-start justify-between gap-3">
        <div className="min-w-0">
          <Title id={id} className={level === 2 ? "text-lg" : "text-base"}>
            {title}
          </Title>
          {note && <p className="text-sm text-ink-2">{note}</p>}
        </div>
        {table && (
          <Button look="quiet" small aria-pressed={asTable} onClick={() => setAsTable(!asTable)} className="-mt-1 -mr-2">
            {asTable ? "Dessin" : "Chiffres"}
          </Button>
        )}
      </figcaption>
      {asTable && table ? <DataTable {...table} /> : children}
      {!asTable && readout !== undefined && (
        <p aria-live="polite" className="tabular min-h-[3em] pt-1 text-sm text-ink-2">
          {readout}
        </p>
      )}
    </figure>
  );
}

function DataTable({ columns, rows }: Table) {
  return (
    <div className="overflow-x-auto">
      <table className="tabular w-full text-sm">
        <thead>
          <tr className="border-b border-line-strong text-left text-ink-2">
            {columns.map((column, index) => (
              <th key={column} scope="col" className={cx("py-1 pr-4 font-[520] last:pr-0", index > 0 && "text-right")}>
                {column}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.map((row, index) => (
            <tr key={index} className="border-b border-line">
              {row.map((cell, column) => (
                <td key={column} className={cx("py-1 pr-4 last:pr-0", column === 0 ? "whitespace-nowrap" : "text-right")}>
                  {cell}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
