// The `library` example, read once, with the names its tests repeat.

import { exploreBoxes } from "../../../src/lib/exploration/boxes";
import { EMPTY, topIds, visit, type Exploration } from "../../../src/lib/exploration/explorer";
import { buildGraph } from "../../../src/lib/model/graph";
import { pathId } from "../../../src/lib/model/ids";
import type { ModelNode } from "../../../src/lib/model/types";
import { buildWorld } from "../../../src/lib/model/world";
import { library, nodeOf } from "./fixtures";

export const bundle = library();
export const graph = buildGraph(bundle);
export const world = buildWorld(bundle, graph);
export const FR = "t:library::fr";
export const AC = "t:_std::docs::ac";
export const LENDING = pathId("processes/lending");
export const LOAN_FILE = pathId("processes/lending/BOOK-LOAN.dall");
export const boxesOf = (state: Exploration, roots = topIds(world, state.layers)) => exploreBoxes(world, state, roots);
export const keys = (state: Exploration, roots?: string[]) => boxesOf(state, roots).map((box) => box.key);
/** A type and one of its nodes, open. */
export const start = visit(visit(EMPTY, world, FR, { key: FR }), world, "FR-07", { key: `${FR}/n:FR-07` });
export const node = (id: string): ModelNode => nodeOf(bundle, id);
