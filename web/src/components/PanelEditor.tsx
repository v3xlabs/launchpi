import { FiPlus } from "solid-icons/fi";
import { Component, createMemo, createSignal, For, Show } from "solid-js";

import { Control, panelDial } from "../api/inventory";
import { useInventory } from "../context/InventoryContext";
import { PanelDraft } from "../context/panelDraft";
import { toHex } from "../utils/rendered";
import { DeviceDrawing } from "./device/DeviceDrawing";
import { areRackEarsShown } from "./device/DeviceStage";
import { DialFace, unlitDialColor } from "./device/DialFace";
import { Hardware, hasKeyAt } from "./device/hardware";
import { KeyFace } from "./device/KeyFace";
import { LookTab, PanelInspector } from "./PanelInspector";

const cellKey = (column: number, row: number) => `${column}:${row}`;

export const PanelEditor: Component<{ draft: PanelDraft; hardware: Hardware; label: string; }> = (properties) => {
  const store = useInventory();
  const [lookTab, setLookTab] = createSignal<LookTab>("look");
  const controls = createMemo(() => new Map<string, Control>(
    (properties.draft.panel()?.controls ?? []).map(control => [cellKey(control.position.column, control.position.row), control]),
  ));
  const capless = () =>
    (properties.draft.panel()?.controls ?? []).filter(control => !hasKeyAt(properties.hardware, control.position.column, control.position.row));
  const isKeySelected = (column: number, row: number) => {
    const selection = properties.draft.selection();

    return selection?.kind === "key" && selection.control.position.column === column && selection.control.position.row === row;
  };
  const isDialSelected = (index: number) => {
    const selection = properties.draft.selection();

    return selection?.kind === "dial" && selection.dial.index === index;
  };

  return (
    <Show when={properties.draft.panel()}>
      {panel => (
        <div class="grid gap-4">
          <div class="surface">
            <DeviceDrawing
              hardware={properties.hardware}
              label={properties.label}
              isShowingEars={areRackEarsShown()}
              maxHeight="60dvh"
              footer={store.clipboard()
                ? (
                    <span class="flex min-w-0 flex-1 items-center gap-2" role="status">
                      <span class="truncate">{`Copied ${store.clipboard()?.name}`}</span>
                      <span class="flex shrink-0 items-center gap-1">
                        <kbd class="kbd">Ctrl+V</kbd>
                        to paste
                      </span>
                      <button type="button" class="link-button" onClick={() => store.clearClipboard()}>
                        Clear
                      </button>
                    </span>
                  )
                : undefined}
              renderKey={(slot) => {
                const control = () => controls().get(cellKey(slot().column, slot().row));
                const place = () => `${slot().row + 1}:${slot().column + 1}`;
                const isSelected = () => isKeySelected(slot().column, slot().row);
                const isPressed = () => lookTab() === "pressed" && isSelected();

                return (
                  <button
                    type="button"
                    class="device-key"
                    style={slot().style}
                    aria-label={control() === undefined ? `Add a key at ${place()}` : `Edit key ${place()}, ${control()?.name}`}
                    data-selected={isSelected() ? "" : undefined}
                    aria-pressed={isSelected()}
                    data-pressed={isPressed() ? "" : undefined}
                    onClick={() => properties.draft.selectKey(slot().column, slot().row)}
                    onFocus={() => properties.draft.focusKey(slot().column, slot().row)}
                  >
                    <KeyFace
                      cap={slot().cap}
                      control={control()}
                      isPressed={isPressed()}
                      isDimmed={false}
                      resolveColor={store.resolveColor}
                    >
                      <span class="device-add" aria-hidden="true">
                        <FiPlus class="size-[40%]" />
                      </span>
                    </KeyFace>
                  </button>
                );
              }}
              renderDial={(slot) => {
                const dial = () => panelDial(panel(), slot().index);
                const hasPlacement = () => properties.draft.dials().some(placement => placement.index === slot().index);

                return (
                  <button
                    type="button"
                    class="device-dial"
                    style={slot().style}
                    aria-label={dial() === null ? `Add dial ${slot().index + 1}` : `Edit dial ${slot().index + 1}`}
                    disabled={dial() === null && !hasPlacement()}
                    data-selected={isDialSelected(slot().index) ? "" : undefined}
                    aria-pressed={isDialSelected(slot().index)}
                    onClick={() =>
                      (dial() === null ? properties.draft.addDial(slot().index) : properties.draft.selectDial(slot().index))}
                  >
                    <DialFace
                      colorHex={toHex(dial()?.color ?? null, unlitDialColor)}
                      level={Math.round(dial()?.level ?? 0)}
                      knobStyle={slot().knobStyle}
                    />
                  </button>
                );
              }}
            />
            <Show when={capless().length > 0}>
              <div class="device-hint justify-start">
                <span>Undrawn keys</span>
                <For each={capless()}>
                  {control => (
                    <button
                      type="button"
                      class="link-button"
                      onClick={() => properties.draft.selectKey(control.position.column, control.position.row)}
                    >
                      {`Key ${control.position.row + 1}:${control.position.column + 1}, ${control.name}`}
                    </button>
                  )}
                </For>
              </div>
            </Show>
          </div>
          <PanelInspector
            panel={panel()}
            dials={properties.draft.dials()}
            selection={properties.draft.selection()}
            onPanelMutate={properties.draft.mutatePanel}
            onAddDial={properties.draft.addDial}
            onControlMutate={properties.draft.mutateSelectedControl}
            onCopyControl={properties.draft.copySelectedControl}
            onRemoveControl={properties.draft.removeControl}
            onDialColorChange={properties.draft.setDialColor}
            onDialLevelChange={properties.draft.setDialLevel}
            lookTab={lookTab()}
            onLookTabChange={setLookTab}
          />
        </div>
      )}
    </Show>
  );
};
