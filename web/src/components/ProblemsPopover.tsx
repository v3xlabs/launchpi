import * as Popover from "@kobalte/core/popover";
import { Component, createMemo, Show } from "solid-js";

import { ConfigProblem } from "../api/config";
import { ConfigProblemList } from "./ConfigProblemList";
import { SidebarChip } from "./SidebarChip";

export const ProblemsPopover: Component<{ problems: ConfigProblem[]; }> = (properties) => {
  const blockedFiles = createMemo(() =>
    properties.problems.filter(problem => problem.kind === "saves_refused").map(problem => problem.source),
  );

  return (
    <Popover.Root placement="top-start" gutter={6}>
      <SidebarChip count={properties.problems.length} singular="configuration problem" plural="configuration problems" />
      <Popover.Portal>
        <Popover.Content class="popover w-96">
          <div class="grid gap-0.5 px-3 pt-2 pb-1">
            <Popover.Title class="font-semibold">Configuration problems</Popover.Title>
            <Show when={blockedFiles().length > 0}>
              <p class="text-muted">
                {`Edits are not saved until ${blockedFiles().join(" and ")} ${blockedFiles().length === 1 ? "is" : "are"} fixed.`}
              </p>
            </Show>
          </div>
          <div class="max-h-96 overflow-y-auto px-3 py-2">
            <ConfigProblemList problems={properties.problems} />
          </div>
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
};
