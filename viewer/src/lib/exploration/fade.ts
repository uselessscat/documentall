/**
 * How visible what was visited is: the current one in full, then five levels
 * shared by a few visits each. It never disappears.
 */
export const FADE = [1, 0.88, 0.76, 0.64, 0.52, 0.42] as const;
const VISITS_PER_LEVEL = 3;
/** Level of what was opened `age` visits ago. */
export const fadeStep = (age: number): number => Math.min(Math.ceil(age / VISITS_PER_LEVEL), FADE.length - 1);
/** Level of what is `depth` steps away from where a trace starts. */
export const depthStep = (depth: number): number => Math.min(depth, FADE.length - 1);
