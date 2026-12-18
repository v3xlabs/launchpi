import { Accessor, Component, For, JSX } from "solid-js";

import { Corner, LaunchpadHardware, LaunchpadKey } from "./hardware";
import { KeySlot } from "./KeyFace";
import { mm, placed } from "./mm";
import { PrintedMarks } from "./PrintedMarks";

const chamferPolygons: Record<Corner, (legPercent: number) => string> = {
  bottom_end: leg => `polygon(0 0, 100% 0, 100% ${100 - leg}%, ${100 - leg}% 100%, 0 100%)`,
  bottom_start: leg => `polygon(0 0, 100% 0, 100% 100%, ${leg}% 100%, 0 ${100 - leg}%)`,
  top_end: leg => `polygon(0 0, ${100 - leg}% 0, 100% ${leg}%, 100% 100%, 0 100%)`,
  top_start: leg => `polygon(${leg}% 0, 100% 0, 100% 100%, 0 100%, 0 ${leg}%)`,
};

export const LaunchpadBody: Component<{
  hardware: LaunchpadHardware;
  renderKey: (slot: Accessor<KeySlot>) => JSX.Element;
}> = (properties) => {
  const slotOf = (key: LaunchpadKey): KeySlot => {
    const clipPath = key.chamfer === null
      ? undefined
      : chamferPolygons[key.chamfer.corner](Math.round((key.chamfer.legMm / key.widthMm) * 100));
    const shape: JSX.CSSProperties = { "border-radius": mm(key.radiusMm), "clip-path": clipPath };

    return {
      keyIndex: key.row * properties.hardware.columns + key.column,
      column: key.column,
      row: key.row,
      style: {
        ...placed(
          { xMm: key.centreXMm - key.widthMm / 2, yMm: key.centreYMm - key.heightMm / 2, widthMm: key.widthMm, heightMm: key.heightMm },
          0,
          0,
        ),
        ...shape,
      },
      cap: { kind: "led", style: { inset: "0", ...shape }, key, led: properties.hardware.led, subLegendMm: properties.hardware.subLegendMm },
    };
  };

  return (
    <>
      <div
        class="device-plate inset-0"
        style={{
          "border-radius": mm(properties.hardware.radiusMm),
          "background": `linear-gradient(to bottom, ${properties.hardware.plateTop}, ${properties.hardware.plateBottom})`,
        }}
      />
      <PrintedMarks widthMm={properties.hardware.widthMm} heightMm={properties.hardware.heightMm} marks={properties.hardware.marksUnder} />
      <For each={properties.hardware.keys}>{key => properties.renderKey(() => slotOf(key))}</For>
      <PrintedMarks widthMm={properties.hardware.widthMm} heightMm={properties.hardware.heightMm} marks={properties.hardware.marks} />
    </>
  );
};
