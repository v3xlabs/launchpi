import { Component, createMemo, createResource, createSignal, onCleanup, Show } from "solid-js";

import { DeviceInput, sendDeviceInput } from "../../api/input";
import { Device, fetchDevicePresentation, Panel, panelDial } from "../../api/inventory";
import { useInventory } from "../../context/InventoryContext";
import { toHex } from "../../utils/rendered";
import { readStorage, writeStorage } from "../../utils/storage";
import { dialLevel } from "../PanelPreview";
import { DeviceDrawing } from "./DeviceDrawing";
import { unlitDialColor } from "./DialFace";
import { DialKnob } from "./DialKnob";
import { Hardware } from "./hardware";
import { KeyCap } from "./KeyCap";
import { KeyFace } from "./KeyFace";

/** Holds are renewed this often while held; the daemon lets go of a hold it has not heard of for 3 s. */
const holdRenewalMs = 1000;
/** A request that takes longer is given up; the daemon's lease covers a press whose release is lost. */
const requestTimeoutMs = 2000;
/** Presses and turns beyond this many waiting requests are dropped. Releases are always queued. */
const pendingLimit = 16;

const rackEarsKey = "launchpi-rack-ears";

export const areRackEarsShown = () => readStorage(rackEarsKey) !== "off";

const isRelease = (input: DeviceInput) => input.kind !== "dial_turn" && !input.is_pressed;

type DeviceStageProperties = { device: Device; panel: Panel; hardware: Hardware; };

/**
 * The device as it sits on the desk, to scale, with live key images or LED colours. A click presses
 * a key through the daemon, exactly like a finger on the hardware.
 */
const LiveStage: Component<DeviceStageProperties> = (properties) => {
  const store = useInventory();
  // Fixed for the stage's life: `DeviceStage` mounts a new one for another device.
  const surfaceId = properties.device.surface_id;
  const presentationKey = () => `${surfaceId}:${store.presentationVersionFor(surfaceId)}`;
  const [presentation] = createResource(presentationKey, () => fetchDevicePresentation(surfaceId));
  const controls = createMemo(
    () => new Map((presentation.latest?.controls ?? []).map(entry => [entry.key_index, entry])),
  );
  const canPress = () => properties.device.is_enabled && properties.device.status === "connected";

  // Keys and pushes this browser holds down. Each one is released before the page lets go of it.
  const [heldKeys, setHeldKeys] = createSignal<ReadonlySet<number>>(new Set());
  const [heldDials, setHeldDials] = createSignal<ReadonlySet<number>>(new Set());
  const hardwarePressedKeys = createMemo(() => new Set(store.pressedKeysFor(surfaceId)));

  // One request at a time and in order, so a release never reaches the daemon before its press.
  let queue: DeviceInput[] = [];
  let isDraining = false;
  let isMounted = true;

  const drain = async () => {
    if (isDraining) return;

    isDraining = true;
    let next = queue.shift();

    while (next !== undefined) {
      try {
        await sendDeviceInput(surfaceId, next, AbortSignal.timeout(requestTimeoutMs));
      }
      catch (error) {
        const isTimeout = error instanceof DOMException && error.name === "TimeoutError";

        if (isMounted && !isTimeout) {
          store.setError(error instanceof Error ? error.message : "Unable to send the input to the device.");
        }
      }

      next = queue.shift();
    }
    isDraining = false;
  };

  const send = (input: DeviceInput) => {
    if (!isRelease(input) && queue.length >= pendingLimit) return;

    queue.push(input);
    void drain();
  };

  const pressKey = (keyIndex: number, isPressed: boolean) => {
    if (heldKeys().has(keyIndex) === isPressed) return;

    const next = new Set(heldKeys());

    if (isPressed) next.add(keyIndex);
    else next.delete(keyIndex);

    setHeldKeys(next);
    send({ kind: "key", key_index: keyIndex, is_pressed: isPressed });
  };

  const pushDial = (dialIndex: number, isPressed: boolean) => {
    const next = new Set(heldDials());

    if (isPressed) next.add(dialIndex);
    else next.delete(dialIndex);

    setHeldDials(next);
    send({ kind: "dial_press", dial_index: dialIndex, is_pressed: isPressed });
  };

  const releaseAll = () => {
    for (const keyIndex of heldKeys()) pressKey(keyIndex, false);

    for (const dialIndex of heldDials()) pushDial(dialIndex, false);
  };

  const onVisibilityChange = () => {
    if (document.visibilityState === "hidden") releaseAll();
  };

  const renewal = globalThis.setInterval(() => {
    for (const keyIndex of heldKeys()) send({ kind: "key", key_index: keyIndex, is_pressed: true });

    for (const dialIndex of heldDials()) send({ kind: "dial_press", dial_index: dialIndex, is_pressed: true });
  }, holdRenewalMs);

  window.addEventListener("blur", releaseAll);
  document.addEventListener("visibilitychange", onVisibilityChange);
  onCleanup(() => {
    isMounted = false;
    globalThis.clearInterval(renewal);
    window.removeEventListener("blur", releaseAll);
    document.removeEventListener("visibilitychange", onVisibilityChange);
    // Presses and turns made on this stage are stale once it is gone; its releases still go out.
    queue = queue.filter(isRelease);
    releaseAll();
  });

  const [isShowingEars, setIsShowingEars] = createSignal(areRackEarsShown());

  const toggleEars = () => {
    const isNext = !isShowingEars();

    setIsShowingEars(isNext);
    writeStorage(rackEarsKey, isNext ? "on" : "off");
  };

  const isKeyPressed = (keyIndex: number) => heldKeys().has(keyIndex) || hardwarePressedKeys().has(keyIndex);

  return (
    <DeviceDrawing
      hardware={properties.hardware}
      label={properties.device.model}
      isShowingEars={isShowingEars()}
      footer={properties.hardware.kind === "deck" && properties.hardware.ears !== null
        ? (
            <button
              type="button"
              class="toggle-chip ml-auto"
              aria-pressed={isShowingEars()}
              onClick={toggleEars}
            >
              Rack ears
            </button>
          )
        : undefined}
      renderKey={(slot) => {
        const entry = () => controls().get(slot().keyIndex);
        const isPressed = () => isKeyPressed(slot().keyIndex);
        const name = () => entry()?.control.name;
        const place = () => `${slot().row + 1}:${slot().column + 1}`;

        return (
          <KeyCap
            label={`Key ${place()}${name() === undefined ? ", empty" : `, ${name()}`}`}
            isPressed={isPressed()}
            isDisabled={!canPress()}
            style={slot().style}
            onPress={isNextPressed => pressKey(slot().keyIndex, isNextPressed)}
          >
            <KeyFace
              cap={slot().cap}
              control={entry()?.control}
              isPressed={isPressed()}
              isDimmed={entry()?.is_dimmed ?? false}
              resolveColor={store.resolveColor}
            />
          </KeyCap>
        );
      }}
      renderDial={(slot) => {
        const dial = () => panelDial(properties.panel, slot().index);
        const level = () => {
          const current = dial();

          if (current === null) return 0;

          const liveLevels = store.dialLevelsFor(surfaceId);

          return Math.round(dialLevel(current, liveLevels));
        };
        const isPushed = () => heldDials().has(slot().index) || store.pressedDialsFor(surfaceId).has(slot().index);

        return (
          <DialKnob
            label={`Dial ${slot().index + 1}`}
            colorHex={toHex(dial()?.color ?? null, unlitDialColor)}
            level={level()}
            isPressed={isPushed()}
            isDisabled={!canPress()}
            style={slot().style}
            knobStyle={slot().knobStyle}
            onTurn={detents => send({ kind: "dial_turn", dial_index: slot().index, detents })}
            onPush={isPressed => pushDial(slot().index, isPressed)}
          />
        );
      }}
    />
  );
};

/**
 * One stage per device: moving to another device unmounts the stage, which releases its keys there,
 * and every request a stage makes goes to the device it was made for.
 */
export const DeviceStage: Component<DeviceStageProperties> = properties => (
  <Show when={properties.device.surface_id} keyed>
    <LiveStage device={properties.device} panel={properties.panel} hardware={properties.hardware} />
  </Show>
);
