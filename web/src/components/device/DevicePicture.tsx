import { Component } from "solid-js";

import { Control } from "../../api/inventory";
import { useInventory } from "../../context/InventoryContext";
import { DeviceBody } from "./DeviceBody";
import { DialFace } from "./DialFace";
import { Hardware } from "./hardware";
import { KeyFace, KeySlot } from "./KeyFace";

export type PictureKey = { control: Control | undefined; isPressed: boolean; isDimmed: boolean; };
export type PictureDial = { colorHex: string; level: number; isPressed: boolean; };

export const DevicePicture: Component<{
  hardware: Hardware;
  isShowingEars: boolean;
  pxPerMm: string;
  keyAt: (slot: KeySlot) => PictureKey;
  dialAt: (index: number) => PictureDial;
}> = (properties) => {
  const store = useInventory();

  return (
    <DeviceBody
      hardware={properties.hardware}
      isShowingEars={properties.isShowingEars}
      pxPerMm={properties.pxPerMm}
      renderKey={(slot) => {
        const key = () => properties.keyAt(slot());

        return (
          <span class="device-key" style={slot().style} data-pressed={key().isPressed ? "" : undefined}>
            <KeyFace
              cap={slot().cap}
              control={key().control}
              isPressed={key().isPressed}
              isDimmed={key().isDimmed}
              resolveColor={store.resolveColor}
            />
          </span>
        );
      }}
      renderDial={(slot) => {
        const dial = () => properties.dialAt(slot().index);

        return (
          <span class="device-dial" style={slot().style} data-pressed={dial().isPressed ? "" : undefined}>
            <DialFace colorHex={dial().colorHex} level={dial().level} knobStyle={slot().knobStyle} />
          </span>
        );
      }}
    />
  );
};
