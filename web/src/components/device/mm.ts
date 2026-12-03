import { JSX } from "solid-js";

import { MmRect } from "./hardware";

/** A length on the drawing; `--mm` on the device body is the CSS pixels per millimetre. */
export const mm = (value: number) => `calc(${value} * var(--mm))`;

export const placed = (rect: MmRect, originXMm: number, originYMm: number): JSX.CSSProperties => ({
  left: mm(rect.xMm - originXMm),
  top: mm(rect.yMm - originYMm),
  width: mm(rect.widthMm),
  height: mm(rect.heightMm),
});
