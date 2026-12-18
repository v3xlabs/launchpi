import { Link, useNavigate } from "@tanstack/solid-router";
import { FiAlertCircle, FiChevronRight, FiGrid, FiHardDrive, FiList, FiPlus } from "solid-icons/fi";
import { Component, createEffect, createMemo, createSignal, For, Index, Match, Show, Switch } from "solid-js";

import {
  connectionKindLabels,
  Device,
  deviceGridLayout,
  DiscoveredDevice,
  displayName,
  LogEntry,
  Panel,
} from "../api/inventory";
import { ConfigProblemNotice } from "../components/ConfigProblemList";
import { DeviceStage } from "../components/device/DeviceStage";
import { hardwareFor, hasRackEars } from "../components/device/hardware";
import { areRackEarsShown, toggleRackEars } from "../components/device/rackEars";
import { DeviceDisplayControls } from "../components/DeviceDisplayControls";
import { DeviceGrid } from "../components/DeviceGrid";
import { DeviceImage } from "../components/DeviceImage";
import { CheckboxMenuItem, CopyConfigItems, MenuItem, MenuSeparator, OverflowMenu } from "../components/Menu";
import { NoPanelNotice } from "../components/NoPanelNotice";
import { PageHeader } from "../components/PageHeader";
import { PanelPicker } from "../components/PanelPicker";
import { StatusLabel } from "../components/StatusDot";
import { useInventory } from "../context/InventoryContext";
import { AddDeviceDialog } from "../dialogs/AddDeviceDialog";
import { SupportedDevicesDialog } from "../dialogs/SupportedDevicesDialog";
import { deviceTree } from "../utils/deviceTree";
import { countOf } from "../utils/plural";
import { readStorage, writeStorage } from "../utils/storage";

export const DevicesPage: Component<{ surfaceId?: string; }> = (properties) => {
  const store = useInventory();
  const device = createMemo(
    () => store.inventory().devices.find(entry => entry.surface_id === properties.surfaceId) ?? null,
  );

  return (
    <div class="page">
      <Show when={device()} fallback={<DevicesOverview />}>
        {current => <DeviceDetail device={current()} />}
      </Show>
    </div>
  );
};

const DeviceDetail: Component<{ device: Device; }> = (properties) => {
  const store = useInventory();
  const navigate = useNavigate();

  const name = () => displayName(properties.device.name);
  const children = () =>
    store.inventory().devices.filter(entry => entry.parent_surface_id === properties.device.surface_id);
  const parent = () =>
    store.inventory().devices.find(entry => entry.surface_id === properties.device.parent_surface_id) ?? null;
  const activePanel = (): Panel | null =>
    store.inventory().panels.find(panel => panel.panel_id === properties.device.active_panel_id) ?? null;

  const hardware = createMemo(() => hardwareFor(properties.device));
  const hasEars = () => {
    const current = hardware();

    return current !== null && hasRackEars(current);
  };

  const remove = async () => {
    await store.removeDevice(properties.device.surface_id);
    navigate({ to: "/devices" });
  };

  return (
    <>
      <PageHeader
        mark={<DeviceImage model={properties.device.model} class="h-10 w-10 p-0.5" />}
        title={<span class="truncate">{name()}</span>}
        meta={(
          <>
            <StatusLabel status={properties.device.status} />
            <span>{connectionKindLabels[properties.device.connection_kind]}</span>
          </>
        )}
        actions={(
          <>
            <button
              type="button"
              class="secondary-button"
              onClick={() =>
                void store.setDeviceEnabled(properties.device.surface_id, !properties.device.is_enabled)}
              disabled={store.isSaving()}
            >
              {properties.device.is_enabled ? "Disable" : "Enable"}
            </button>
            <OverflowMenu label={`More actions for ${name()}`}>
              <Show when={hasEars()}>
                <CheckboxMenuItem isChecked={areRackEarsShown()} onChange={toggleRackEars}>
                  Rack ears
                </CheckboxMenuItem>
                <MenuSeparator />
              </Show>
              <CopyConfigItems path={`/api/devices/${encodeURIComponent(properties.device.surface_id)}/config`} />
              <MenuSeparator />
              <MenuItem isDanger isDisabled={store.isSaving()} onSelect={() => void remove()}>
                Remove
              </MenuItem>
            </OverflowMenu>
          </>
        )}
      />

      <div class="grid gap-4">
        <ConfigProblemNotice
          surfaceId={properties.device.surface_id}
          omit={["missing_panel", "panel_does_not_fit"]}
        />
        <Show when={properties.device.last_error}>
          {message => (
            <div role="alert" class="alert">
              <FiAlertCircle class="size-4 shrink-0" />
              <span class="min-w-0 flex-1">{message()}</span>
              <Show when={properties.device.status === "unavailable" || properties.device.status === "connecting"}>
                <span class="shrink-0 tabular-nums">Retrying every 5 s</span>
              </Show>
            </div>
          )}
        </Show>
        <div class="surface">
          <Show when={hardware()}>
            {drawing => (
              <>
                <div class="flex items-center gap-3 px-4 py-3">
                  <PanelPicker device={properties.device} hardware={drawing()} />
                  <Show when={activePanel()}>
                    {panel => (
                      <Link to="/panels/$panelId" params={{ panelId: panel().panel_id }} class="link-button ml-auto">
                        Edit panel
                        <FiChevronRight class="size-3.5" />
                      </Link>
                    )}
                  </Show>
                </div>
                <Show when={activePanel()} fallback={<NoPanelNotice requestedPanelId={properties.device.requested_panel_id} />}>
                  {panel => <DeviceStage device={properties.device} panel={panel()} hardware={drawing()} />}
                </Show>
              </>
            )}
          </Show>

          <Show when={children().length > 0}>
            <div classList={{ "rows border-hairline": true, "border-t": !!deviceGridLayout(properties.device.layout) }}>
              <For each={children()}>{child => <DeviceRow device={child} />}</For>
            </div>
          </Show>
          <div
            classList={{
              "grid border-t border-hairline": true,
              "sm:grid-cols-2": properties.device.capabilities.supports_brightness,
            }}
          >
            <Show when={properties.device.capabilities.supports_brightness}>
              <DeviceDisplayControls device={properties.device} />
            </Show>
            <dl
              classList={{
                "grid content-start grid-cols-[6rem_1fr] gap-y-2 px-4 py-4": true,
                "border-t border-hairline sm:border-t-0 sm:border-l": properties.device.capabilities.supports_brightness,
              }}
            >
              <dt class="text-muted">Model</dt>
              <dd class="text-soft">{properties.device.model}</dd>
              <Show when={properties.device.connection_kind === "network"}>
                <dt class="text-muted">Host</dt>
                <dd class="text-soft tabular-nums">{properties.device.host}</dd>
                <dt class="text-muted">Port</dt>
                <dd class="text-soft tabular-nums">{properties.device.port}</dd>
              </Show>
              <dt class="text-muted">Serial</dt>
              <Show when={properties.device.serial_number} fallback={<dd class="text-muted">Not reported</dd>}>
                {serial => <dd class="text-soft tabular-nums">{serial()}</dd>}
              </Show>
              <Show when={parent()}>
                {dock => (
                  <>
                    <dt class="text-muted">Via</dt>
                    <dd class="flex min-w-0 flex-wrap items-center gap-x-4 text-soft">
                      <Link
                        to="/devices/$surfaceId"
                        params={{ surfaceId: dock().surface_id }}
                        class="transition-colors hover:text-slate-900 dark:hover:text-slate-100"
                      >
                        {displayName(dock().name)}
                      </Link>
                      <StatusLabel status={dock().status} />
                      <span class="tabular-nums">{`${dock().host}:${dock().port}`}</span>
                    </dd>
                  </>
                )}
              </Show>
            </dl>
          </div>
        </div>
      </div>
      <DeviceLog surfaceId={properties.device.surface_id} />
    </>
  );
};

const pad = (value: number, length = 2) => String(value).padStart(length, "0");

const logTime = (atMs: number): string => {
  const at = new Date(atMs);

  return `${pad(at.getHours())}:${pad(at.getMinutes())}:${pad(at.getSeconds())}.${pad(
    at.getMilliseconds(),
    3,
  )}`;
};

type LogRow = { entry: LogEntry; count: number; };

// A reconnect loop alternates two messages, so a repeat also joins the row before the last one;
// that keeps the loop at two rows instead of one row per attempt.
const groupRepeats = (entries: LogEntry[]): LogRow[] => {
  const rows: LogRow[] = [];

  for (const entry of entries) {
    const repeated = rows
      .slice(-2)
      .find(row => row.entry.message === entry.message && row.entry.level === entry.level);

    if (repeated === undefined) rows.push({ entry, count: 1 });
    else {
      repeated.entry = entry;
      repeated.count += 1;
    }
  }

  return rows;
};

const DeviceLog: Component<{ surfaceId: string; }> = (properties) => {
  const store = useInventory();
  const rows = createMemo(() => groupRepeats(store.logsFor(properties.surfaceId)));
  const [isPinned, setIsPinned] = createSignal(true);
  let container: HTMLDivElement | undefined;

  const onScroll = () => {
    if (container === undefined) return;

    setIsPinned(container.scrollHeight - container.scrollTop - container.clientHeight < 24);
  };

  // Tails like a terminal: follow new lines unless the reader has scrolled up to look at something.
  createEffect(() => {
    const rowCount = rows().length;

    if (container !== undefined && rowCount > 0 && isPinned())
      container.scrollTop = container.scrollHeight;
  });

  return (
    <section>
      <div class="section-head">
        <h2 class="label-sm">Activity</h2>
        <Show when={rows().length > 0}>
          <span class="ml-auto text-muted tabular-nums">{countOf(store.logsFor(properties.surfaceId).length, "event")}</span>
        </Show>
      </div>
      <div class="surface overflow-hidden">
        <Show when={rows().length > 0} fallback={<p class="empty">No events</p>}>
          <div class="log" ref={element => (container = element)} onScroll={onScroll}>
            <Index each={rows()}>
              {row => (
                <div class="log-row" data-level={row().entry.level}>
                  <span class="log-time">{logTime(row().entry.at_ms)}</span>
                  <span class="log-message">
                    {row().entry.message.charAt(0).toUpperCase() + row().entry.message.slice(1)}
                  </span>
                  <span class="log-count">{row().count > 1 ? `${row().count}x` : ""}</span>
                </div>
              )}
            </Index>
          </div>
        </Show>
      </div>
    </section>
  );
};

const RowText: Component<{ name: string; host?: string | null; connection?: string; title?: string; }> = properties => (
  <span class="min-w-0 flex-1" title={properties.title}>
    <span class="row-title block">{properties.name}</span>
    <span class="row-meta flex flex-wrap gap-x-4">
      <Show when={properties.host}>
        <span class="truncate tabular-nums">{properties.host}</span>
      </Show>
      <Show when={properties.connection}>
        <span class="truncate">{properties.connection}</span>
      </Show>
    </span>
  </span>
);

const DeviceRow: Component<{ device: Device; via?: Device | null; isChild?: boolean; }> = (properties) => {
  const store = useInventory();
  const name = () => displayName(properties.device.name);
  const activePanel = () =>
    store.inventory().panels.find(panel => panel.panel_id === properties.device.active_panel_id) ?? null;
  const connection = () => {
    if (properties.via) return displayName(properties.via.name);

    if (properties.device.parent_surface_id === null) return connectionKindLabels[properties.device.connection_kind];

    return undefined;
  };

  return (
    <div classList={{ "@container row transition-colors hover:bg-raised/60": true, "pl-10": properties.isChild }}>
      <Link
        to="/devices/$surfaceId"
        params={{ surfaceId: properties.device.surface_id }}
        class="flex min-w-0 flex-1 items-center gap-4"
      >
        <DeviceImage model={properties.device.model} class="h-9 w-14 @max-md:hidden" />
        <RowText name={name()} host={properties.device.host} connection={connection()} />
        <span class="w-28 shrink-0 @max-md:w-auto">
          <StatusLabel status={properties.device.status} />
        </span>
        <span class="w-24 shrink-0 truncate @max-xl:hidden">
          <Show when={activePanel()} fallback={<span class="text-muted">No panel</span>}>
            {panel => <span class="text-soft">{panel().name}</span>}
          </Show>
        </span>
      </Link>
      <OverflowMenu label={`More actions for ${name()}`}>
        <MenuItem
          isDisabled={store.isSaving()}
          onSelect={() => void store.setDeviceEnabled(properties.device.surface_id, !properties.device.is_enabled)}
        >
          {properties.device.is_enabled ? "Disable" : "Enable"}
        </MenuItem>
        <CopyConfigItems path={`/api/devices/${encodeURIComponent(properties.device.surface_id)}/config`} />
        <MenuSeparator />
        <MenuItem
          isDanger
          isDisabled={store.isSaving()}
          onSelect={() => void store.removeDevice(properties.device.surface_id)}
        >
          Remove
        </MenuItem>
      </OverflowMenu>
    </div>
  );
};

const isSameEndpoint = (device: Device, discovered: DiscoveredDevice): boolean =>
  device.connection_kind === "network" && discovered.connection_kind === "network"
  && (device.serial_number !== null && discovered.serial_number !== null
    ? device.serial_number === discovered.serial_number
    : device.host === discovered.host && device.port === discovered.port);

const DiscoveredRow: Component<{ discovered: DiscoveredDevice; }> = (properties) => {
  const store = useInventory();
  const [isAdding, setIsAdding] = createSignal(false);

  const add = async () => {
    setIsAdding(true);
    await store.addDiscovered(properties.discovered.discovery_id);
    setIsAdding(false);
  };

  return (
    <div class="row">
      <DeviceImage model={properties.discovered.model} class="h-9 w-14" />
      <RowText
        name={displayName(properties.discovered.name)}
        host={properties.discovered.host}
        connection={connectionKindLabels[properties.discovered.connection_kind]}
        title={properties.discovered.serial_number === null ? undefined : `Serial ${properties.discovered.serial_number}`}
      />
      <button
        type="button"
        class="secondary-button"
        onClick={() => void add()}
        disabled={store.isSaving()}
      >
        <Show when={!isAdding()} fallback="Adding...">
          <FiPlus class="size-3.5" />
          Add
        </Show>
      </button>
    </div>
  );
};

type DevicesView = "list" | "grid";

const devicesViewKey = "launchpi-devices-view";

const DevicesOverview: Component = () => {
  const store = useInventory();
  const entries = createMemo(() => deviceTree(store.inventory().devices));
  const discovered = () =>
    store.inventory().discovered.filter(entry =>
      store.inventory().devices.every(device => !isSameEndpoint(device, entry)));
  const [view, setView] = createSignal<DevicesView>(readStorage(devicesViewKey) === "grid" ? "grid" : "list");

  const chooseView = (next: DevicesView) => {
    setView(next);
    writeStorage(devicesViewKey, next);
  };

  return (
    <>
      <PageHeader
        mark={<FiHardDrive class="size-5" />}
        title="Devices"
        actions={(
          <>
            <Show when={entries().length > 0}>
              <div role="group" aria-label="View" class="flex items-center gap-0.5">
                <button
                  type="button"
                  class="toggle-chip"
                  aria-label="List"
                  title="List"
                  aria-pressed={view() === "list"}
                  onClick={() => chooseView("list")}
                >
                  <FiList class="size-4" />
                </button>
                <button
                  type="button"
                  class="toggle-chip"
                  aria-label="Grid"
                  title="Grid"
                  aria-pressed={view() === "grid"}
                  onClick={() => chooseView("grid")}
                >
                  <FiGrid class="size-4" />
                </button>
              </div>
            </Show>
            <AddDeviceDialog />
            <SupportedDevicesDialog />
          </>
        )}
      />
      <section>
        <Show
          when={entries().length > 0}
          fallback={(
            <div class="surface">
              <p class="empty">No devices</p>
            </div>
          )}
        >
          <Show
            when={view() === "grid"}
            fallback={(
              <div class="surface rows overflow-hidden">
                <For each={entries()}>
                  {entry => (
                    <Switch>
                      <Match when={entry.kind === "device" && entry}>
                        {deviceEntry => <DeviceRow device={deviceEntry().device} via={deviceEntry().via} />}
                      </Match>
                      <Match when={entry.kind === "group" && entry}>
                        {group => (
                          <>
                            <p class="px-4 pt-3 pb-1 label-sm">{displayName(group().link.name)}</p>
                            <For each={group().children}>{child => <DeviceRow device={child} isChild />}</For>
                          </>
                        )}
                      </Match>
                    </Switch>
                  )}
                </For>
              </div>
            )}
          >
            <DeviceGrid entries={entries()} />
          </Show>
        </Show>
      </section>
      <Show when={store.inventory().config.discovery}>
        <section>
          <div class="section-head">
            <h2 class="label-sm">On your network</h2>
          </div>
          <div class="surface rows overflow-hidden">
            <Show when={discovered().length > 0} fallback={<p class="empty">No devices found</p>}>
              <For each={discovered()}>{entry => <DiscoveredRow discovered={entry} />}</For>
            </Show>
          </div>
        </section>
      </Show>
    </>
  );
};
