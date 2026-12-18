import * as Popover from "@kobalte/core/popover";
import { FiChevronDown } from "solid-icons/fi";
import { Component } from "solid-js";

export const SidebarChip: Component<{ count: number; singular: string; plural: string; }> = (properties) => {
  const label = () => `${properties.count} ${properties.count === 1 ? properties.singular : properties.plural}`;

  return (
    <Popover.Trigger
      title={label()}
      aria-label={label()}
      class="inline-flex min-w-0 items-center gap-1.5 rounded-control bg-amber-50 px-2.5 py-1 text-sm font-medium text-amber-700 transition-colors hover:bg-amber-100 dark:bg-amber-950/40 dark:text-amber-400 dark:hover:bg-amber-950/70"
    >
      <span class="status-dot size-2 bg-amber-500" aria-hidden="true" />
      <span class="tabular-nums">{properties.count}</span>
      <span class="sidebar-label truncate">{properties.count === 1 ? properties.singular : properties.plural}</span>
      <FiChevronDown class="size-3.5 shrink-0 sidebar-label" />
    </Popover.Trigger>
  );
};
