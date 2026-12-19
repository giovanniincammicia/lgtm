export type TreeNode = { name: string; path: string; children?: TreeNode[] };

export function buildTree(paths: string[]): TreeNode[] {
  const root: TreeNode[] = [];
  for (const p of paths) {
    let level = root;
    const parts = p.split("/");
    parts.forEach((name, i) => {
      const leaf = i === parts.length - 1;
      let node = level.find((n) => n.name === name && !n.children === leaf);
      if (!node) level.push((node = leaf ? { name, path: p } : { name, path: parts.slice(0, i + 1).join("/"), children: [] }));
      if (node.children) level = node.children;
    });
  }
  const tidy = (n: TreeNode): TreeNode => {
    if (!n.children) return n;
    const only = n.children.length === 1 ? n.children[0] : null;
    if (only?.children) return tidy({ name: `${n.name}/${only.name}`, path: only.path, children: only.children });
    return { ...n, children: sort(n.children.map(tidy)) };
  };
  return sort(root.map(tidy));
}

const sort = (nodes: TreeNode[]) =>
  nodes.sort((a, b) => Number(!a.children) - Number(!b.children) || a.name.localeCompare(b.name));

export type Row = { node: TreeNode; depth: number };

export function rows(paths: string[], closed: Set<string>, query: string): Row[] {
  const q = query.trim().toLowerCase();
  const out: Row[] = [];
  const walk = (nodes: TreeNode[], depth: number) =>
    nodes.forEach((node) => {
      out.push({ node, depth });
      if (node.children && (q || !closed.has(node.path))) walk(node.children, depth + 1);
    });
  walk(buildTree(q ? paths.filter((p) => p.toLowerCase().includes(q)) : paths), 0);
  return out;
}
