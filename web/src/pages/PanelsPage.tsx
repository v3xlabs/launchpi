import { Link, useNavigate } from "@tanstack/solid-router";
import { FiCheck, FiGrid, FiPlus } from "solid-icons/fi";
import { Component, createMemo, createSignal, For, Show } from "solid-js";

import { Device, dialsForPanel, displayName, layoutLabel, Panel } from "../api/inventory";
import { ConfigProblemNotice } from "../components/ConfigProblemList";
import { gridOf, Hardware, hardwareFor, hasKeyAt, measuredHardwareNewestFirst, plainHardware } from "../components/device/hardware";
import { InfoTip } from "../components/InfoTip";
import { CopyConfigItems, MenuItem, MenuSeparator, OverflowMenu } from "../components/Menu";
import { PageHeader } from "../components/PageHeader";
import { PanelEditor } from "../components/PanelEditor";
import { PanelThumbnail } from "../components/PanelPreview";
import { StatusLabel } from "../components/StatusDot";
import { useInventory } from "../context/InventoryContext";
import { CellSelection, createPanelDraft } from "../context/panelDraft";
import { CreatePanelDialog } from "../dialogs/CreatePanelDialog";
import { DeletePanelDialog } from "../dialogs/DeletePanelDialog";
import { countOf } from "../utils/plural";

const DeviceNames: Component<{ devices: Device[]; }> = properties => (
  <Show when={properties.devices[0]}>
    {first => (
      <span class="inline-flex min-w-0 items-center gap-1.5">
        <StatusLabel status={first().status} label={displayName(first().name)} />
        <Show when={properties.devices.length > 1}>
          <span class="text-muted tabular-nums">{`+${properties.devices.length - 1}`}</span>
        </Show>
      </span>
    )}
  </Show>
);

const PanelSize: Component<{ panel: Panel; }> = properties => (
  <>
    <span class="tabular-nums">{layoutLabel(properties.panel.layout)}</span>
    <Show when={properties.panel.dials.length > 0}>
      <span class="tabular-nums">{countOf(properties.panel.dials.length, "dial")}</span>
    </Show>
  </>
);

export const PanelsPage: Component = () => (
  <div class="page">
    <PanelsOverview />
  </div>
);

export const PanelPage: Component<{
  panelId: string;
  cell: CellSelection | null;
  onCellChange: (cell: CellSelection | null) => void;
}> = (properties) => {
  const store = useInventory();
  const navigate = useNavigate();
  const [isDeleting, setIsDeleting] = createSignal(false);
  const assignedDevices = createMemo(() =>
    store.inventory().devices.filter(device => device.active_panel_id === properties.panelId),
  );
  const draft = createPanelDraft({
    panelId: () => properties.panelId,
    cell: () => properties.cell,
    onCellChange: cell => properties.onCellChange(cell),
    hasCell: (column, row) => {
      const body = hardware();

      return body === null || hasKeyAt(body, column, row);
    },
  });

  const hardware = createMemo((): Hardware | null => {
    const panel = draft.panel();

    if (panel === null) return null;

    const { columns, rows } = panel.layout;
    const isFitting = (body: Hardware) =>
      gridOf(body).columns === columns && gridOf(body).rows === rows
      && (panel.dials.length === 0 || (body.kind === "deck" && body.dials.length > 0));

    return [...assignedDevices().map(hardwareFor), ...measuredHardwareNewestFirst].find((body): body is Hardware => body !== null && isFitting(body))
      ?? plainHardware(columns, rows, draft.dials());
  });

  return (
    <div class="page">
      <Show when={draft.panel()} fallback={<PanelsOverview />}>
        {panel => (
          <>
            <PageHeader
              mark={<FiGrid class="size-5" />}
              title={(
                <>
                  <span class="truncate">{panel().name}</span>
                  <Show when={draft.isDirty()}>
                    <span class="unsaved">
                      <span class="status-dot size-2 bg-amber-500" aria-hidden="true" />
                      Unsaved
                    </span>
                  </Show>
                </>
              )}
              meta={(
                <>
                  <PanelSize panel={panel()} />
                  <Show when={assignedDevices().length > 0}>
                    <span class="inline-flex min-w-0 items-center gap-1.5">
                      On
                      <DeviceNames devices={assignedDevices()} />
                    </span>
                  </Show>
                </>
              )}
              actions={(
                <>
                  <InfoTip label="Keyboard shortcuts">
                    Ctrl/Cmd+C copies the selected key, Ctrl/Cmd+V pastes on the focused key, Delete
                    removes it, Esc clears the selection.
                  </InfoTip>
                  <button
                    type="button"
                    class="primary-button"
                    onClick={() => void draft.save()}
                    disabled={store.isSaving() || !draft.isDirty()}
                  >
                    <FiCheck class="size-4" />
                    {store.isSaving() ? "Saving..." : "Save"}
                  </button>
                  <OverflowMenu label={`More actions for ${panel().name}`}>
                    <CopyConfigItems path={`/api/panels/${encodeURIComponent(panel().panel_id)}/config`} />
                    <MenuSeparator />
                    <MenuItem isDanger onSelect={() => setIsDeleting(true)}>Delete panel</MenuItem>
                  </OverflowMenu>
                  <DeletePanelDialog
                    panel={panel()}
                    isOpen={isDeleting()}
                    onOpenChange={setIsDeleting}
                    onDeleted={() => navigate({ to: "/panels" })}
                  />
                </>
              )}
            />

            <ConfigProblemNotice panelId={panel().panel_id} />

            <Show when={hardware()}>
              {current => <PanelEditor draft={draft} hardware={current()} label={panel().name} />}
            </Show>
          </>
        )}
      </Show>
    </div>
  );
};

const PanelTile: Component<{ panel: Panel; }> = (properties) => {
  const store = useInventory();
  const pressedKeys = createMemo(() => store.pressedKeysForPanel(properties.panel.panel_id));
  const dialLevels = createMemo(() => store.dialLevelsForPanel(properties.panel.panel_id));
  const pressedDials = createMemo(() => store.pressedDialsForPanel(properties.panel.panel_id));
  const assignedDevices = createMemo(() =>
    store.inventory().devices.filter(device => device.active_panel_id === properties.panel.panel_id));

  return (
    <Link
      to="/panels/$panelId"
      params={{ panelId: properties.panel.panel_id }}
      class="surface grid gap-3 p-4"
    >
      <div class="grid h-40 place-items-center">
        <div class="w-full">
          <PanelThumbnail
            panel={properties.panel}
            dials={dialsForPanel(store.inventory().devices, properties.panel.layout)}
            pressedKeys={pressedKeys()}
            dialLevels={dialLevels()}
            pressedDials={pressedDials()}
          />
        </div>
      </div>
      <div class="flex items-center gap-3">
        <span class="min-w-0 flex-1">
          <span class="row-title block">{properties.panel.name}</span>
          <span class="flex items-center gap-4 text-muted">
            <PanelSize panel={properties.panel} />
          </span>
        </span>
        <Show
          when={assignedDevices().length > 0}
          fallback={<span class="shrink-0 text-muted">Not on a device</span>}
        >
          <DeviceNames devices={assignedDevices()} />
        </Show>
      </div>
    </Link>
  );
};

const PanelsOverview: Component = () => {
  const store = useInventory();

  return (
    <>
      <PageHeader
        mark={<FiGrid class="size-5" />}
        title="Panels"
        meta={<span class="tabular-nums">{countOf(store.inventory().panels.length, "panel")}</span>}
        actions={(
          <CreatePanelDialog triggerClass="primary-button">
            <FiPlus class="size-4" />
            New panel
          </CreatePanelDialog>
        )}
      />
      <Show
        when={store.inventory().panels.length > 0}
        fallback={(
          <div class="surface">
            <p class="empty">No panels</p>
          </div>
        )}
      >
        <div class="grid items-start gap-4 sm:grid-cols-2">
          <For each={store.inventory().panels}>{panel => <PanelTile panel={panel} />}</For>
        </div>
      </Show>
    </>
  );
};
