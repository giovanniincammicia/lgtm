import { useEffect, useId, useState, type KeyboardEvent } from "react";
import { rows, type Row } from "./tree";

export function FileTree({
  label,
  files,
  selected,
  onSelect,
}: {
  label: string;
  files: string[];
  selected: string | null;
  onSelect: (path: string) => void;
}) {
  const id = useId();
  const [query, setQuery] = useState("");
  const [closed, setClosed] = useState<Set<string>>(new Set());
  const [active, setActive] = useState(selected);
  useEffect(() => setActive(selected), [selected]);
  const list = rows(files, closed, query);
  const at = Math.max(0, list.findIndex((r) => r.node.path === active));
  const rowId = (i: number) => `${id}-${i}`;
  useEffect(() => {
    document.getElementById(rowId(at))?.scrollIntoView({ block: "nearest" });
  }, [at]);

  const isOpen = (r: Row) => !!r.node.children && (!!query.trim() || !closed.has(r.node.path));
  const toggle = (path: string) =>
    setClosed((c) => {
      const next = new Set(c);
      if (!next.delete(path)) next.add(path);
      return next;
    });
  const pick = (r: Row) => (r.node.children ? !query.trim() && toggle(r.node.path) : onSelect(r.node.path));
  const moveTo = (i: number) => list[i] && setActive(list[i].node.path);

  const key = (e: KeyboardEvent) => {
    const r = list[at];
    const inSearch = e.target instanceof HTMLInputElement;
    if (e.key === "Enter") {
      e.preventDefault();
      if (r) pick(r);
    } else if (!r) return;
    else if (e.key === "ArrowDown") moveTo(at + 1);
    else if (e.key === "ArrowUp") moveTo(at - 1);
    else if (e.key === "ArrowRight" && !inSearch) {
      if (isOpen(r)) moveTo(at + 1);
      else if (r.node.children) toggle(r.node.path);
    } else if (e.key === "ArrowLeft" && !inSearch) {
      if (isOpen(r) && !query.trim()) toggle(r.node.path);
      else moveTo(list.slice(0, at).map((p) => p.depth).lastIndexOf(r.depth - 1));
    } else return;
    e.preventDefault();
    e.stopPropagation();
  };

  return (
    <div className="ftree" onKeyDown={key}>
      <input
        type="search"
        aria-label={`Search ${label}`}
        placeholder="Type to filter files"
        aria-controls={id}
        aria-activedescendant={list.length ? rowId(at) : undefined}
        value={query}
        onChange={(e) => setQuery(e.target.value)}
      />
      <ul id={id} role="tree" aria-label={label} tabIndex={0} aria-activedescendant={list.length ? rowId(at) : undefined}>
        {list.map((r, i) => (
          <li
            key={`${r.node.children ? "d" : "f"}:${r.node.path}`}
            id={rowId(i)}
            role="treeitem"
            aria-level={r.depth + 1}
            aria-expanded={r.node.children ? isOpen(r) : undefined}
            aria-selected={r.node.path === selected}
            className={i === at ? "active" : undefined}
            style={{ paddingLeft: `${6 + r.depth * 14}px` }}
            title={r.node.path}
            onClick={() => {
              setActive(r.node.path);
              pick(r);
            }}
          >
            <span className="twist" aria-hidden>
              {r.node.children ? (isOpen(r) ? "▾" : "▸") : ""}
            </span>
            <span className="ell">{r.node.name}</span>
          </li>
        ))}
      </ul>
      {list.length === 0 && <p className="muted">No file matches.</p>}
    </div>
  );
}
