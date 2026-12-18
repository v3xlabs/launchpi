import { Component, For, JSX } from "solid-js";

import { litRingSegments, ringSegments } from "../DialIndicator";

export const unlitDialColor = "#3f3f46";

const segmentIndexes = Array.from({ length: ringSegments }, (_, index) => index);

export const DialFace: Component<{ colorHex: string; level: number; knobStyle: JSX.CSSProperties; }> = properties => (
  <>
    <svg
      class="device-ring"
      viewBox="-50 -50 100 100"
      style={{ "--dial-color": properties.colorHex }}
      aria-hidden="true"
    >
      <For each={segmentIndexes}>
        {segment => (
          <rect
            x="-5"
            y="-50"
            width="10"
            height="8"
            rx="1.5"
            transform={`rotate(${180 + (segment + 0.5) * (360 / ringSegments)})`}
            data-lit={segment < litRingSegments(properties.level) ? "" : undefined}
          />
        )}
      </For>
    </svg>
    <span class="device-knob" style={properties.knobStyle} />
  </>
);
