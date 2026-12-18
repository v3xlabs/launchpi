import { Component, JSX, Show } from "solid-js";

import { ColorBinding, Control, Layer, RgbaColor } from "../../api/inventory";
import { rgbHex } from "../../utils/rendered";
import { KeyImage } from "../KeyImage";
import { LaunchpadHardware, LaunchpadKey } from "./hardware";
import { mm } from "./mm";

export type CapShape
  = | { kind: "screen"; style: JSX.CSSProperties; }
    | { kind: "led"; style: JSX.CSSProperties; key: LaunchpadKey; led: LaunchpadHardware["led"]; subLegendMm: number; };

export type KeySlot = { keyIndex: number; column: number; row: number; style: JSX.CSSProperties; cap: CapShape; };

type KeyFaceProperties = {
  cap: CapShape;
  control: Control | undefined;
  isPressed: boolean;
  isDimmed: boolean;
  resolveColor: (color: ColorBinding) => RgbaColor | null;
  children?: JSX.Element;
};

type FillLayer = Extract<Layer, { kind: "fill"; }>;

const redLed = [255, 46, 22];
const greenLed = [70, 235, 50];
const levels = [0, 1, 2, 3];
const redGreenMixes = levels.flatMap(redLevel => levels.map(greenLevel =>
  [0, 1, 2].map(channel => Math.min(255, Math.round((redLed[channel] * redLevel) / 3 + (greenLed[channel] * greenLevel) / 3)))));

const ScreenCap: Component<KeyFaceProperties & { style: JSX.CSSProperties; }> = properties => (
  <span class="device-cap" style={properties.style} data-dimmed={properties.isDimmed ? "" : undefined}>
    <Show when={properties.control} fallback={properties.children}>
      {control => <KeyImage control={control()} isPressed={properties.isPressed} />}
    </Show>
  </span>
);

const LedCap: Component<KeyFaceProperties & { shape: Extract<CapShape, { kind: "led"; }>; }> = (properties) => {
  const key = () => properties.shape.key;
  /** Novation's red and green LEDs have four levels each, so a colour shows as the nearest of their 16 mixes. */
  const ledColorHex = (color: RgbaColor): string | null => {
    const [r, g, b] = [color.red, color.green, color.blue].map(channel => Math.round((channel * color.alpha) / 255));

    if (properties.shape.led === "rgb") return r + g + b === 0 ? null : rgbHex({ red: r, green: g, blue: b, alpha: 255 });

    const [mixRed, mixGreen, mixBlue] = redGreenMixes.reduce((best, mix) =>
      (Math.hypot(mix[0] - r, mix[1] - g, mix[2] - b) < Math.hypot(best[0] - r, best[1] - g, best[2] - b) ? mix : best));

    return mixRed + mixGreen + mixBlue === 0 ? null : rgbHex({ red: mixRed, green: mixGreen, blue: mixBlue, alpha: 255 });
  };
  const firstResolvedFillHex = () => {
    const control = properties.control;

    if (control === undefined || key().look === "none") return null;

    const state = properties.isPressed ? control.pressed_state ?? control.default_state : control.default_state;
    const color = state.layers
      .filter((layer): layer is FillLayer => layer.kind === "fill")
      .map(layer => properties.resolveColor(layer.color))
      .find(resolved => resolved !== null);

    return color === undefined ? null : ledColorHex(color);
  };
  const legendSizeMm = (text: string, sub: string, glyphScale: number) => {
    const lines = text.split("\n");
    const longest = Math.max(...lines.map(entry => entry.length), 1);

    if (longest === 1) return Math.min(key().widthMm, key().heightMm) * 0.3 * glyphScale;

    return Math.min(2.6, key().widthMm / (longest * 0.62), key().heightMm / (lines.length * 1.4 + (sub === "" ? 0 : 1.6)));
  };
  const textLegend = () => {
    const legend = key().legend;

    return legend.kind === "text" ? legend : null;
  };

  return (
    <span
      class="device-cap"
      style={{ ...properties.shape.style, "--led": firstResolvedFillHex() ?? undefined }}
      data-look={key().look}
      data-lit={firstResolvedFillHex() === null ? undefined : ""}
      data-dimmed={properties.isDimmed ? "" : undefined}
    >
      <Show when={key().legend.kind === "bar"}>
        <span class="device-legend-bar" />
      </Show>
      <Show when={textLegend()}>
        {legend => (
          <>
            <span
              class="device-legend"
              style={{
                "top": `${legend().textAt * 100}%`,
                "font-size": mm(legendSizeMm(legend().text, legend().sub, legend().glyphScale)),
                "color": legend().color ?? undefined,
              }}
            >
              {legend().text}
            </span>
            <Show when={legend().sub !== ""}>
              <span
                class="device-legend device-legend-sub"
                style={{
                  "top": `${legend().subAt * 100}%`,
                  "font-size": mm(Math.min(properties.shape.subLegendMm, key().widthMm / (legend().sub.length * 0.55))),
                }}
              >
                {legend().sub}
              </span>
            </Show>
          </>
        )}
      </Show>
      <Show when={properties.control === undefined && key().legend.kind === "none"}>{properties.children}</Show>
    </span>
  );
};

export const KeyFace: Component<KeyFaceProperties> = (properties) => {
  const led = () => (properties.cap.kind === "led" ? properties.cap : null);

  return (
    <Show when={led()} fallback={<ScreenCap {...properties} style={properties.cap.style} />}>
      {shape => <LedCap {...properties} shape={shape()} />}
    </Show>
  );
};
