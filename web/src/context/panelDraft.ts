import { Accessor, createEffect, createMemo, onCleanup } from "solid-js";
import { createStore, produce, unwrap } from "solid-js/store";

import { Control, DialPlacement, dialsForPanel, Panel, PanelDial, RgbaColor } from "../api/inventory";
import { newDialColor, newState } from "../utils/rendered";
import { ControlClipboard, useInventory } from "./InventoryContext";

export type CellSelection = { kind: "key"; column: number; row: number; } | { kind: "dial"; index: number; };

export type PanelSelection
  = | { kind: "key"; control: Control; }
    | { kind: "dial"; dial: PanelDial; placement: DialPlacement | undefined; };

// Store proxies cannot be structured-cloned, so the draft copies the underlying object.
const cloneState = <T>(value: T): T => structuredClone(unwrap(value));

export type PanelDraft = {
  panel: Accessor<Panel | null>;
  isDirty: Accessor<boolean>;
  dials: Accessor<DialPlacement[]>;
  cell: Accessor<CellSelection | null>;
  selection: Accessor<PanelSelection | null>;
  selectKey: (column: number, row: number) => void;
  selectDial: (index: number) => void;
  focusKey: (column: number, row: number) => void;
  addDial: (index: number) => void;
  mutatePanel: (mutate: (panel: Panel) => void) => void;
  mutateSelectedControl: (mutate: (control: Control) => void) => void;
  setDialColor: (index: number, color: RgbaColor) => void;
  setDialLevel: (index: number, level: number) => void;
  copySelectedControl: () => void;
  removeControl: () => void;
  save: () => Promise<void>;
};

export const createPanelDraft = (options: {
  panelId: Accessor<string>;
  cell: Accessor<CellSelection | null>;
  onCellChange: (cell: CellSelection | null) => void;
  hasCell: (column: number, row: number) => boolean;
}): PanelDraft => {
  const store = useInventory();
  const [draft, setDraft] = createStore<{ panel: Panel | null; isDirty: boolean; pasteTarget: { column: number; row: number; } | null; }>({
    panel: null,
    isDirty: false,
    pasteTarget: null,
  });
  const serverPanel = createMemo(
    () => store.inventory().panels.find(panel => panel.panel_id === options.panelId()) ?? null,
  );

  createEffect(() => {
    const panelId = options.panelId();
    const server = serverPanel();

    if (draft.panel?.panel_id !== panelId) {
      setDraft({ panel: server ? cloneState(server) : null, isDirty: false, pasteTarget: null });

      return;
    }

    if (server && draft.panel === null) setDraft("panel", cloneState(server));
  });

  const controlAt = (column: number, row: number) =>
    draft.panel?.controls.find(control => control.position.column === column && control.position.row === row);

  const dials = createMemo(() =>
    (draft.panel === null ? [] : dialsForPanel(store.inventory().devices, draft.panel.layout)));

  const selection = createMemo((): PanelSelection | null => {
    const cell = options.cell();
    const panel = draft.panel;

    if (cell === null || panel === null) return null;

    if (cell.kind === "dial") {
      const dial = panel.dials.find(entry => entry.index === cell.index);

      return dial === undefined ? null : { kind: "dial", dial, placement: dials().find(placement => placement.index === cell.index) };
    }

    const control = controlAt(cell.column, cell.row);

    return control === undefined ? null : { kind: "key", control };
  });

  const selectedControl = () => {
    const current = selection();

    return current?.kind === "key" ? current.control : null;
  };

  const mutatePanel = (mutate: (panel: Panel) => void) => {
    setDraft(
      "panel",
      produce((panel) => {
        if (panel) mutate(panel);
      }),
    );
    setDraft("isDirty", true);
  };

  const mutateSelectedControl = (mutate: (control: Control) => void) => {
    const controlId = selectedControl()?.control_id;

    mutatePanel((panel) => {
      const control = panel.controls.find(entry => entry.control_id === controlId);

      if (control) mutate(control);
    });
  };

  const mutateDial = (index: number, mutate: (dial: PanelDial) => void) =>
    mutatePanel((panel) => {
      const dial = panel.dials.find(entry => entry.index === index);

      if (dial) mutate(dial);
    });

  const addDial = (index: number) => {
    const panel = draft.panel;

    if (panel === null || dials().every(placement => placement.index !== index)) return;

    if (panel.dials.every(dial => dial.index !== index)) {
      mutatePanel((entry) => {
        entry.dials.push({ index, level: 100, color: newDialColor });
      });
    }

    options.onCellChange({ kind: "dial", index });
  };

  const placeControl = (column: number, row: number, template?: ControlClipboard) => {
    const panel = draft.panel;

    if (panel === null) return;

    const control: Control = {
      control_id: `control-${Date.now()}`,
      name: template?.name ?? `Control ${panel.controls.length + 1}`,
      position: { column, row },
      default_state: cloneState(template?.default_state ?? newState(false)),
      pressed_state: template?.pressed_state ? cloneState(template.pressed_state) : null,
      action_bindings: cloneState(template?.action_bindings ?? []),
    };

    mutatePanel((entry) => {
      entry.controls = entry.controls.filter(existing => existing.position.column !== column || existing.position.row !== row);
      entry.controls.push(control);
    });
    options.onCellChange({ kind: "key", column, row });
    setDraft("pasteTarget", null);
  };

  const removeControl = () => {
    const controlId = selectedControl()?.control_id;

    if (controlId === undefined) return;

    mutatePanel((panel) => {
      panel.controls = panel.controls.filter(control => control.control_id !== controlId);
    });
    options.onCellChange(null);
  };

  const firstFreeCell = (): { column: number; row: number; } | null => {
    const panel = draft.panel;

    if (panel === null) return null;

    for (let row = 0; row < panel.layout.rows; row += 1) {
      for (let column = 0; column < panel.layout.columns; column += 1) {
        if (controlAt(column, row) === undefined && options.hasCell(column, row)) return { column, row };
      }
    }

    return null;
  };

  const pasteCell = () => {
    const target = draft.pasteTarget;

    return target !== null && options.hasCell(target.column, target.row) ? target : firstFreeCell();
  };

  const copySelectedControl = () => {
    const control = selectedControl();

    if (control !== null) store.copyControl(control);
  };

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === "Escape") {
      store.clearClipboard();
      options.onCellChange(null);
      setDraft("pasteTarget", null);

      return;
    }

    const target = event.target instanceof HTMLElement ? event.target : null;
    const isField = target !== null && (["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName) || target.isContentEditable);

    if (isField) return;

    if (event.key === "Delete" || event.key === "Backspace") {
      if (selectedControl() !== null) {
        removeControl();
        event.preventDefault();
      }

      return;
    }

    if (!(event.metaKey || event.ctrlKey)) return;

    const key = event.key.toLowerCase();

    if (key === "c" && selectedControl() !== null) {
      copySelectedControl();
      event.preventDefault();
    }

    if (key === "v") {
      const clip = store.clipboard();
      const cell = pasteCell();

      if (cell !== null && clip !== null) {
        event.preventDefault();
        const existing = controlAt(cell.column, cell.row);

        if (existing && !globalThis.confirm(`Replace ${existing.name}?`)) return;

        placeControl(cell.column, cell.row, clip);
      }
    }
  };

  globalThis.addEventListener("keydown", onKeyDown);
  onCleanup(() => globalThis.removeEventListener("keydown", onKeyDown));

  return {
    panel: () => draft.panel,
    isDirty: () => draft.isDirty,
    dials,
    cell: options.cell,
    selection,
    selectKey: (column, row) => {
      if (controlAt(column, row) === undefined) {
        placeControl(column, row, store.clipboard() ?? undefined);

        return;
      }

      options.onCellChange({ kind: "key", column, row });
      setDraft("pasteTarget", { column, row });
    },
    selectDial: index => options.onCellChange({ kind: "dial", index }),
    focusKey: (column, row) => setDraft("pasteTarget", { column, row }),
    addDial,
    mutatePanel,
    mutateSelectedControl,
    setDialColor: (index, color) =>
      mutateDial(index, (dial) => {
        dial.color = color;
      }),
    setDialLevel: (index, level) =>
      mutateDial(index, (dial) => {
        dial.level = level;
      }),
    copySelectedControl,
    removeControl,
    save: async () => {
      const panel = draft.panel;

      if (panel !== null && await store.savePanel(panel)) setDraft("isDirty", false);
    },
  };
};
