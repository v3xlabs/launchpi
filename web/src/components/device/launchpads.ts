import { Corner, DeviceMark, LaunchpadHardware, LaunchpadKey, LedLook, Legend } from "./hardware";

/*
 * Novation Launchpads, in millimetres from the top-left corner of the top face. Body sizes are
 * Novation's published numbers. Novation publishes no pad sizes, so pads, pitch and buttons are
 * measured on straight-on product images, named per body, and scaled by the published body width;
 * those are good to about 0.5 mm. Corner and cap radii are estimates, good to about 1 mm.
 *
 * Every top and side button is a key. The layout is 9 by 9 with the top buttons in row 0 and the
 * side buttons in column 8, 10 by 10 for the Pro and 10 by 11 for the Pro Mk3. The logo LED and
 * the corners are cells without a key.
 */
export type PadGrid = {
  firstCentreXMm: number;
  firstCentreYMm: number;
  pitchXMm: number;
  pitchYMm: number;
  sizeMm: number;
  radiusMm: number;
  chamferMm: number;
};

type ButtonShape = { widthMm: number; heightMm: number; radiusMm: number; look: LedLook; };

export const padX = (grid: PadGrid, column: number) => grid.firstCentreXMm + column * grid.pitchXMm;
export const padY = (grid: PadGrid, row: number) => grid.firstCentreYMm + row * grid.pitchYMm;

const centreCorner = (padColumn: number, padRow: number): Corner => {
  if (padRow === 3) return padColumn === 3 ? "bottom_end" : "bottom_start";

  return padColumn === 3 ? "top_end" : "top_start";
};

const noLegend: Legend = { kind: "none" };

/** Measured on the X and Pro Mk3 renders: the record circle is printed larger than the arrows. */
export const circleGlyphScale = 1.2;

export const printed = (text: string, sub = "", glyphScale = text === "○" ? circleGlyphScale : 1, color: string | null = null): Legend => ({
  kind: "text",
  text,
  sub,
  color,
  glyphScale,
  textAt: 0.5,
  subAt: 0.82,
});

export const printedAll = (texts: string[], subs: string[] = []): Legend[] =>
  texts.map((text, index) => printed(text, subs[index] ?? ""));

/** The 8 by 8 pads, the top-left one in layout cell (column, row). */
export const pads = (grid: PadGrid, column: number, row: number): LaunchpadKey[] =>
  Array.from({ length: 64 }, (_, index) => {
    const padColumn = index % 8;
    const padRow = Math.floor(index / 8);
    const isCentre = (padColumn === 3 || padColumn === 4) && (padRow === 3 || padRow === 4);

    return {
      column: column + padColumn,
      row: row + padRow,
      centreXMm: padX(grid, padColumn),
      centreYMm: padY(grid, padRow),
      widthMm: grid.sizeMm,
      heightMm: grid.sizeMm,
      radiusMm: grid.radiusMm,
      look: "pad",
      legend: noLegend,
      chamfer: isCentre ? { corner: centreCorner(padColumn, padRow), legMm: grid.chamferMm } : null,
    };
  });

export const button = (column: number, row: number, centreXMm: number, centreYMm: number, shape: ButtonShape, legend: Legend): LaunchpadKey =>
  ({ column, row, centreXMm, centreYMm, ...shape, legend, chamfer: null });

/** Buttons above or below pad columns 0 to 7, in one layout row. */
export const buttonRow = (grid: PadGrid, row: number, firstColumn: number, yMm: number, shape: ButtonShape, legends: Legend[]) =>
  legends.map((legend, index) => button(firstColumn + index, row, padX(grid, index), yMm, shape, legend));

/** Buttons beside pad rows 0 to 7, in one layout column. */
export const buttonColumn = (grid: PadGrid, column: number, firstRow: number, xMm: number, shape: ButtonShape, legends: Legend[]) =>
  legends.map((legend, index) => button(column, firstRow + index, xMm, padY(grid, index), shape, legend));

const round = (diameterMm: number, look: LedLook): ButtonShape =>
  ({ widthMm: diameterMm, heightMm: diameterMm, radiusMm: diameterMm / 2, look });

// Estimate: the square caps' corner radius, read off the X render.
export const square = (widthMm: number, heightMm: number): ButtonShape => ({ widthMm, heightMm, radiusMm: 1, look: "rim" });

const word = (text: string, leftMm: number, rightMm: number, topMm: number, baselineMm: number, color: string, weight = 400): DeviceMark =>
  ({ kind: "word", text, leftMm, rightMm, topMm, baselineMm, color, weight });

export const centredText = (text: string, xMm: number, yMm: number, sizeMm: number, color: string, weight = 400): DeviceMark =>
  ({ kind: "text", text, xMm, yMm, sizeMm, color, weight, anchor: "middle", baseline: "central" });
const rect = (leftMm: number, topMm: number, rightMm: number, bottomMm: number, fill: string, radiusMm = 0): DeviceMark =>
  ({ kind: "rect", leftMm, topMm, rightMm, bottomMm, fill, stroke: null, strokeMm: 0, radiusMm });

export const line = (x1Mm: number, y1Mm: number, x2Mm: number, y2Mm: number, color: string, widthMm: number): DeviceMark =>
  ({ kind: "line", x1Mm, y1Mm, x2Mm, y2Mm, color, widthMm });
const box = (centreXMm: number, centreYMm: number, widthMm: number, heightMm: number, fill: string, text: string, sizeMm: number, color: string): DeviceMark =>
  ({ kind: "box", centreXMm, centreYMm, widthMm, heightMm, fill, text, sizeMm, color });

/** Ableton's current mark: four bars and four lines, `heightMm` tall, from its top-left corner. */
const abletonBars = (xMm: number, yMm: number, heightMm: number, color: string): DeviceMark[] => [
  ...[0, 1, 2, 3].map(index =>
    rect(xMm + index * 0.3 * heightMm, yMm, xMm + index * 0.3 * heightMm + 0.19 * heightMm, yMm + heightMm, color)),
  ...[0, 1, 2, 3].map(index =>
    rect(xMm + 1.19 * heightMm, yMm + index * 0.283 * heightMm, xMm + 2.19 * heightMm, yMm + index * 0.283 * heightMm + 0.15 * heightMm, color)),
];

const sideLegends = ["vol", "pan", "snd A", "snd B", "stop", "trk on", "solo", "arm"];

/*
 * Launchpad (Mk1) and Launchpad S: one geometry. Body: 240 by 240 mm, Novation's 2011 Mk1 and 2015 S
 * spec pages. Keys: measured on Novation's S render (454 px body). The Mk1 numbers are the S
 * numbers, an inference: the only Mk1 image is a hand-held photo taken at an angle.
 */
const classicGrid: PadGrid = {
  firstCentreXMm: 23,
  firstCentreYMm: 47.1,
  pitchXMm: 24.13,
  pitchYMm: 24.13,
  sizeMm: 19.5,
  // Estimate: pad corner radius and the cut corner of the centre pads.
  radiusMm: 1.5,
  chamferMm: 4.2,
};
// Measured: round buttons 14.7 mm across, top row at 25.0 mm, side column at 213.8 mm.
const classicRound = round(14.7, "face");
const classicTopYMm = 25;
const classicSideXMm = 213.8;

/** Mk1 cap arrows measured on the Mk1 photo: 0.49 of the cap wide; the outline play triangle 0.41. */
const mk1ArrowScale = 2.05;
const mk1PlayScale = 1.75;

export const launchpadMk1: LaunchpadHardware = {
  kind: "launchpad",
  widthMm: 240,
  heightMm: 240,
  // Estimate: from the Mk1 photo's corner.
  radiusMm: 6,
  plateTop: "#1d1e21",
  plateBottom: "#111214",
  led: "red_green",
  columns: 9,
  rows: 9,
  padMm: classicGrid.sizeMm,
  subLegendMm: 2.5,
  keys: [
    ...buttonRow(classicGrid, 0, 0, classicTopYMm, classicRound, [
      ...["▲", "▼", "◀", "▶"].map(arrow => printed(arrow, "", mk1ArrowScale)),
      ...printedAll(["session", "user 1", "user 2", "mixer"]),
    ]),
    ...pads(classicGrid, 0, 1),
    ...buttonColumn(classicGrid, 8, 1, classicSideXMm, classicRound, Array.from({ length: 8 }, () => printed("▷", "", mk1PlayScale))),
  ],
  marksUnder: [
    line(padX(classicGrid, 0), classicTopYMm, padX(classicGrid, 4), classicTopYMm, "#9aa0a7", 0.5),
    line(229.5, padY(classicGrid, 0), 229.5, padY(classicGrid, 7), "#5bc83a", 0.6),
  ],
  // Placed by eye from the Mk1 photo, to about 1 mm: it is taken at an angle.
  marks: [
    { kind: "rect", leftMm: 15.2, topMm: 6.8, rightMm: 229.5, bottomMm: 12.2, fill: null, stroke: "#c9cdd2", strokeMm: 0.35, radiusMm: 2.7 },
    rect(202.6, 6.8, 229.5, 12.2, "#c9ccd0", 2.7),
    rect(202.6, 6.8, 206, 12.2, "#c9ccd0"),
    word("automap", 206.5, 226.1, 8, 10.8, "#3a3c40"),
    ...([["learn", 0], ["view", 1], ["inst", 4], ["fx", 5], ["user", 6], ["mixer", 7]] as const).map(([text, column]): DeviceMark =>
      ({ kind: "text", text, xMm: padX(classicGrid, column), yMm: 10.6, sizeMm: 3.4, color: "#d6d9dd", weight: 400, anchor: "middle", baseline: "alphabetic" })),
    { kind: "text", text: "page", xMm: 83.3, yMm: 10.6, sizeMm: 3.4, color: "#d6d9dd", weight: 400, anchor: "middle", baseline: "alphabetic" },
    { kind: "path", d: `M${padX(classicGrid, 2)} 11 V9.2 H78.4 M88.2 9.2 H${padX(classicGrid, 3)} V11`, stroke: "#c9cdd2", strokeMm: 0.35 },
    // Ableton's older mark: seven bars, the third and fifth raised, four lines, "ableton" below.
    ...[0, 1, 2, 3, 4, 5, 6].map((index) => {
      const isRaised = index === 2 || index === 4;

      return rect(204.6 + index * 1.98, isRaised ? 18.6 : 19.9, 205.65 + index * 1.98, isRaised ? 27 : 28.1, "#e6e8ea", 0.6);
    }),
    ...[0, 1, 2, 3].map(index => rect(218.4, 20.4 + index * 2.1, 228, 21.6 + index * 2.1, "#e6e8ea", 0.6)),
    word("ableton", 204.6, 228, 28.4, 33, "#e6e8ea", 800),
    ...sideLegends.map((text, index) => box(229.5, padY(classicGrid, index), 9, 4, "#5bc83a", text, 2.1, "#0d2a08")),
    word("novation", 13.25, 57.05, 227.8, 232.8, "#f1f2f4", 800),
    word("LAUNCH", 159.3, 187.4, 228.3, 232.9, "#5bc83a", 700),
    word("PAD", 188.2, 201.66, 228.3, 232.9, "#5bc83a", 300),
  ],
};

export const launchpadS: LaunchpadHardware = {
  ...launchpadMk1,
  // Estimate: from the S render's corner.
  radiusMm: 9,
  plateTop: "#6a6d72",
  plateBottom: "#55585d",
  keys: [
    ...buttonRow(classicGrid, 0, 0, classicTopYMm, classicRound, Array.from({ length: 8 }, () => noLegend)),
    ...pads(classicGrid, 0, 1),
    ...buttonColumn(classicGrid, 8, 1, classicSideXMm, classicRound, Array.from({ length: 8 }, () => noLegend)),
  ],
  marksUnder: [],
  // Measured on the S render: each word's and arrow's ink box.
  marks: [
    ...["session", "user 1", "user 2"].map((text, index) => centredText(text, padX(classicGrid, index + 4), 10, 2.6, "#f4f5f6")),
    word("▲", 19.8, 27.7, 7.6, 12.55, "#f4f5f6"),
    word("▼", 43.6, 52.1, 9.2, 15, "#f4f5f6"),
    word("◀", 68.4, 74.3, 7.1, 15, "#f4f5f6"),
    word("▶", 93.8, 99.6, 7.1, 15, "#f4f5f6"),
    ...[[31.4, 40.4], [55.2, 64.7], [79.6, 88.5], [103.9, 111.3]].map(([x1Mm, x2Mm]) => line(x1Mm, 11.05, x2Mm, 11.05, "#e8e9eb", 0.5)),
    line(padX(classicGrid, 5) - 8, 6.6, padX(classicGrid, 6) + 8, 6.6, "#e8e9eb", 0.4),
    box(padX(classicGrid, 7), 10, 13, 4.2, "#f08a24", "mixer", 2.5, "#ffffff"),
    ...abletonBars(202.6, 22.6, 4.8, "#f4f5f6"),
    word("Ableton", 213.3, 232.7, 22.6, 27.45, "#f4f5f6"),
    ...sideLegends.map((_, index) => word("▷", 226.1, 232.3, padY(classicGrid, index) - 5.75, padY(classicGrid, index) - 0.5, "#f4f5f6")),
    ...sideLegends.map((text, index) => box(229.5, padY(classicGrid, index) + 4.6, 9.5, 3.8, "#f08a24", text, 2, "#ffffff")),
    word("novation", 13.25, 56.65, 228.9, 233.35, "#f4f5f6", 800),
    word("LAUNCH", 156.7, 183.1, 229, 233.35, "#f08a24", 700),
    word("PAD", 183.5, 195.3, 229, 233.35, "#f4f5f6", 300),
    rect(196.6, 229, 201.66, 233.9, "#f08a24", 0.4),
    word("S", 197.9, 200.4, 229.6, 233.3, "#ffffff"),
  ],
};

/*
 * Launchpad Mini Mk1 and Mk2: one body. Body: 185 by 185 mm, Novation's 2015 Mini page. Keys:
 * measured on web/public/images/devices/original/launchpad-mini-mk1.png (997 px body).
 */
const miniGrid: PadGrid = {
  firstCentreXMm: 19.5,
  firstCentreYMm: 38.8,
  pitchXMm: 18.08,
  pitchYMm: 18.08,
  sizeMm: 14.9,
  // Estimate.
  radiusMm: 1.2,
  chamferMm: 3.4,
};
// Measured: round buttons 10.4 mm across, top row at 21.1 mm, side column at 163.7 mm.
const miniRound = round(10.4, "face");

export const launchpadMini: LaunchpadHardware = {
  kind: "launchpad",
  widthMm: 185,
  heightMm: 185,
  // Estimate: from the photo's corner.
  radiusMm: 5.4,
  plateTop: "#46494e",
  plateBottom: "#3a3c41",
  led: "red_green",
  columns: 9,
  rows: 9,
  padMm: miniGrid.sizeMm,
  subLegendMm: 2.5,
  keys: [
    ...buttonRow(miniGrid, 0, 0, 21.1, miniRound, Array.from({ length: 8 }, () => noLegend)),
    ...pads(miniGrid, 0, 1),
    ...buttonColumn(miniGrid, 8, 1, 163.7, miniRound, Array.from({ length: 8 }, () => noLegend)),
  ],
  marksUnder: [],
  marks: [
    { kind: "centre_diamond", centreXMm: padX(miniGrid, 3.5), centreYMm: padY(miniGrid, 3.5), sizeMm: 3.4 * 1.15, isLogo: false },
    ...[1, 2, 3, 4, 5, 6, 7, 8].map((number, index) => centredText(String(number), padX(miniGrid, index), 11.9, 2.9, "#f2f3f5")),
    ..."ABCDEFGH".split("").map((letter, index) => centredText(letter, 173.6, padY(miniGrid, index), 2.9, "#f2f3f5")),
    { kind: "novation_logo", centreXMm: 167.75, centreYMm: 16.8, sizeMm: 11.5 },
    word("novation", 12.05, 50.35, 177.3, 181.9, "#f4f5f6", 800),
    word("LAUNCH", 97.3, 124.7, 177.3, 181.3, "#f4f5f6", 700),
    word("PAD", 125, 137.2, 177.3, 181.3, "#f4f5f6", 300),
    rect(139.3, 176.3, 153.51, 182.6, "#eef0f2", 0.5),
    word("MINI", 140.6, 152.3, 177.4, 181.1, "#3a3c41"),
  ],
};

/*
 * Launchpad Mk2. Body: 240 by 240 mm, Novation's 2019 Mk2 page. Keys: measured on Novation's
 * overhead render from that page (1058 px body).
 */
const mk2Grid: PadGrid = {
  firstCentreXMm: 23.1,
  firstCentreYMm: 47.4,
  pitchXMm: 24.2,
  pitchYMm: 24.2,
  sizeMm: 19.6,
  // Estimate.
  radiusMm: 1.4,
  chamferMm: 3.6,
};
// Measured: ring-lit round buttons 14.7 mm across, top row at 22.7 mm, side column at 217.0 mm.
const mk2Round = round(14.7, "ring");

export const launchpadMk2: LaunchpadHardware = {
  kind: "launchpad",
  widthMm: 240,
  heightMm: 240,
  // Estimate.
  radiusMm: 5,
  plateTop: "#18191c",
  plateBottom: "#101113",
  led: "rgb",
  columns: 9,
  rows: 9,
  padMm: mk2Grid.sizeMm,
  subLegendMm: 2.5,
  keys: [
    ...buttonRow(mk2Grid, 0, 0, 22.7, mk2Round, printedAll(["▲", "▼", "◀", "▶", "Session", "User 1", "User 2", "Mixer"])),
    ...pads(mk2Grid, 0, 1),
    ...buttonColumn(mk2Grid, 8, 1, 217, mk2Round, printedAll(Array.from({ length: 8 }, () => "▷"))),
  ],
  marksUnder: [line(padX(mk2Grid, 4), 22.7, padX(mk2Grid, 7), 22.7, "#c3c8cf", 0.4)],
  marks: [
    { kind: "centre_diamond", centreXMm: padX(mk2Grid, 3.5), centreYMm: padY(mk2Grid, 3.5), sizeMm: 3.6 * 1.15, isLogo: true },
    { kind: "novation_logo", centreXMm: 17.8, centreYMm: 7.4, sizeMm: 9 },
    word("novation", 25.8, 70.3, 3.9, 8.8, "#f4f5f6", 700),
    word("LAUNCH", 162.9, 189.9, 4.6, 8.8, "#f4f5f6", 700),
    word("PAD", 190.3, 202.3, 4.6, 8.8, "#f4f5f6", 300),
    ...abletonBars(206, 20.3, 4.3, "#f4f5f6"),
    word("Ableton", 216.3, 233.9, 20.3, 24.6, "#f4f5f6"),
    ...["Volume", "Pan", "Send A", "Send B", "Stop", "Mute", "Solo", "Record\nArm"].map((text, index): DeviceMark =>
      ({ kind: "text", text, xMm: 226.4, yMm: padY(mk2Grid, index), sizeMm: 2.6, color: "#f4f5f6", weight: 600, anchor: "start", baseline: "central" })),
  ],
};

/*
 * Launchpad Pro (Mk1). Body: 260 by 260 mm, Novation's 2018 Pro page. Keys: measured on Novation's
 * overhead render LPP-overhead-676-676.png (672 px body, about 0.4 mm per pixel).
 */
const proGrid: PadGrid = {
  firstCentreXMm: 45.8,
  firstCentreYMm: 45.6,
  pitchXMm: 24.05,
  pitchYMm: 24.07,
  sizeMm: 19.9,
  // Estimate.
  radiusMm: 1.5,
  chamferMm: 3.6,
};
// Measured: ring-lit round buttons 15.1 mm across.
const proRound = round(15.1, "ring");

export const launchpadPro: LaunchpadHardware = {
  kind: "launchpad",
  widthMm: 260,
  heightMm: 260,
  // Estimate.
  radiusMm: 4,
  plateTop: "#18191c",
  plateBottom: "#0f1012",
  led: "rgb",
  columns: 10,
  rows: 10,
  padMm: proGrid.sizeMm,
  subLegendMm: 2.5,
  keys: [
    // Measured: Setup, 8.1 mm across at 21.7, 21.6, has no LED.
    button(0, 0, 21.7, 21.6, round(8.1, "none"), noLegend),
    // Measured: top row at 21.9 mm, left column at 22.0, right column at 238.7, bottom row at 238.9.
    ...buttonRow(proGrid, 0, 1, 21.9, proRound, printedAll(["▲", "▼", "◀", "▶", "Session", "Note", "Device", "User"])),
    ...buttonColumn(proGrid, 0, 1, 22, proRound, printedAll(["Shift", "Click", "Undo", "Delete", "Quantise", "Duplicate", "Double", "○"])),
    ...pads(proGrid, 1, 1),
    ...buttonColumn(proGrid, 9, 1, 238.7, proRound, printedAll(Array.from({ length: 8 }, () => "▷"))),
    ...buttonRow(proGrid, 9, 1, 238.9, proRound, printedAll(["Record\nArm", "Track\nSelect", "Mute", "Solo", "Volume", "Pan", "Sends", "Stop\nClip"])),
  ],
  marksUnder: [],
  marks: [
    { kind: "centre_diamond", centreXMm: padX(proGrid, 3.5), centreYMm: padY(proGrid, 3.5), sizeMm: 3.6 * 1.15, isLogo: true },
    centredText("Setup", 21.7, 15.1, 2.3, "#e9ebee", 600),
    centredText("Redo", 22, padY(proGrid, 2) - 9.6, 2.1, "#e9ebee", 600),
    centredText("Record\nQuantise", 22, padY(proGrid, 4) - 10.4, 2.1, "#e9ebee", 600),
    { kind: "novation_logo", centreXMm: 40.05, centreYMm: 9.05, sizeMm: 8.4 },
    word("novation", 46.05, 87.85, 6.2, 10.9, "#f4f5f6", 700),
    word("LAUNCH", 171.25, 195.85, 7.2, 11.4, "#f4f5f6", 700),
    word("PAD", 196.75, 207.85, 7.2, 11.4, "#f4f5f6", 300),
    rect(209.2, 6.3, 224.1, 12.3, "#e8eaed", 0.5),
    word("PRO", 210.2, 223.1, 7.3, 11.3, "#2a2b2e", 300),
  ],
};
