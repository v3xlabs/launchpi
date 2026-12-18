import * as DropdownMenu from "@kobalte/core/dropdown-menu";
import { FiCheck, FiChevronDown } from "solid-icons/fi";
import { Component, createMemo, createSignal, createUniqueId, For, Show } from "solid-js";

import { Control, Device, isPanelCompatible, Panel, panelDial } from "../api/inventory";
import { useInventory } from "../context/InventoryContext";
import { createNearView, WatchNear } from "../utils/nearView";
import { toHex } from "../utils/rendered";
import { DeviceBody, frameOf } from "./device/DeviceBody";
import { DialFace, unlitDialColor } from "./device/DialFace";
import { Hardware } from "./device/hardware";
import { KeyFace } from "./device/KeyFace";
import { mm } from "./device/mm";

const previewWidth = "min(24rem, 100vw - 4rem)";
const previewHeight = "8rem";

const PanelOnDevice: Component<{ panel: Panel; hardware: Hardware; watchNear: WatchNear; }> = (properties) => {
  const store = useInventory();
  const frame = createMemo(() => frameOf(properties.hardware, false));
  const controls = createMemo(() => new Map<string, Control>(
    properties.panel.controls.map(control => [`${control.position.column}:${control.position.row}`, control]),
  ));
  const pxPerMm = () => `min(calc(${previewWidth} / ${frame().widthMm}), calc(${previewHeight} / ${frame().heightMm}))`;
  const [isNear, setIsNear] = createSignal(false);

  return (
    <span
      ref={element => properties.watchNear(element, setIsNear)}
      class="block"
      style={{ "--mm": pxPerMm(), "width": mm(frame().widthMm), "height": mm(frame().heightMm) }}
    >
      <Show when={isNear()}>
        <DeviceBody
          hardware={properties.hardware}
          isShowingEars={false}
          pxPerMm={pxPerMm()}
          renderKey={slot => (
            <span class="device-key" style={slot().style}>
              <KeyFace
                cap={slot().cap}
                control={controls().get(`${slot().column}:${slot().row}`)}
                isPressed={false}
                isDimmed={false}
                resolveColor={store.resolveColor}
              />
            </span>
          )}
          renderDial={(slot) => {
            const dial = () => panelDial(properties.panel, slot().index);

            return (
              <span class="device-dial" style={slot().style}>
                <DialFace
                  colorHex={toHex(dial()?.color ?? null, unlitDialColor)}
                  level={Math.round(dial()?.level ?? 0)}
                  knobStyle={slot().knobStyle}
                />
              </span>
            );
          }}
        />
      </Show>
    </span>
  );
};

export const PanelPicker: Component<{ device: Device; hardware: Hardware; }> = (properties) => {
  const store = useInventory();
  const labelId = createUniqueId();
  const triggerId = createUniqueId();
  const panels = createMemo(() => store.inventory().panels.filter(panel => isPanelCompatible(properties.device, panel)));
  const activePanel = () => panels().find(panel => panel.panel_id === properties.device.active_panel_id);
  const watchNear = createNearView("50% 0px");

  return (
    <div class="flex min-w-0 items-center gap-3">
      <span id={labelId} class="font-medium text-soft">Panel</span>
      <DropdownMenu.Root placement="bottom-start" gutter={6}>
        <DropdownMenu.Trigger
          id={triggerId}
          class="field-input flex w-auto items-center gap-2"
          aria-labelledby={`${labelId} ${triggerId}`}
          disabled={panels().length === 0}
        >
          <span class="truncate">
            {activePanel()?.name ?? (panels().length > 0 ? "Select a panel" : "No compatible panels")}
          </span>
          <FiChevronDown class="size-4 shrink-0 text-muted" />
        </DropdownMenu.Trigger>
        <DropdownMenu.Portal>
          <DropdownMenu.Content class="popover panel-picker" aria-labelledby={labelId}>
            <DropdownMenu.RadioGroup
              value={properties.device.active_panel_id ?? undefined}
              onChange={panelId => void store.assignPanel(properties.device.surface_id, panelId)}
            >
              <For each={panels()}>
                {panel => (
                  <DropdownMenu.RadioItem
                    class="panel-option"
                    value={panel.panel_id}
                    textValue={panel.name}
                    closeOnSelect
                  >
                    <span class="panel-option-preview" aria-hidden="true">
                      <PanelOnDevice panel={panel} hardware={properties.hardware} watchNear={watchNear} />
                    </span>
                    <span class="flex items-center gap-2">
                      <DropdownMenu.ItemLabel class="min-w-0 flex-1 truncate">{panel.name}</DropdownMenu.ItemLabel>
                      <DropdownMenu.ItemIndicator aria-hidden="true">
                        <FiCheck class="size-3.5" />
                      </DropdownMenu.ItemIndicator>
                    </span>
                  </DropdownMenu.RadioItem>
                )}
              </For>
            </DropdownMenu.RadioGroup>
          </DropdownMenu.Content>
        </DropdownMenu.Portal>
      </DropdownMenu.Root>
    </div>
  );
};
