import { Component, For } from "solid-js";

import { Control, Layer, SurfacePresentation } from "../../api/inventory";
import { isReference, rgbHex } from "../../utils/rendered";
import { LaunchpadHardware } from "./hardware";
import { LedKey } from "./LedKey";
import { mm } from "./mm";
import { PrintedMarks } from "./PrintedMarks";

type FillLayer = Extract<Layer, { kind: "fill"; }>;

/** The colours a red and a green LED make at full level; the drawing mixes them per level. */
const redLed = [255, 46, 22];
const greenLed = [70, 235, 50];
const levels = [0, 1, 2, 3];
/** Every colour a red and green key can show, off included: four levels of each LED. */
const redGreenMixes = levels.flatMap(redLevel => levels.map(greenLevel =>
  [0, 1, 2].map(channel => Math.min(255, Math.round((redLed[channel] * redLevel) / 3 + (greenLed[channel] * greenLevel) / 3)))));

/**
 * The one colour a Launchpad key shows: its first written-out fill, over black. Red and green LEDs
 * have four levels each, so they show the nearest of 16 mixes. A colour read from a value stays
 * dark here, because only the daemon resolves bindings.
 */
const ledColorHex = (control: Control | undefined, isPressed: boolean, led: LaunchpadHardware["led"]): string | null => {
  if (control === undefined) return null;

  const state = isPressed ? control.pressed_state ?? control.default_state : control.default_state;
  const fill = state.layers.find((layer): layer is FillLayer => layer.kind === "fill");

  if (fill === undefined || isReference(fill.color)) return null;

  const { red, green, blue, alpha } = fill.color;
  const [r, g, b] = [red, green, blue].map(channel => Math.round((channel * alpha) / 255));

  if (led === "rgb") return r + g + b === 0 ? null : rgbHex({ red: r, green: g, blue: b, alpha: 255 });

  const nearest = redGreenMixes.reduce((best, mix) =>
    (Math.hypot(mix[0] - r, mix[1] - g, mix[2] - b) < Math.hypot(best[0] - r, best[1] - g, best[2] - b) ? mix : best));
  const [mixRed, mixGreen, mixBlue] = nearest;

  if (mixRed + mixGreen + mixBlue === 0) return null;

  return rgbHex({ red: mixRed, green: mixGreen, blue: mixBlue, alpha: 255 });
};

type LaunchpadBodyProperties = {
  hardware: LaunchpadHardware;
  controls: ReadonlyMap<number, SurfacePresentation["controls"][number]>;
  isDisabled: boolean;
  isPressed: (keyIndex: number) => boolean;
  label: (keyIndex: number) => string;
  onPress: (keyIndex: number, isPressed: boolean) => void;
};

/** A Launchpad's top face: the plate, its print, and every pad and button lit in its key's colour. */
export const LaunchpadBody: Component<LaunchpadBodyProperties> = properties => (
  <>
    <div
      class="device-plate inset-0"
      style={{
        "border-radius": mm(properties.hardware.radiusMm),
        "background": `linear-gradient(to bottom, ${properties.hardware.plateTop}, ${properties.hardware.plateBottom})`,
      }}
    />
    <PrintedMarks widthMm={properties.hardware.widthMm} heightMm={properties.hardware.heightMm} marks={properties.hardware.marksUnder} />
    <For each={properties.hardware.keys}>
      {(launchpadKey) => {
        const keyIndex = launchpadKey.row * properties.hardware.columns + launchpadKey.column;
        const entry = () => properties.controls.get(keyIndex);
        const isPressed = () => properties.isPressed(keyIndex);

        return (
          <LedKey
            launchpadKey={launchpadKey}
            colorHex={launchpadKey.look === "none" ? null : ledColorHex(entry()?.control, isPressed(), properties.hardware.led)}
            isDimmed={entry()?.is_dimmed ?? false}
            subLegendMm={properties.hardware.subLegendMm}
            label={properties.label(keyIndex)}
            isPressed={isPressed()}
            isDisabled={properties.isDisabled}
            onPress={isNextPressed => properties.onPress(keyIndex, isNextPressed)}
          />
        );
      }}
    </For>
    <PrintedMarks widthMm={properties.hardware.widthMm} heightMm={properties.hardware.heightMm} marks={properties.hardware.marks} />
  </>
);
