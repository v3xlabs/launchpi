import { Link } from "@tanstack/solid-router";
import { Component, createMemo, createSignal, For, Match, Show, Suspense, Switch } from "solid-js";

import { Device, displayName, Panel, panelDial } from "../api/inventory";
import { useInventory } from "../context/InventoryContext";
import { DeviceTreeEntry } from "../utils/deviceTree";
import { createNearView, WatchNear } from "../utils/nearView";
import { toHex } from "../utils/rendered";
import { frameOf } from "./device/DeviceBody";
import { DevicePicture } from "./device/DevicePicture";
import { unlitDialColor } from "./device/DialFace";
import { Hardware, hardwareFor } from "./device/hardware";
import { createLivePresentation } from "./device/livePresentation";
import { areRackEarsShown } from "./device/rackEars";
import { DeviceImage } from "./DeviceImage";
import { StatusLabel } from "./StatusDot";

const fullRowAspectRatio = 3;

type Drawing = { hardware: Hardware; pxPerMm: string; };

const DarkDrawing: Component<{ drawing: Drawing; }> = properties => (
  <DevicePicture
    hardware={properties.drawing.hardware}
    isShowingEars={areRackEarsShown()}
    pxPerMm={properties.drawing.pxPerMm}
    keyAt={() => ({ control: undefined, isPressed: false, isDimmed: true })}
    dialAt={() => ({ colorHex: unlitDialColor, level: 0, isPressed: false })}
  />
);

const LiveDrawing: Component<{ drawing: Drawing; panel: Panel; surfaceId: string; }> = (properties) => {
  const live = createLivePresentation(properties.surfaceId);

  return (
    <DevicePicture
      hardware={properties.drawing.hardware}
      isShowingEars={areRackEarsShown()}
      pxPerMm={properties.drawing.pxPerMm}
      keyAt={(slot) => {
        const entry = live.controlAt(slot.keyIndex);

        return { control: entry?.control, isPressed: live.isKeyDown(slot.keyIndex), isDimmed: entry?.is_dimmed ?? false };
      }}
      dialAt={(index) => {
        const dial = panelDial(properties.panel, index);

        return {
          colorHex: toHex(dial?.color ?? null, unlitDialColor),
          level: dial === null ? 0 : live.levelOf(dial),
          isPressed: live.isDialDown(index),
        };
      }}
    />
  );
};

type TileFocus = { isNeighbour: (surfaceId: string) => boolean; enter: (surfaceId: string) => void; };

const DeviceTile: Component<{ device: Device; via: Device | null; watchNear: WatchNear; focus: TileFocus; }> = (properties) => {
  const store = useInventory();
  const [isNear, setIsNear] = createSignal(false);
  const drawing = createMemo(() => {
    const hardware = hardwareFor(properties.device);

    if (hardware === null) return null;

    const frame = frameOf(hardware, areRackEarsShown());

    return {
      hardware,
      pxPerMm: `min(calc(100cqw / ${frame.widthMm}), calc(100cqh / ${frame.heightMm}))`,
      heightPerWidth: frame.heightMm / frame.widthMm,
      isWide: frame.widthMm / frame.heightMm > fullRowAspectRatio,
    };
  });
  const activePanel = () => store.inventory().panels.find(panel => panel.panel_id === properties.device.active_panel_id) ?? null;
  const shownPanel = () => (properties.device.status === "connected" ? activePanel() : null);

  return (
    <div
      ref={element => properties.watchNear(element, setIsNear)}
      class="device-tile-slot surface"
      data-wide={drawing()?.isWide ? "" : undefined}
      style={{ "--height-per-width": drawing()?.heightPerWidth }}
    >
      <Show when={isNear() || properties.focus.isNeighbour(properties.device.surface_id)}>
        <Link
          to="/devices/$surfaceId"
          params={{ surfaceId: properties.device.surface_id }}
          class="device-tile"
          onFocus={() => properties.focus.enter(properties.device.surface_id)}
        >
          <span class="device-tile-stage" aria-hidden="true">
            <Show when={drawing()} fallback={<DeviceImage model={properties.device.model} class="size-full" />}>
              {shown => (
                <Show when={shownPanel()} fallback={<DarkDrawing drawing={shown()} />}>
                  {panel => (
                    <Suspense fallback={<DarkDrawing drawing={shown()} />}>
                      <LiveDrawing drawing={shown()} panel={panel()} surfaceId={properties.device.surface_id} />
                    </Suspense>
                  )}
                </Show>
              )}
            </Show>
          </span>
          <span class="grid min-w-0 content-end">
            <span class="row-title">{displayName(properties.device.name)}</span>
            <span class="flex min-w-0 items-center gap-x-4 overflow-hidden whitespace-nowrap text-muted">
              <StatusLabel status={properties.device.status} />
              <Show when={activePanel()}>{panel => <span class="truncate text-soft">{panel().name}</span>}</Show>
              <Show when={properties.via}>{via => <span class="truncate">{displayName(via().name)}</span>}</Show>
            </span>
          </span>
        </Link>
      </Show>
    </div>
  );
};

export const DeviceGrid: Component<{ entries: DeviceTreeEntry[]; }> = (properties) => {
  const watchNear = createNearView("50% 0px");
  const tileOrder = createMemo(() => new Map(
    properties.entries
      .flatMap(entry => (entry.kind === "device" ? [entry.device] : entry.children))
      .map((device, index) => [device.surface_id, index]),
  ));
  const [focusedIndex, setFocusedIndex] = createSignal<number | null>(null);
  const focus: TileFocus = {
    isNeighbour: (surfaceId) => {
      const index = tileOrder().get(surfaceId);
      const focused = focusedIndex();

      return index !== undefined && focused !== null && Math.abs(index - focused) <= 1;
    },
    enter: surfaceId => setFocusedIndex(tileOrder().get(surfaceId) ?? null),
  };

  return (
    <div class="device-grid">
      <For each={properties.entries}>
        {entry => (
          <Switch>
            <Match when={entry.kind === "device" && entry}>
              {single => (
                <DeviceTile
                  device={single().device}
                  via={single().via}
                  watchNear={watchNear}
                  focus={focus}
                />
              )}
            </Match>
            <Match when={entry.kind === "group" && entry}>
              {group => (
                <div class="device-grid-group">
                  <h2 class="col-span-full label-sm">{displayName(group().link.name)}</h2>
                  <For each={group().children}>
                    {child => (
                      <DeviceTile
                        device={child}
                        via={null}
                        watchNear={watchNear}
                        focus={focus}
                      />
                    )}
                  </For>
                </div>
              )}
            </Match>
          </Switch>
        )}
      </For>
    </div>
  );
};
