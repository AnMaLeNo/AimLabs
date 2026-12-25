import { Link } from "react-router";

import { buttonClass } from "../ui/Button";
import { Empty } from "../ui/Notice";

export function NotFound() {
  return (
    <div className="p-5">
      <Empty title="Cette page n’existe pas" action={<Link className={buttonClass()} to="/">Revenir à la partie</Link>} />
    </div>
  );
}
