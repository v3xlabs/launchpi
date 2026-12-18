import { Device, deviceGridLayout, DialPlacement } from "../../api/inventory";
import {
  launchpadMini,
  launchpadMk1,
  launchpadMk2,
  launchpadPro,
  launchpadS,
} from "./launchpads";
import { launchpadMiniMk3, launchpadProMk3, launchpadX } from "./launchpadsMk3";

/*
 * Stream Deck models drawn to scale, in millimetres from the top-left corner of the device (the
 * rack ears included). Elgato publishes body sizes but no key sizes, so cap, pitch, radius and dial
 * numbers are measured on Elgato's straight-on product renders and scaled by the published body
 * size. Each number says where it comes from; "measured" numbers are good to about 0.5 mm.
 */

export type MmRect = { xMm: number; yMm: number; widthMm: number; heightMm: number; };

export type KeyGrid = {
  columns: number;
  rows: number;
  firstCentreXMm: number;
  firstCentreYMm: number;
  pitchXMm: number;
  pitchYMm: number;
  capWidthMm: number;
  capHeightMm: number;
  capRadiusMm: number;
  /** The dark recess around a cap, the space the cap travels into when pressed. */
  wellMm: number;
  /** Extra space after this column, for decks that split their keys into two groups. */
  groupAfterColumn: number | null;
  groupGapMm: number;
};

export type RackEars = {
  widthMm: number;
  cornerRadiusMm: number;
  /** Slot centres on the left ear; the right ear mirrors them. */
  slots: Array<{ xMm: number; yMm: number; }>;
  slotWidthMm: number;
  slotHeightMm: number;
};

export type DeckHardware = {
  kind: "deck";
  widthMm: number;
  heightMm: number;
  /** The front plate. On a rack device it sits between the ears; otherwise it is the whole body. */
  plate: MmRect;
  plateRadiusMm: number;
  ears: RackEars | null;
  /** Recessed panels behind the dials. */
  insets: MmRect[];
  insetRadiusMm: number;
  keys: KeyGrid;
  dials: Array<{ index: number; xMm: number; yMm: number; }>;
  ringOuterMm: number;
  ringInnerMm: number;
  knobMm: number;
};

export type Hardware = DeckHardware | LaunchpadHardware;

/** How a key shows its LED colour. */
export type LedLook
  = | "pad"
    /** A round cap lit across its whole face, with a dark legend. */
    | "face"
    /** A dark round cap inside a lit ring. */
    | "ring"
    /** A dark square cap that glows at its rim. */
    | "rim"
    /** A button without an LED. */
    | "none";

export type Legend
  = | { kind: "none"; }
    /** The Pro Mk3's track buttons print a short bar. */
    | { kind: "bar"; }
    | {
      kind: "text";
      text: string;
      sub: string;
      /** A printed colour other than the cap's own, such as the Pro Mk3's green play triangle. */
      color: string | null;
      /** Arrows and circles are printed larger than a letter of the same font size. */
      glyphScale: number;
      /** Where the legend and the sub-legend sit, as a fraction of the cap height. */
      textAt: number;
      subAt: number;
    };

export type Corner = "top_start" | "top_end" | "bottom_start" | "bottom_end";

export type LaunchpadKey = {
  /** The key's cell in the device layout; its key index is `row * columns + column`. */
  column: number;
  row: number;
  centreXMm: number;
  centreYMm: number;
  widthMm: number;
  heightMm: number;
  radiusMm: number;
  look: LedLook;
  legend: Legend;
  /** The four centre pads lose the corner that faces the middle of the grid. */
  chamfer: { corner: Corner; legMm: number; } | null;
};

/** Print on the top face. Words carry the ink box measured on the photo, so any font lands on it. */
export type DeviceMark
  = | { kind: "word"; text: string; leftMm: number; rightMm: number; topMm: number; baselineMm: number; color: string; weight: number; }
    | {
      kind: "text";
      text: string;
      xMm: number;
      yMm: number;
      sizeMm: number;
      color: string;
      weight: number;
      anchor: "middle" | "start";
      /** `central` centres the lines on `yMm`; `alphabetic` puts the baseline there. */
      baseline: "central" | "alphabetic";
    }
    | {
      kind: "rect";
      leftMm: number;
      topMm: number;
      rightMm: number;
      bottomMm: number;
      fill: string | null;
      stroke: string | null;
      strokeMm: number;
      radiusMm: number;
    }
    | { kind: "line"; x1Mm: number; y1Mm: number; x2Mm: number; y2Mm: number; color: string; widthMm: number; }
    | { kind: "path"; d: string; stroke: string; strokeMm: number; }
    | {
      kind: "box";
      centreXMm: number;
      centreYMm: number;
      widthMm: number;
      heightMm: number;
      fill: string;
      text: string;
      sizeMm: number;
      color: string;
    }
    | { kind: "novation_logo"; centreXMm: number; centreYMm: number; sizeMm: number; }
    /** The logo LED of the X family: a dark cell with the logo in it. */
    | { kind: "logo_cell"; centreXMm: number; centreYMm: number; sizeMm: number; logoXMm: number; logoYMm: number; logoMm: number; }
    /** The diamond between the four centre pads; on the Mk2 and Pro it is a small logo. */
    | { kind: "centre_diamond"; centreXMm: number; centreYMm: number; sizeMm: number; isLogo: boolean; };

export type LaunchpadHardware = {
  kind: "launchpad";
  widthMm: number;
  heightMm: number;
  radiusMm: number;
  plateTop: string;
  plateBottom: string;
  /** Red and green LEDs show 16 mixes of the two; RGB LEDs show the colour. */
  led: "red_green" | "rgb";
  columns: number;
  rows: number;
  padMm: number;
  subLegendMm: number;
  keys: LaunchpadKey[];
  /** Lines printed under the keys, such as the one joining the Mk1's arrow buttons. */
  marksUnder: DeviceMark[];
  marks: DeviceMark[];
};

/*
 * Studio. Rack size: EIA-310, a 19 inch 1U faceplate is 482.6 by 44.45 mm and its holes sit 8.75 mm
 * from each end at 6.35 and 38.1 mm. Plate: 447 mm wide (Elgato's product page compare table), 1U
 * panel height 43.66 mm. Keys and dials: measured on Elgato's 1202 px front render and a dial
 * close-up, scaled by the 482.6 mm faceplate.
 */
const studioEarMm = (482.6 - 447) / 2;
const studioPlateTopMm = (44.45 - 43.7) / 2;
const studioInsetHeightMm = 38.2;
const studioInsetTopMm = studioPlateTopMm + (43.7 - studioInsetHeightMm) / 2;

const streamDeckStudio: DeckHardware = {
  kind: "deck",
  widthMm: 482.6,
  heightMm: 44.45,
  plate: { xMm: studioEarMm, yMm: studioPlateTopMm, widthMm: 447, heightMm: 43.7 },
  // Square where it meets the ears in the render; measured 1.8 mm at the ears' outer corners.
  plateRadiusMm: 1.8,
  ears: {
    widthMm: studioEarMm,
    cornerRadiusMm: 1.8,
    slots: [{ xMm: 8.75, yMm: 6.35 }, { xMm: 8.75, yMm: 38.1 }],
    // Measured: stadium-shaped slots in the render's alpha channel.
    slotWidthMm: 10.8,
    slotHeightMm: 5.5,
  },
  // Measured: the recessed panel behind each dial, 43.6 by 38.2 mm, 21.1 mm from the left edge.
  insets: [
    { xMm: 21.1, yMm: studioInsetTopMm, widthMm: 43.6, heightMm: studioInsetHeightMm },
    { xMm: 482.6 - 21.1 - 43.6, yMm: studioInsetTopMm, widthMm: 43.6, heightMm: studioInsetHeightMm },
  ],
  insetRadiusMm: 2,
  keys: {
    columns: 16,
    rows: 2,
    // Measured: key 0 centre 76.4 mm from the left ear tip, rows at 13.2 and 31.3 mm.
    firstCentreXMm: 76.4,
    firstCentreYMm: 13.2,
    // Measured: 21.75 mm across inside a group, 18.1 mm down, 3.8 mm extra between the groups.
    pitchXMm: 21.75,
    pitchYMm: 18.1,
    // Measured: the cap rim's outer edge is 18.9 by 14.7 mm, so Studio caps are 4:3, radius 3.2 mm.
    capWidthMm: 18.9,
    capHeightMm: 14.7,
    capRadiusMm: 3.2,
    // Measured: the shadow ring around a cap is 19.6 by 15.9 mm.
    wellMm: 0.4,
    groupAfterColumn: 7,
    groupGapMm: 3.8,
  },
  // Measured: dial centres 35.0 and 447.6 mm from the left ear tip, centred on the plate.
  dials: [{ index: 0, xMm: 35, yMm: 22.2 }, { index: 1, xMm: 447.6, yMm: 22.2 }],
  // Measured: the LED ring is 24.6 mm outside and 20.7 mm inside, the knob top 15.8 mm.
  ringOuterMm: 24.6,
  ringInnerMm: 20.7,
  knobMm: 15.8,
};

/*
 * XL. Body: 182 by 112 mm, Elgato's XL technical specifications. Keys: measured on Elgato's only
 * straight-on XL render (ATF-06), scaled by the 182 mm body width.
 */
const streamDeckXl: DeckHardware = {
  kind: "deck",
  widthMm: 182,
  heightMm: 112,
  plate: { xMm: 0, yMm: 0, widthMm: 182, heightMm: 112 },
  // Measured: a circle fit to the body's bottom corners.
  plateRadiusMm: 4.7,
  ears: null,
  insets: [],
  insetRadiusMm: 0,
  keys: {
    columns: 8,
    rows: 4,
    // Measured: key 0 centre 23.25 mm from the left edge and 29.8 mm from the top. The vertical
    // position comes from one image, so it is the least certain number here.
    firstCentreXMm: 23.25,
    firstCentreYMm: 29.8,
    pitchXMm: 19.37,
    pitchYMm: 19.31,
    // Measured: the raised rim's outer edge is 16.0 mm square, radius 3.2 mm; its shadow ring 16.8 mm.
    capWidthMm: 16,
    capHeightMm: 16,
    capRadiusMm: 3.2,
    wellMm: 0.4,
    groupAfterColumn: null,
    groupGapMm: 0,
  },
  dials: [],
  ringOuterMm: 0,
  ringInnerMm: 0,
  knobMm: 0,
};

const hardwareByModel: Partial<Record<string, Hardware>> = {
  "Stream Deck Studio": streamDeckStudio,
  "Stream Deck XL": streamDeckXl,
  "Launchpad": launchpadMk1,
  "Launchpad S": launchpadS,
  "Launchpad Mini Mk1": launchpadMini,
  "Launchpad Mini Mk2": launchpadMini,
  "Launchpad Mk2": launchpadMk2,
  "Launchpad Pro": launchpadPro,
  "Launchpad X": launchpadX,
  "Launchpad Mini Mk3": launchpadMiniMk3,
  "Launchpad Pro Mk3": launchpadProMk3,
};

export const measuredHardwareNewestFirst: Hardware[] = [
  streamDeckStudio,
  streamDeckXl,
  launchpadMiniMk3,
  launchpadX,
  launchpadProMk3,
  launchpadMk2,
  launchpadPro,
  launchpadS,
  launchpadMini,
  launchpadMk1,
];

const plainMarginMm = 15.25;
/** An estimate of one cap width: no Stream Deck Plus has been measured. */
const plainRingMm = 16;

export const plainHardware = (columns: number, rows: number, dials: DialPlacement[]): DeckHardware => {
  const centres = dials.map(dial => ({ index: dial.index, column: dial.column, row: dial.row + (dial.row_span - 1) / 2 }));
  const minColumn = Math.min(0, ...centres.map(centre => centre.column));
  const maxColumn = Math.max(columns - 1, ...centres.map(centre => centre.column));
  const minRow = Math.min(0, ...centres.map(centre => centre.row));
  const maxRow = Math.max(rows - 1, ...centres.map(centre => centre.row));
  const halfCapMm = streamDeckXl.keys.capWidthMm / 2;
  const keys = {
    ...streamDeckXl.keys,
    columns,
    rows,
    firstCentreXMm: plainMarginMm + halfCapMm - minColumn * streamDeckXl.keys.pitchXMm,
    firstCentreYMm: plainMarginMm + halfCapMm - minRow * streamDeckXl.keys.pitchYMm,
  };
  const widthMm = 2 * (plainMarginMm + halfCapMm) + (maxColumn - minColumn) * keys.pitchXMm;
  const heightMm = 2 * (plainMarginMm + halfCapMm) + (maxRow - minRow) * keys.pitchYMm;

  return {
    ...streamDeckXl,
    widthMm,
    heightMm,
    plate: { xMm: 0, yMm: 0, widthMm, heightMm },
    keys,
    dials: centres.map(centre => ({
      index: centre.index,
      xMm: keys.firstCentreXMm + centre.column * keys.pitchXMm,
      yMm: keys.firstCentreYMm + centre.row * keys.pitchYMm,
    })),
    ringOuterMm: plainRingMm,
    ringInnerMm: plainRingMm * 0.84,
    knobMm: plainRingMm * 0.64,
  };
};

export const gridOf = (hardware: Hardware): { columns: number; rows: number; } =>
  (hardware.kind === "deck" ? hardware.keys : hardware);

/** The drawing for a device, or null for a device without keys of its own, such as a dock. */
export const hardwareFor = (device: Device): Hardware | null => {
  const layout = deviceGridLayout(device.layout);

  if (layout === null) return null;

  const known = hardwareByModel[device.model];

  if (known !== undefined && gridOf(known).columns === layout.columns && gridOf(known).rows === layout.rows) return known;

  return plainHardware(layout.columns, layout.rows, device.dials);
};

export const hasKeyAt = (hardware: Hardware, column: number, row: number): boolean =>
  (hardware.kind === "deck"
    ? column < hardware.keys.columns && row < hardware.keys.rows
    : hardware.keys.some(key => key.column === column && key.row === row));

export const keyCentreMm = (keys: KeyGrid, column: number, row: number): { xMm: number; yMm: number; } => ({
  xMm:
    keys.firstCentreXMm
    + column * keys.pitchXMm
    + (keys.groupAfterColumn !== null && column > keys.groupAfterColumn ? keys.groupGapMm : 0),
  yMm: keys.firstCentreYMm + row * keys.pitchYMm,
});
