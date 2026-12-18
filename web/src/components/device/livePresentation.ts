import { createMemo, createResource } from "solid-js";

import { fetchDevicePresentation, PanelDial, SurfacePresentation } from "../../api/inventory";
import { useInventory } from "../../context/InventoryContext";
import { dialLevel } from "../PanelPreview";

type PresentedControl = SurfacePresentation["controls"][number];

export type LivePresentation = {
  controlAt: (keyIndex: number) => PresentedControl | undefined;
  isKeyDown: (keyIndex: number) => boolean;
  levelOf: (dial: PanelDial) => number;
  isDialDown: (dialIndex: number) => boolean;
};

export const createLivePresentation = (surfaceId: string): LivePresentation => {
  const store = useInventory();
  const [presentation] = createResource(
    () => `${surfaceId}:${store.presentationVersionFor(surfaceId)}`,
    () => fetchDevicePresentation(surfaceId),
  );
  const controls = createMemo(
    () => new Map((presentation.latest?.controls ?? []).map(entry => [entry.key_index, entry])),
  );
  const pressedKeys = createMemo(() => new Set(store.pressedKeysFor(surfaceId)));

  return {
    controlAt: keyIndex => controls().get(keyIndex),
    isKeyDown: keyIndex => pressedKeys().has(keyIndex),
    levelOf: dial => Math.round(dialLevel(dial, store.dialLevelsFor(surfaceId))),
    isDialDown: dialIndex => store.pressedDialsFor(surfaceId).has(dialIndex),
  };
};
