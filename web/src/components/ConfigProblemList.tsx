import { FiAlertTriangle } from "solid-icons/fi";
import { Component, createMemo, For, Show } from "solid-js";

import { ConfigProblem } from "../api/config";
import { useInventory } from "../context/InventoryContext";

export const ConfigProblemList: Component<{ problems: ConfigProblem[]; }> = properties => (
  <ul class="grid gap-3">
    <For each={properties.problems}>
      {problem => (
        <li class="grid gap-0.5">
          <p class="font-medium">{problem.message}</p>
          <dl class="grid grid-cols-[auto_minmax(0,1fr)] gap-x-2">
            <dt class="text-muted">Where</dt>
            <dd>{problem.source}</dd>
            <dt class="text-muted">Instead</dt>
            <dd>{problem.outcome}</dd>
          </dl>
        </li>
      )}
    </For>
  </ul>
);

export const ConfigProblemNotice: Component<{
  surfaceId?: string;
  panelId?: string;
  omit?: ConfigProblem["kind"][];
}> = (properties) => {
  const store = useInventory();
  const problems = createMemo(() =>
    store.inventory().config.problems.filter(
      problem =>
        !properties.omit?.includes(problem.kind)
        && ((properties.surfaceId !== undefined && problem.surface_id === properties.surfaceId)
          || (properties.panelId !== undefined && problem.panel_id === properties.panelId)),
    ),
  );

  return (
    <Show when={problems().length > 0}>
      <section class="notice" aria-label="Configuration problems">
        <FiAlertTriangle class="mt-0.5 size-4 shrink-0" />
        <div class="grid min-w-0 flex-1 gap-2">
          <h2 class="font-semibold">
            {problems().length === 1 ? "Configuration problem" : "Configuration problems"}
          </h2>
          <ConfigProblemList problems={problems()} />
        </div>
      </section>
    </Show>
  );
};
