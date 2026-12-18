import { getErrorMessage, isNumber, isRecord, isString } from "./guards";

/** `declarative` means the configuration directory is read-only: every edit lasts until restart. */
export type ConfigState = {
  mode: "declarative" | "writable";
  discovery: boolean;
  changes: number;
  problems: ConfigProblem[];
};

export type ConfigProblem = {
  kind:
    | "duplicate_panel_id"
    | "duplicate_surface_id"
    | "duplicate_endpoint"
    | "unknown_model"
    | "missing_panel"
    | "panel_does_not_fit"
    | "invalid_panel"
    | "invalid_device"
    | "unknown_reference"
    | "invalid_colour"
    | "saves_refused";
  surface_id?: string;
  panel_id?: string;
  source: string;
  message: string;
  outcome: string;
};

const problemKinds: readonly unknown[] = [
  "duplicate_panel_id",
  "duplicate_surface_id",
  "duplicate_endpoint",
  "unknown_model",
  "missing_panel",
  "panel_does_not_fit",
  "invalid_panel",
  "invalid_device",
  "unknown_reference",
  "invalid_colour",
  "saves_refused",
] satisfies ConfigProblem["kind"][];

const isAbsentOrString = (value: unknown): value is string | undefined =>
  value === undefined || isString(value);

const isConfigProblem = (value: unknown): value is ConfigProblem =>
  isRecord(value)
  && typeof value.kind === "string"
  && problemKinds.includes(value.kind)
  && isAbsentOrString(value.surface_id)
  && isAbsentOrString(value.panel_id)
  && isString(value.source)
  && isString(value.message)
  && isString(value.outcome);

export const isConfigState = (value: unknown): value is ConfigState =>
  isRecord(value)
  && (value.mode === "declarative" || value.mode === "writable")
  && typeof value.discovery === "boolean"
  && isNumber(value.changes)
  && Array.isArray(value.problems)
  && value.problems.every(isConfigProblem);

export type ConfigChange = {
  kind: "device" | "panel" | "plugin" | "value";
  entry_id: string;
  name: string;
  change: "added" | "changed" | "removed";
};
export type ConfigChanges = { changes: ConfigChange[]; toml: string; nix: string; };

const changeKinds = new Set<unknown>(["device", "panel", "plugin", "value"]);
const changeWords = new Set<unknown>(["added", "changed", "removed"]);

const isConfigChange = (value: unknown): value is ConfigChange =>
  isRecord(value)
  && changeKinds.has(value.kind)
  && isString(value.entry_id)
  && isString(value.name)
  && changeWords.has(value.change);

export const fetchConfigChanges = async (): Promise<ConfigChanges> => {
  const response = await fetch("/api/config/changes");

  if (!response.ok) throw new Error(await getErrorMessage(response));

  const data: unknown = await response.json();

  if (
    !isRecord(data)
    || !Array.isArray(data.changes)
    || !data.changes.every(isConfigChange)
    || !isString(data.toml)
    || !isString(data.nix)
  ) {
    throw new Error("The daemon returned an invalid change list.");
  }

  return { changes: data.changes, toml: data.toml, nix: data.nix };
};
