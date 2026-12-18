import { Link } from "@tanstack/solid-router";
import { FiChevronRight } from "solid-icons/fi";
import { Component } from "solid-js";

import { useInventory } from "../context/InventoryContext";

export const NoPanelNotice: Component<{ requestedPanelId: string | null; }> = (properties) => {
  const store = useInventory();
  const message = () => {
    const requested = properties.requestedPanelId;

    if (!requested) return "No panel is assigned.";

    return store.inventory().panels.some(panel => panel.panel_id === requested)
      ? `Saved panel ${requested} does not fit this device.`
      : `Saved panel ${requested} does not exist.`;
  };

  return (
    <div class="flex items-center gap-3 pr-4">
      <p class="empty min-w-0 flex-1">{message()}</p>
      <Link to="/panels" class="link-button shrink-0">
        Panels
        <FiChevronRight class="size-3.5" />
      </Link>
    </div>
  );
};
