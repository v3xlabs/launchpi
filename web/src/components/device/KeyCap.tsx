import { Component, JSX } from "solid-js";

import { LedLook } from "./hardware";

type KeyCapProperties = {
  label: string;
  isPressed: boolean;
  isDimmed: boolean;
  isDisabled: boolean;
  /** An LED key's look and whether it is lit; a screen key has neither. */
  led?: { look: LedLook; isLit: boolean; };
  style: JSX.CSSProperties;
  capStyle: JSX.CSSProperties;
  onPress: (isPressed: boolean) => void;
  children: JSX.Element;
};

const isPressKey = (event: KeyboardEvent) => event.key === " " || event.key === "Enter";

/**
 * One key: a dark well and the cap inside it. A screen sits behind a clear cap, so the rendered
 * image fills the whole cap face and the cap's corners clip it. An LED key lights its cap instead.
 */
export const KeyCap: Component<KeyCapProperties> = properties => (
  <button
    type="button"
    class="device-key"
    style={properties.style}
    aria-label={properties.label}
    aria-pressed={properties.isPressed}
    disabled={properties.isDisabled}
    data-pressed={properties.isPressed ? "" : undefined}
    data-look={properties.led?.look}
    data-lit={properties.led?.isLit ? "" : undefined}
    onPointerDown={(event) => {
      if (event.button !== 0) return;

      event.currentTarget.setPointerCapture(event.pointerId);
      properties.onPress(true);
    }}
    onPointerUp={() => properties.onPress(false)}
    onPointerCancel={() => properties.onPress(false)}
    onLostPointerCapture={() => properties.onPress(false)}
    onKeyDown={(event) => {
      if (event.repeat || !isPressKey(event)) return;

      event.preventDefault();
      properties.onPress(true);
    }}
    onKeyUp={(event) => {
      if (isPressKey(event)) properties.onPress(false);
    }}
    onBlur={() => properties.onPress(false)}
  >
    <span class="device-cap" style={properties.capStyle} data-dimmed={properties.isDimmed ? "" : undefined}>
      {properties.children}
    </span>
  </button>
);
