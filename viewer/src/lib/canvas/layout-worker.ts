import { layoutRun, type Order } from "./layout-run";

const take = layoutRun((places) => postMessage(places, { transfer: [places.places.buffer] }));
addEventListener("message", ({ data }: MessageEvent<Order>) => take(data));
