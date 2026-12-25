/** Assemble des classes ; ce qui est faux ou absent n'y est pas. */
export function cx(...classes: (string | false | null | undefined)[]): string {
  return classes.filter(Boolean).join(" ");
}
