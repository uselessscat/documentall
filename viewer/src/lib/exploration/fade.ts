/** How visible each step of a trace is: the start in full, then five levels. It never disappears. */
export const FADE = [1, 0.88, 0.76, 0.64, 0.52, 0.42] as const;
/** Level of what is `depth` steps away from where a trace starts. */
export const depthStep = (depth: number): number => Math.min(depth, FADE.length - 1);
