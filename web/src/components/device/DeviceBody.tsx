import { Accessor, Component, createMemo, For, Index, JSX, Show } from "solid-js";

import { DeckHardware, gridOf, Hardware, keyCentreMm } from "./hardware";
import { KeySlot } from "./KeyFace";
import { LaunchpadBody } from "./LaunchpadBody";
import { mm, placed } from "./mm";
import { PrintedMarks } from "./PrintedMarks";

type Frame = { originXMm: number; originYMm: number; widthMm: number; heightMm: number; };

export type DialSlot = { index: number; style: JSX.CSSProperties; knobStyle: JSX.CSSProperties; };

export const frameOf = (hardware: Hardware, isShowingEars: boolean): Frame => {
  if (hardware.kind === "launchpad" || (isShowingEars && hardware.ears !== null))
    return { originXMm: 0, originYMm: 0, widthMm: hardware.widthMm, heightMm: hardware.heightMm };

  return {
    originXMm: hardware.plate.xMm,
    originYMm: hardware.plate.yMm,
    widthMm: hardware.plate.widthMm,
    heightMm: hardware.plate.heightMm,
  };
};

type DeviceBodyProperties = {
  hardware: Hardware;
  isShowingEars: boolean;
  pxPerMm: string;
  renderKey: (slot: Accessor<KeySlot>) => JSX.Element;
  renderDial: (slot: Accessor<DialSlot>) => JSX.Element;
};

export const DeviceBody: Component<DeviceBodyProperties> = (properties) => {
  const frame = createMemo(() => frameOf(properties.hardware, properties.isShowingEars));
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
    <div
      class="device-body"
      style={{
        "--mm": properties.pxPerMm,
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
  );
};
