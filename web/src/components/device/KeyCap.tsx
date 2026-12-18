import { Component, JSX } from "solid-js";

type KeyCapProperties = {
  label: string;
  isPressed: boolean;
  isDisabled: boolean;
  style: JSX.CSSProperties;
  onPress: (isPressed: boolean) => void;
  children: JSX.Element;
};

const isPressKey = (event: KeyboardEvent) => event.key === " " || event.key === "Enter";

export const KeyCap: Component<KeyCapProperties> = properties => (
  <button
    type="button"
    class="device-key touch-none"
    style={properties.style}
    aria-label={properties.label}
    aria-pressed={properties.isPressed}
    disabled={properties.isDisabled}
    data-pressed={properties.isPressed ? "" : undefined}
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
    {properties.children}
  </button>
);
