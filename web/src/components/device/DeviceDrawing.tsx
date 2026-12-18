import { Accessor, Component, createMemo, createSignal, JSX, onCleanup, Show } from "solid-js";

import { DeviceBody, DialSlot, frameOf } from "./DeviceBody";
import { Hardware } from "./hardware";
import { KeySlot } from "./KeyFace";

/** CSS has 96 px per inch, so this scale draws a device at its real size. */
const lifeSizePxPerMm = 96 / 25.4;
const minimumCapPx = 32;

type DeviceDrawingProperties = {
  hardware: Hardware;
  label: string;
  isShowingEars: boolean;
  footer?: JSX.Element;
  maxHeight?: `${number}dvh`;
  renderKey: (slot: Accessor<KeySlot>) => JSX.Element;
  renderDial: (slot: Accessor<DialSlot>) => JSX.Element;
};

export const DeviceDrawing: Component<DeviceDrawingProperties> = (properties) => {
  const frame = createMemo(() => frameOf(properties.hardware, properties.isShowingEars));
  const [deskWidthPx, setDeskWidthPx] = createSignal(0);
  const minimumPxPerMm = () =>
    minimumCapPx / (properties.hardware.kind === "deck" ? properties.hardware.keys.capWidthMm : properties.hardware.padMm);
  const widthFitPxPerMm = () => Math.max(minimumPxPerMm(), Math.min(deskWidthPx() / frame().widthMm, lifeSizePxPerMm));
  const scale = () => (properties.maxHeight === undefined
    ? `${widthFitPxPerMm()}px`
    : `max(${minimumPxPerMm()}px, min(${widthFitPxPerMm()}px, calc(${properties.maxHeight} / ${frame().heightMm})))`);
  let deskObserver: ResizeObserver | undefined;

  onCleanup(() => deskObserver?.disconnect());

  const observeDesk = (element: HTMLElement) => {
    deskObserver = new ResizeObserver(([entry]) => setDeskWidthPx(entry.contentRect.width));
    deskObserver.observe(element);
  };

  return (
    <div class="grid">
      <section class="device-desk" ref={observeDesk} aria-label={properties.label}>
        <DeviceBody
          hardware={properties.hardware}
          isShowingEars={properties.isShowingEars}
          pxPerMm={scale()}
          renderKey={properties.renderKey}
          renderDial={properties.renderDial}
        />
      </section>
      <Show when={properties.footer}>{footer => <div class="device-hint">{footer()}</div>}</Show>
    </div>
  );
};
