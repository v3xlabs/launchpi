import { Component, Show } from "solid-js";

import { Corner, LaunchpadKey } from "./hardware";
import { KeyCap } from "./KeyCap";
import { mm, placed } from "./mm";

type LedKeyProperties = {
  launchpadKey: LaunchpadKey;
  /** The colour the LED shows, or null when it is off. */
  colorHex: string | null;
  /** Behind an open subpanel, as on a Stream Deck key. */
  isDimmed: boolean;
  subLegendMm: number;
  label: string;
  isPressed: boolean;
  isDisabled: boolean;
  onPress: (isPressed: boolean) => void;
};

const chamferPolygons: Record<Corner, (legPercent: number) => string> = {
  bottom_end: leg => `polygon(0 0, 100% 0, 100% ${100 - leg}%, ${100 - leg}% 100%, 0 100%)`,
  bottom_start: leg => `polygon(0 0, 100% 0, 100% 100%, ${leg}% 100%, 0 ${100 - leg}%)`,
  top_end: leg => `polygon(0 0, ${100 - leg}% 0, 100% ${leg}%, 100% 100%, 0 100%)`,
  top_start: leg => `polygon(${leg}% 0, 100% 0, 100% 100%, 0 100%, 0 ${leg}%)`,
};

/**
 * A printed legend's size: a single glyph scales with the cap, words shrink until the longest line
 * fits across and every line fits down.
 */
const legendSizeMm = (key: LaunchpadKey, text: string, sub: string, glyphScale: number) => {
  const lines = text.split("\n");
  const longest = Math.max(...lines.map(entry => entry.length), 1);

  if (longest === 1) return Math.min(key.widthMm, key.heightMm) * 0.3 * glyphScale;

  return Math.min(2.6, key.widthMm / (longest * 0.62), key.heightMm / (lines.length * 1.4 + (sub === "" ? 0 : 1.6)));
};

/** A Launchpad key: its cap lit in the key's one colour, with the legend Novation prints on it. */
export const LedKey: Component<LedKeyProperties> = (properties) => {
  const key = () => properties.launchpadKey;
  const clipPath = () => {
    const chamfer = key().chamfer;

    return chamfer === null
      ? undefined
      : chamferPolygons[chamfer.corner](Math.round((chamfer.legMm / key().widthMm) * 100));
  };
  const textLegend = () => {
    const legend = key().legend;

    return legend.kind === "text" ? legend : null;
  };

  return (
    <KeyCap
      label={properties.label}
      isPressed={properties.isPressed}
      isDimmed={properties.isDimmed}
      isDisabled={properties.isDisabled}
      led={{ look: key().look, isLit: properties.colorHex !== null }}
      style={{
        ...placed(
          {
            xMm: key().centreXMm - key().widthMm / 2,
            yMm: key().centreYMm - key().heightMm / 2,
            widthMm: key().widthMm,
            heightMm: key().heightMm,
          },
          0,
          0,
        ),
        "border-radius": mm(key().radiusMm),
        "clip-path": clipPath(),
      }}
      capStyle={{
        "inset": "0",
        "border-radius": mm(key().radiusMm),
        "clip-path": clipPath(),
        "--led": properties.colorHex ?? undefined,
      }}
      onPress={properties.onPress}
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
                "font-size": mm(legendSizeMm(key(), legend().text, legend().sub, legend().glyphScale)),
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
                  "font-size": mm(Math.min(properties.subLegendMm, key().widthMm / (legend().sub.length * 0.55))),
                }}
              >
                {legend().sub}
              </span>
            </Show>
          </>
        )}
      </Show>
    </KeyCap>
  );
};
