import { Accessor, Component, createMemo, createSignal, For, Index, JSX, onCleanup, Show } from "solid-js";

import { DeckHardware, gridOf, Hardware, keyCentreMm } from "./hardware";
import { KeySlot } from "./KeyFace";
import { LaunchpadBody } from "./LaunchpadBody";
import { mm, placed } from "./mm";
import { PrintedMarks } from "./PrintedMarks";

/** CSS has 96 px per inch, so this scale draws a device at its real size. */
const lifeSizePxPerMm = 96 / 25.4;
const minimumCapPx = 32;

type Frame = { originXMm: number; originYMm: number; widthMm: number; heightMm: number; };

export type DialSlot = { index: number; style: JSX.CSSProperties; knobStyle: JSX.CSSProperties; };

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
  const frame = createMemo((): Frame => {
    const hardware = properties.hardware;

    if (hardware.kind === "launchpad" || (properties.isShowingEars && hardware.ears !== null))
      return { originXMm: 0, originYMm: 0, widthMm: hardware.widthMm, heightMm: hardware.heightMm };

    return {
      originXMm: hardware.plate.xMm,
      originYMm: hardware.plate.yMm,
      widthMm: hardware.plate.widthMm,
      heightMm: hardware.plate.heightMm,
    };
  });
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

  const deck = () => (properties.hardware.kind === "deck" ? properties.hardware : null);
  const launchpad = () => (properties.hardware.kind === "launchpad" ? properties.hardware : null);
  const ears = () => (properties.isShowingEars ? deck()?.ears ?? null : null);

  const keySlot = (hardware: DeckHardware, keyIndex: number): KeySlot => {
    const keys = hardware.keys;
    const column = keyIndex % keys.columns;
    const row = Math.floor(keyIndex / keys.columns);
    const centre = keyCentreMm(keys, column, row);

    return {
      keyIndex,
      column,
      row,
      style: {
        ...placed(
          {
            xMm: centre.xMm - keys.capWidthMm / 2 - keys.wellMm,
            yMm: centre.yMm - keys.capHeightMm / 2 - keys.wellMm,
            widthMm: keys.capWidthMm + 2 * keys.wellMm,
            heightMm: keys.capHeightMm + 2 * keys.wellMm,
          },
          frame().originXMm,
          frame().originYMm,
        ),
        "border-radius": mm(keys.capRadiusMm + keys.wellMm),
        "background": keys.wellFinish,
      },
      cap: { kind: "screen", style: { "inset": mm(keys.wellMm), "border-radius": mm(keys.capRadiusMm) } },
    };
  };

  const dialSlot = (hardware: DeckHardware, placement: DeckHardware["dials"][number]): DialSlot => {
    const ringMm = hardware.ringOuterMm;

    return {
      index: placement.index,
      style: placed(
        { xMm: placement.xMm - ringMm / 2, yMm: placement.yMm - ringMm / 2, widthMm: ringMm, heightMm: ringMm },
        frame().originXMm,
        frame().originYMm,
      ),
      knobStyle: { inset: mm((ringMm - hardware.knobMm) / 2) },
    };
  };

  return (
    <div class="grid">
      <section class="device-desk" ref={observeDesk} aria-label={properties.label}>
        <div
          class="device-body"
          style={{
            "--mm": scale(),
            "background": ears()?.chassisFinish,
            "width": mm(frame().widthMm),
            "height": mm(frame().heightMm),
            "border-radius": mm(ears()?.cornerRadiusMm ?? deck()?.plateRadiusMm ?? launchpad()?.radiusMm ?? 0),
          }}
        >
          <Show when={launchpad()}>
            {body => <LaunchpadBody hardware={body()} renderKey={properties.renderKey} />}
          </Show>
          <Show when={deck()}>
            {deck => (
              <>
                <Show when={ears()}>
                  {ears => (
                    <For each={[0, deck().widthMm - ears().widthMm]}>
                      {(earXMm, side) => (
                        <div
                          class="device-ear"
                          style={{
                            ...placed({ xMm: earXMm, yMm: 0, widthMm: ears().widthMm, heightMm: deck().heightMm }, 0, 0),
                            "--finish": side() === 0 ? ears().leftFinish : ears().rightFinish,
                            "border-radius": side() === 0
                              ? `${mm(ears().cornerRadiusMm)} 0 0 ${mm(ears().cornerRadiusMm)}`
                              : `0 ${mm(ears().cornerRadiusMm)} ${mm(ears().cornerRadiusMm)} 0`,
                          }}
                        >
                          <For each={ears().slots}>
                            {slot => (
                              <i
                                class="device-slot"
                                style={placed(
                                  {
                                    xMm: (side() === 0 ? slot.xMm : ears().widthMm - slot.xMm) - ears().slotWidthMm / 2,
                                    yMm: slot.yMm - ears().slotHeightMm / 2,
                                    widthMm: ears().slotWidthMm,
                                    heightMm: ears().slotHeightMm,
                                  },
                                  0,
                                  0,
                                )}
                              />
                            )}
                          </For>
                        </div>
                      )}
                    </For>
                  )}
                </Show>
                <div
                  class="device-plate"
                  classList={{ "device-coated": deck().plate.finish !== null }}
                  style={{
                    ...placed(deck().plate, frame().originXMm, frame().originYMm),
                    "--finish": deck().plate.finish ?? undefined,
                    "border-radius": ears() === null ? mm(deck().plateRadiusMm) : "0",
                  }}
                />
                <For each={deck().insets}>
                  {inset => (
                    <div
                      class="device-inset"
                      style={{
                        ...placed(inset, frame().originXMm, frame().originYMm),
                        "--finish": inset.finish,
                        "border-radius": mm(deck().insetRadiusMm),
                      }}
                    />
                  )}
                </For>
                <PrintedMarks
                  viewBox={`${frame().originXMm} ${frame().originYMm} ${frame().widthMm} ${frame().heightMm}`}
                  marks={deck().marks}
                />
                <Index each={Array.from({ length: gridOf(deck()).columns * gridOf(deck()).rows }, (_, index) => index)}>
                  {keyIndex => properties.renderKey(() => keySlot(deck(), keyIndex()))}
                </Index>
                <For each={deck().dials}>{placement => properties.renderDial(() => dialSlot(deck(), placement))}</For>
              </>
            )}
          </Show>
        </div>
      </section>
      <Show when={properties.footer}>{footer => <div class="device-hint">{footer()}</div>}</Show>
    </div>
  );
};
