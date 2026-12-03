import { LaunchpadHardware, Legend } from "./hardware";
import { button, buttonColumn, buttonRow, centredText, circleGlyphScale, line, PadGrid, pads, padX, printed, printedAll, square } from "./launchpads";

/*
 * Launchpad X. Body: 241 by 241 mm, Novation's X product page. Keys: measured on
 * web/public/images/devices/original/launchpad-x.png (1063 px top face). The buttons are pad-sized
 * squares on the pad pitch, a uniform 9 by 9 grid; the top-right cell is the logo LED.
 */
const xGrid: PadGrid = {
  firstCentreXMm: 24,
  firstCentreYMm: 47.3,
  pitchXMm: 24.13,
  pitchYMm: 24.13,
  sizeMm: 20.4,
  // Estimate.
  radiusMm: 1.3,
  chamferMm: 4.4,
};

export const launchpadX: LaunchpadHardware = {
  kind: "launchpad",
  widthMm: 241,
  heightMm: 241,
  // Estimate.
  radiusMm: 2,
  plateTop: "#2a2b2f",
  plateBottom: "#202125",
  led: "rgb",
  columns: 9,
  rows: 9,
  padMm: xGrid.sizeMm,
  subLegendMm: 2.55,
  keys: [
    ...buttonRow(xGrid, 0, 0, 23.2, square(20.4, 20.4), printedAll(
      ["▲", "▼", "◀", "▶", "Session", "Note", "Custom", "○"],
      ["", "", "", "", "Mixer", "", "", "Capture MIDI"],
    )),
    ...pads(xGrid, 0, 1),
    ...buttonColumn(xGrid, 8, 1, 217, square(20.4, 20.4), printedAll(
      Array.from({ length: 8 }, () => ">"),
      ["Volume", "Pan", "Send A", "Send B", "Stop Clip", "Mute", "Solo", "Record Arm"],
    )),
  ],
  marksUnder: [],
  marks: [{ kind: "logo_cell", centreXMm: 217, centreYMm: 23.2, sizeMm: 20.4, logoXMm: 217.1, logoYMm: 23.75, logoMm: 13.4 }],
};

/*
 * Launchpad Mini Mk3. Body: 180 by 180 mm, Novation's Mini Mk3 product page. Keys: measured on
 * web/public/images/devices/original/launchpad-mini-mk3.png (1073 px top face). The X's layout at
 * an 18.0 mm pitch.
 */
const miniMk3Grid: PadGrid = {
  firstCentreXMm: 17.9,
  firstCentreYMm: 35.4,
  pitchXMm: 18.01,
  pitchYMm: 18.02,
  sizeMm: 14.85,
  // Estimate.
  radiusMm: 1.1,
  chamferMm: 3.3,
};

export const launchpadMiniMk3: LaunchpadHardware = {
  kind: "launchpad",
  widthMm: 180,
  heightMm: 180,
  // Estimate.
  radiusMm: 2,
  plateTop: "#2a2b2f",
  plateBottom: "#202125",
  led: "rgb",
  columns: 9,
  rows: 9,
  padMm: miniMk3Grid.sizeMm,
  subLegendMm: 2.5,
  keys: [
    ...buttonRow(miniMk3Grid, 0, 0, 17.4, square(14.85, 14.85), printedAll(["▲", "▼", "◀", "▶", "Session", "Drums", "Keys", "User"])),
    ...pads(miniMk3Grid, 0, 1),
    ...buttonColumn(miniMk3Grid, 8, 1, 161.9, square(14.85, 14.85), printedAll([">", ">", ">", ">", ">", ">", ">", "Stop\nSolo\nMute"])),
  ],
  marksUnder: [],
  marks: [
    centredText("Custom", padX(miniMk3Grid, 6), 6.6, 2.4, "#d9dbdf"),
    line(padX(miniMk3Grid, 5) - 7, 6.6, 118.5, 6.6, "#8d9198", 0.3),
    line(133.2, 6.6, padX(miniMk3Grid, 7) + 7, 6.6, "#8d9198", 0.3),
    { kind: "logo_cell", centreXMm: 161.9, centreYMm: 17.4, sizeMm: 14.85, logoXMm: 161.7, logoYMm: 17.95, logoMm: 11 },
  ],
};

/*
 * Launchpad Pro Mk3. Body: 268 by 268 mm, Novation's Pro Mk3 product page. Keys: measured on
 * web/public/images/devices/original/launchpad-pro-mk3.png (1068 px top face); the two bottom rows
 * on a 3x crop of it.
 */
const proMk3Grid: PadGrid = {
  firstCentreXMm: 49.56,
  firstCentreYMm: 47.25,
  pitchXMm: 24.11,
  pitchYMm: 24.1,
  sizeMm: 20.6,
  // Estimate.
  radiusMm: 1.3,
  chamferMm: 4.4,
};
const proMk3Square = square(20.6, 20.6);

export const launchpadProMk3: LaunchpadHardware = {
  kind: "launchpad",
  widthMm: 268,
  heightMm: 268,
  // Estimate.
  radiusMm: 2.4,
  plateTop: "#2a2b2f",
  plateBottom: "#202125",
  led: "rgb",
  columns: 10,
  rows: 11,
  padMm: proMk3Grid.sizeMm,
  subLegendMm: 2.35,
  keys: [
    // Measured: Shift and Setup are 10.8 mm squares at 25.6, 23.15 and 24.5, 242.2.
    button(0, 0, 25.6, 23.15, square(10.8, 10.8), printed("Shift")),
    // Measured: top row at 23.15 mm, left column at 25.45, right column at 242.4.
    ...buttonRow(proMk3Grid, 0, 1, 23.15, proMk3Square, printedAll(
      ["◀", "▶", "Session", "Note", "Chord", "Custom", "Sequencer", "Projects"],
      ["", "", "", "", "", "", "", "Save"],
    )),
    ...buttonColumn(proMk3Grid, 0, 1, 25.45, proMk3Square, [
      ...printedAll(
        ["▲", "▼", "Clear", "Duplicate", "Quantise", "Fixed Length"],
        ["", "", "", "Double", "Record Quantise", ""],
      ),
      printed("▷", "", 1, "#3ddc84"),
      printed("○", "Capture MIDI", circleGlyphScale, "#e8735f"),
    ]),
    ...pads(proMk3Grid, 1, 1),
    ...buttonColumn(proMk3Grid, 9, 1, 242.4, proMk3Square, printedAll(
      Array.from({ length: 8 }, () => ">"),
      ["Patterns", "Steps", "Pattern Settings", "Velocity", "Probability", "Mutation", "Micro Step", "Print to Clip"],
    )),
    // Measured: track buttons 20.6 by 10.3 mm at 235.3, the bottom row 20.6 by 10.5 at 248.9.
    ...buttonRow(proMk3Grid, 9, 1, 235.3, square(20.6, 10.3), Array.from({ length: 8 }, (): Legend => ({ kind: "bar" }))),
    button(0, 9, 24.5, 242.2, square(10.8, 10.8), printed("Setup")),
    ...buttonRow(proMk3Grid, 10, 1, 248.9, square(20.6, 10.5), [
      ["Record Arm", "Undo"],
      ["Mute", "Redo"],
      ["Solo", "Click"],
      ["Volume", "•"],
      ["Pan", "••"],
      ["Sends", "Tap"],
      ["Device", "Tempo"],
      ["Stop Clip", "Swing"],
    ].map(([text, sub]) => ({ ...printed(text, sub), textAt: 0.34, subAt: 0.69 }))),
  ],
  marksUnder: [],
  marks: [{ kind: "logo_cell", centreXMm: 242.4, centreYMm: 23.15, sizeMm: 20.6, logoXMm: 242.5, logoYMm: 23.95, logoMm: 13.4 }],
};
