import { Link } from "@tanstack/solid-router";
import { FiBox, FiGrid, FiHardDrive, FiMoon, FiSliders, FiSun } from "solid-icons/fi";
import { Component, createEffect, createMemo, createSignal, For, JSX, Match, Show, Switch } from "solid-js";

import { connectionKindLabels, Device, displayName } from "../api/inventory";
import { useInventory } from "../context/InventoryContext";
import { deviceTree } from "../utils/deviceTree";
import { ChangesPopover } from "./ChangesPopover";
import { ProblemsPopover } from "./ProblemsPopover";
import { StatusDot } from "./StatusDot";

const themeKey = "launchpi-theme";

const ThemeToggle: Component = () => {
  const [isDark, setIsDark] = createSignal(document.documentElement.classList.contains("dark"));
  const toggle = () => {
    const isNextDark = !isDark();

    document.documentElement.classList.toggle("dark", isNextDark);
    localStorage.setItem(themeKey, isNextDark ? "dark" : "light");
    setIsDark(isNextDark);
  };
  const label = () => (isDark() ? "Switch to light mode" : "Switch to dark mode");

  return (
    <button
      type="button"
      class="icon-button"
      onClick={toggle}
      aria-label={label()}
      title={label()}
    >
      <Show when={isDark()} fallback={<FiMoon class="size-4" />}>
        <FiSun class="size-4" />
      </Show>
    </button>
  );
};

const ConnectionStatus: Component = () => {
  const store = useInventory();
  const [hasConnected, setHasConnected] = createSignal(false);

  // The socket opens a moment after the first fetch; only a dropped connection is a reconnect.
  createEffect(() => {
    if (store.isConnected()) setHasConnected(true);
  });

  const word = () => {
    if (store.isConnected()) return "Connected";

    return hasConnected() ? "Reconnecting..." : "Connecting...";
  };

  return (
    <span role="status" class="sidebar-status" title={word()}>
      <span
        class="status-dot size-2"
        classList={{ "bg-emerald-500": store.isConnected(), "bg-amber-500": !store.isConnected() }}
        aria-hidden="true"
      />
      <span class="sidebar-label">{word()}</span>
    </span>
  );
};

type NavItemProperties = { to: "/devices" | "/panels" | "/plugins" | "/values"; label: string; icon: JSX.Element; };

const NavItem: Component<NavItemProperties> = properties => (
  <Link to={properties.to} class="nav-item" activeOptions={{ exact: properties.to === "/devices" }}>
    {properties.icon}
    <span class="sidebar-label">{properties.label}</span>
  </Link>
);

const TreeItem: Component<{ device: Device; via?: Device | null; isNameShared?: boolean; }> = properties => (
  <Link to="/devices/$surfaceId" params={{ surfaceId: properties.device.surface_id }} class="tree-item">
    <span class="min-w-0 flex-1 truncate">{displayName(properties.device.name)}</span>
    <Show when={properties.isNameShared}>
      <span class="min-w-0 max-w-[35%] truncate text-xs text-muted">
        {properties.via ? displayName(properties.via.name) : connectionKindLabels[properties.device.connection_kind]}
      </span>
    </Show>
    <StatusDot status={properties.device.status} />
  </Link>
);

const DeviceTree: Component = () => {
  const store = useInventory();
  const entries = createMemo(() => deviceTree(store.inventory().devices));
  const sharedNames = createMemo(() => {
    const seen = new Set<string>();
    const shared = new Set<string>();

    for (const entry of entries()) {
      if (entry.kind !== "device") continue;

      const name = displayName(entry.device.name);

      if (seen.has(name)) shared.add(name);
      else seen.add(name);
    }

    return shared;
  });

  return (
    <Show when={store.inventory().devices.length > 0}>
      <div class="tree">
        <For each={entries()}>
          {entry => (
            <Switch>
              <Match when={entry.kind === "device" && entry}>
                {deviceEntry => (
                  <TreeItem
                    device={deviceEntry().device}
                    via={deviceEntry().via}
                    isNameShared={sharedNames().has(displayName(deviceEntry().device.name))}
                  />
                )}
              </Match>
              <Match when={entry.kind === "group" && entry}>
                {group => (
                  <div role="group" aria-label={displayName(group().link.name)} class="grid grid-cols-[minmax(0,1fr)] gap-0.5">
                    <span class="tree-group-label">{displayName(group().link.name)}</span>
                    <For each={group().children}>{child => <TreeItem device={child} />}</For>
                  </div>
                )}
              </Match>
            </Switch>
          )}
        </For>
      </div>
    </Show>
  );
};

export const Sidebar: Component<{ elementId: string; }> = (properties) => {
  const store = useInventory();

  return (
    <div id={properties.elementId} class="sidebar-content">
      <Link to="/devices" class="sidebar-brand">
        <img src="/icon.svg" class="size-6 shrink-0" alt="" />
        <span class="sidebar-label">Launchpi</span>
      </Link>
      <nav class="sidebar-nav" aria-label="Sections">
        <NavItem to="/devices" label="Devices" icon={<FiHardDrive class="size-4 shrink-0" />} />
        <DeviceTree />
        <NavItem to="/panels" label="Panels" icon={<FiGrid class="size-4 shrink-0" />} />
        <NavItem to="/plugins" label="Plugins" icon={<FiBox class="size-4 shrink-0" />} />
        <NavItem to="/values" label="Values" icon={<FiSliders class="size-4 shrink-0" />} />
      </nav>
      <div class="sidebar-foot">
        <Show when={store.inventory().config.problems.length > 0}>
          <ProblemsPopover problems={store.inventory().config.problems} />
        </Show>
        <Show when={store.inventory().config.mode === "declarative" && store.inventory().config.changes > 0}>
          <ChangesPopover />
        </Show>
        <div class="flex items-center gap-2 sidebar-rail-stack">
          <ConnectionStatus />
          <ThemeToggle />
        </div>
      </div>
    </div>
  );
};
