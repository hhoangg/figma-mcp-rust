import { describe, it, expect, beforeEach } from "bun:test";
import { handleReadCommentsRequest } from "./read-comments";

const page: any = { id: "0:1", type: "PAGE", name: "Page 1", children: [] };
const frame: any = {
  id: "1:1", type: "FRAME", name: "Login", parent: page, visible: true,
  absoluteBoundingBox: { x: 0, y: 0, width: 100, height: 100 },
};
const group: any = { id: "1:2", type: "GROUP", name: "Form", parent: frame };
const button: any = { id: "1:3", type: "RECTANGLE", name: "Button", parent: group };
const other: any = {
  id: "2:1", type: "FRAME", name: "Other", parent: page, visible: true,
  absoluteBoundingBox: { x: 50, y: 50, width: 100, height: 100 },
};
page.children = [frame, other];
const all: Record<string, any> = Object.fromEntries(
  [page, frame, group, button, other].map((n) => [n.id, n]),
);

const req = (nodeIds: string[], params: any = {}) => ({
  type: "get_comment_nodes",
  requestId: "r1",
  nodeIds,
  params,
});

beforeEach(() => {
  (globalThis as any).figma = {
    root: { name: "My file" },
    currentPage: page,
    getNodeByIdAsync: async (id: string) => all[id] ?? null,
  };
});

describe("get_comment_nodes", () => {
  it("describes nodes with their ancestor chain, nearest first", async () => {
    const res: any = await handleReadCommentsRequest(req(["1:3", "9:9"], { scopeId: "1:1" }));
    const [n, missing] = res.data.nodes;
    expect(n).toMatchObject({ id: "1:3", found: true, name: "Button", type: "RECTANGLE", pageId: "0:1" });
    expect(n.ancestors).toEqual(["1:2", "1:1"]);
    expect(missing).toEqual({ id: "9:9", found: false });
    expect(res.data.scope.ancestors).toEqual([]);
    expect(res.data.fileName).toBe("My file");
    expect(res.data.fileKey).toBeNull();
  });

  it("finds the topmost top-level layer under a canvas point", async () => {
    const res: any = await handleReadCommentsRequest(
      req([], { points: [{ x: 60, y: 60 }, { x: 10, y: 10 }, { x: 500, y: 500 }] }),
    );
    expect(res.data.points.map((p: any) => p.node && p.node.id)).toEqual(["2:1", "1:1", null]);
  });

  it("ignores other request types", async () => {
    expect(await handleReadCommentsRequest({ type: "get_node" })).toBeNull();
  });
});
