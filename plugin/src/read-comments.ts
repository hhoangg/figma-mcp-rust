// Plugin side of the comment tools (list_comments, get_comment_image).
//
// The comment tools never call the Figma REST file/nodes/images endpoints (they
// are Tier 1 and rate limited). Everything they need from the document comes
// from here: layer name and type, the ancestor chain (so the server can decide
// whether a node is inside a frame), the open file's identity, and the
// top-level layer under a canvas point.

export interface DescribedNode {
  id: string;
  found: boolean;
  name?: string;
  type?: string;
  pageId?: string;
  pageName?: string;
  /** Parent ids, nearest first, stopping before the page. */
  ancestors?: string[];
}

export const describeNode = async (id: string): Promise<DescribedNode> => {
  const node: any = await figma.getNodeByIdAsync(id);
  if (!node || node.type === "DOCUMENT") return { id, found: false };
  const ancestors: string[] = [];
  let page: any = node.type === "PAGE" ? node : null;
  let parent: any = node.type === "PAGE" ? null : node.parent;
  while (parent && parent.type !== "DOCUMENT") {
    if (parent.type === "PAGE") {
      page = parent;
      break;
    }
    ancestors.push(parent.id);
    parent = parent.parent;
  }
  return {
    id: node.id,
    found: true,
    name: node.name,
    type: node.type,
    pageId: page ? page.id : undefined,
    pageName: page ? page.name : undefined,
    ancestors,
  };
};

const contains = (box: any, x: number, y: number) =>
  !!box && x >= box.x && x <= box.x + box.width && y >= box.y && y <= box.y + box.height;

/** The topmost visible top-level layer of the current page under a canvas point. */
export const topLevelAt = async (x: number, y: number): Promise<DescribedNode | null> => {
  const children: readonly any[] = figma.currentPage.children;
  // children are ordered bottom to top
  for (let i = children.length - 1; i >= 0; i--) {
    const c = children[i];
    if (c.visible === false) continue;
    if (contains(c.absoluteBoundingBox, x, y)) return await describeNode(c.id);
  }
  return null;
};

export const handleReadCommentsRequest = async (request: any) => {
  switch (request.type) {
    case "get_comment_nodes": {
      const ids: string[] = Array.isArray(request.nodeIds) ? request.nodeIds : [];
      const params = request.params ?? {};
      const scopeId: string | undefined = params.scopeId || undefined;
      const points: any[] = Array.isArray(params.points) ? params.points : [];

      const nodes = await Promise.all(ids.map((id) => describeNode(id)));
      const scope = scopeId ? await describeNode(scopeId) : null;
      const hits = await Promise.all(
        points.map(async (p) => ({
          x: p.x,
          y: p.y,
          node: await topLevelAt(Number(p.x), Number(p.y)),
        })),
      );
      return {
        type: request.type,
        requestId: request.requestId,
        data: {
          fileName: figma.root.name,
          // Only private plugins can read the key; null when Figma withholds it.
          fileKey: (figma as any).fileKey ?? null,
          currentPageId: figma.currentPage.id,
          currentPageName: figma.currentPage.name,
          nodes,
          scope,
          points: hits,
        },
      };
    }

    default:
      return null;
  }
};
