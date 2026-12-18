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
  wellFinish: string;
  /** Extra space after this column, for decks that split their keys into two groups. */
  groupAfterColumn: number | null;
  groupGapMm: number;
};

export type RackEars = {
  widthMm: number;
  cornerRadiusMm: number;
  leftFinish: string;
  rightFinish: string;
  chassisFinish: string;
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
  plate: MmRect & { finish: string | null; };
  plateRadiusMm: number;
  ears: RackEars | null;
  /** Recessed panels behind the dials. */
  insets: Array<MmRect & { finish: string; }>;
  insetRadiusMm: number;
  keys: KeyGrid;
  dials: Array<{ index: number; xMm: number; yMm: number; }>;
  ringOuterMm: number;
  ringInnerMm: number;
  knobMm: number;
  marks: DeviceMark[];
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
    | { kind: "path"; d: string; fill: string; }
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
  // Elgato Stream Deck Studio, TimeToStreamline_Desktop.png.
  plate: {
    xMm: studioEarMm,
    yMm: studioPlateTopMm,
    widthMm: 447,
    heightMm: 43.7,
    finish: "linear-gradient(transparent, #0002), linear-gradient(90deg, #090909 0.14%, #373737 0.35%, #414141 42% 99.65%, #090909 99.86%)",
  },
  // Square where it meets the ears in the render; measured 1.8 mm at the ears' outer corners.
  plateRadiusMm: 1.8,
  ears: {
    widthMm: studioEarMm,
    cornerRadiusMm: 1.8,
    leftFinish: "linear-gradient(#363636, #313131)",
    rightFinish: "linear-gradient(#404040, #3a3a3a)",
    chassisFinish: "linear-gradient(#757575, #282828)",
    slots: [{ xMm: 8.75, yMm: 6.35 }, { xMm: 8.75, yMm: 38.1 }],
    // Measured: stadium-shaped slots in the render's alpha channel.
    slotWidthMm: 10.8,
    slotHeightMm: 5.5,
  },
  // Measured: the recessed panel behind each dial, 43.6 by 38.2 mm, 21.1 mm from the left edge.
  insets: [
    { xMm: 21.1, yMm: studioInsetTopMm, widthMm: 43.6, heightMm: studioInsetHeightMm, finish: "linear-gradient(#404040, #393939)" },
    { xMm: 482.6 - 21.1 - 43.6, yMm: studioInsetTopMm, widthMm: 43.6, heightMm: studioInsetHeightMm, finish: "linear-gradient(#4b4b4b, #444444)" },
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
    wellFinish: "linear-gradient(#828587, #171819 20%, #a1a5a6 48%, #141414 80%, #171717)",
    groupAfterColumn: 7,
    groupGapMm: 3.8,
  },
  // Measured: dial centres 35.0 and 447.6 mm from the left ear tip, centred on the plate.
  dials: [{ index: 0, xMm: 35, yMm: 22.2 }, { index: 1, xMm: 447.6, yMm: 22.2 }],
  // Measured: the LED ring is 24.6 mm outside and 20.7 mm inside, the knob top 15.8 mm.
  ringOuterMm: 24.6,
  ringInnerMm: 20.7,
  knobMm: 15.8,
  // Elgato Stream Deck Studio, TimeToStreamline_Desktop.png and ATF_02.jpg.
  marks: [
    {
      kind: "path",
      fill: "#f2f1f0",
      d: `M53.515 22.164a3.078 3.066 0 1 0 6.156 0a3.078 3.066 0 1 0 -6.156 0Z
          M53.86 22.164a2.733 2.73 0 1 1 5.466 0a2.733 2.73 0 1 1 -5.466 0Z
          M55.464 21.582a1.98 1.98 0 0 1 0 1.164a.245 .245 0 0 1 -.468 -.144a1.49 1.49 0 0 0 0 -.876a.245 .245 0 0 1 .468 -.144Z
          M56.243 21.26a2.95 2.95 0 0 1 0 1.808a.24 .24 0 0 1 -.457 -.147a2.47 2.47 0 0 0 0 -1.514a.24 .24 0 0 1 .457 -.147Z
          M57.071 20.974a3.98 3.98 0 0 1 0 2.38a.24 .24 0 0 1 -.458 -.144a3.5 3.5 0 0 0 0 -2.092a.24 .24 0 0 1 .458 -.144Z
          M57.854 20.635a4.65 4.65 0 0 1 0 3.058a.24 .24 0 0 1 -.453 -.158a4.17 4.17 0 0 0 0 -2.742a.24 .24 0 0 1 .453 -.158Z`,
    },
    { kind: "path", fill: "#0a0a0b", d: "M425.48 19.38a2.035 2.035 0 0 1 4.07 0v5.635a2.035 2.035 0 0 1 -4.07 0Z" },
    { kind: "path", fill: "#545456", d: "M425.77 19.38a1.685 1.685 0 0 1 3.37 0v5.635a1.685 1.685 0 0 1 -3.37 0Z" },
    { kind: "path", fill: "#050506", d: "M426.08 19.38a1.375 1.375 0 0 1 2.75 0v5.635a1.375 1.375 0 0 1 -2.75 0Z" },
    { kind: "path", fill: "#414143", d: "M427.16 19.25h.58v5.9h-.58Z" },
    {
      kind: "path",
      fill: "#f2f1f0",
      d: `M426.311 29.495H427.191V29.831H426.652L426.635 30.136C426.716 30.061 426.803 30.028 426.912 30.028C427.218 30.028 427.291 30.259 427.291 30.611C427.291 31.066 427.168 31.294 426.759 31.294C426.412 31.294 426.26 31.148 426.26 30.784H426.644C426.644 30.921 426.675 30.996 426.765 30.996C426.866 30.996 426.884 30.904 426.884 30.646C426.884 30.411 426.863 30.328 426.764 30.328C426.694 30.328 426.657 30.364 426.644 30.461H426.263Z
          M427.709 29.495H428.175L428.387 30.764L428.605 29.495H429.071L428.654 31.257H428.132Z`,
    },
    {
      kind: "path",
      fill: "#f2f1f0",
      d: `M424.385 32.226H425.265V32.562H424.726L424.709 32.867C424.79 32.792 424.877 32.759 424.986 32.759C425.292 32.759 425.365 32.99 425.365 33.342C425.365 33.797 425.242 34.025 424.833 34.025C424.486 34.025 424.334 33.879 424.334 33.515H424.718C424.718 33.652 424.749 33.727 424.839 33.727C424.94 33.727 424.958 33.635 424.958 33.377C424.958 33.142 424.937 33.059 424.838 33.059C424.768 33.059 424.731 33.095 424.718 33.192H424.337Z
          M425.905 32.21C426.364 32.21 426.418 32.519 426.418 33.109C426.418 33.698 426.364 34.009 425.905 34.009C425.442 34.009 425.392 33.698 425.392 33.109C425.392 32.519 425.442 32.21 425.905 32.21ZM425.905 32.509C425.795 32.509 425.792 32.625 425.792 33.109C425.792 33.594 425.795 33.711 425.905 33.711C426.016 33.711 426.019 33.594 426.019 33.109C426.019 32.625 426.016 32.509 425.905 32.509Z
          M426.991 32.21C427.45 32.21 427.504 32.519 427.504 33.109C427.504 33.698 427.45 34.009 426.991 34.009C426.528 34.009 426.478 33.698 426.478 33.109C426.478 32.519 426.528 32.21 426.991 32.21ZM426.991 32.509C426.881 32.509 426.878 32.625 426.878 33.109C426.878 33.594 426.881 33.711 426.991 33.711C427.102 33.711 427.105 33.594 427.105 33.109C427.105 32.625 427.102 32.509 426.991 32.509Z
          M427.933 32.669H428.308V32.812C428.376 32.692 428.473 32.636 428.614 32.636C428.766 32.636 428.863 32.703 428.903 32.831C428.99 32.689 429.096 32.636 429.242 32.636C429.476 32.636 429.563 32.784 429.563 33.033V33.966H429.165V33.109C429.165 32.989 429.135 32.944 429.059 32.944C428.984 32.944 428.947 33.005 428.947 33.109V33.966H428.549V33.109C428.549 32.989 428.519 32.944 428.443 32.944C428.368 32.944 428.331 33.005 428.331 33.109V33.966H427.933Z
          M429.994 32.23H430.57L430.982 34.003H430.523L430.461 33.675H430.098L430.041 34.003H429.593ZM430.277 32.609L430.15 33.351H430.408Z`,
    },
  ],
};

/*
 * XL. Body: 182 by 112 mm, Elgato's XL technical specifications. Keys: measured on Elgato's only
 * straight-on XL render (ATF-06), scaled by the 182 mm body width.
 */
const streamDeckXl: DeckHardware = {
  kind: "deck",
  widthMm: 182,
  heightMm: 112,
  // Elgato Stream Deck XL, Device_shot_03 and Device_Shot_No_Cable_02.
  plate: {
    xMm: 0,
    yMm: 0,
    widthMm: 182,
    heightMm: 112,
    finish: "linear-gradient(172deg, #111013, #19181c 55%, #252329)",
  },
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
    wellFinish: "linear-gradient(#38343b, #100f13 22% 78%, #38373d)",
    groupAfterColumn: null,
    groupGapMm: 0,
  },
  dials: [],
  ringOuterMm: 0,
  ringInnerMm: 0,
  knobMm: 0,
  // Elgato Stream_Deck_XL.svg, scaled to the face in Stream-Deck-XL-ATF-06.jpg.
  marks: [
    {
      kind: "path",
      fill: "#f1f1f2",
      d: "M75.375 10.936L75.383 10.943L78.648 12.834C78.488 13.736 78.018 14.561 77.323 15.157C76.616 15.763 75.717 16.097 74.789 16.097C73.741 16.097 72.756 15.684 72.015 14.934C71.274 14.185 70.866 13.188 70.866 12.128C70.866 11.068 71.274 10.071 72.015 9.321C72.756 8.572 73.74 8.159 74.789 8.159C75.589 8.159 76.359 8.402 77.015 8.86C77.655 9.308 78.145 9.93 78.433 10.66C78.47 10.753 78.504 10.85 78.533 10.947L77.836 11.356C77.811 11.259 77.783 11.162 77.75 11.068C77.306 9.802 76.115 8.95 74.789 8.95C73.056 8.95 71.647 10.376 71.647 12.13C71.647 13.883 73.056 15.309 74.789 15.309C75.462 15.309 76.104 15.096 76.646 14.692C77.177 14.297 77.565 13.755 77.771 13.126L77.774 13.112L73.966 10.906V13.295L75.279 12.53L75.955 12.921L73.988 14.069L73.292 13.668V10.538L73.986 10.133L75.375 10.936Z",
    },
    {
      kind: "path",
      fill: "#f1f1f2",
      d: `M82.04 14.072C81.05 14.072 80.865 13.494 80.908 12.838H81.707C81.707 13.2 81.723 13.505 82.162 13.505C82.432 13.505 82.565 13.332 82.565 13.074C82.565 12.391 80.955 12.349 80.955 11.22C80.955 10.626 81.24 10.153 82.215 10.153C82.993 10.153 83.38 10.5 83.327 11.294H82.549C82.549 11.01 82.501 10.721 82.178 10.721C81.919 10.721 81.765 10.863 81.765 11.125C81.765 11.845 83.375 11.782 83.375 12.975C83.375 13.956 82.649 14.072 82.04 14.072Z
          M86.09 10.216V10.846H85.2V14.009H84.401V10.846H83.511V10.216H86.09Z
          M87.192 11.855H87.547C87.865 11.855 87.955 11.539 87.955 11.298C87.955 10.936 87.802 10.799 87.547 10.799H87.192V11.855ZM86.392 14.009V10.215H87.787C88.332 10.215 88.731 10.562 88.731 11.209C88.731 11.692 88.557 12.054 88.039 12.139L88.056 12.15C88.23 12.17 88.705 12.225 88.749 12.896C88.751 12.912 88.839 14.009 88.839 14.009H88.073C88.054 13.737 87.996 13.061 87.987 12.965C87.956 12.655 87.866 12.439 87.399 12.439H87.193V14.009H86.392Z
          M89.119 14.009V10.216H91.205V10.799H89.919V11.734H91.105V12.318H89.919V13.426H91.248V14.009H89.119Z
          M92.964 10.946H92.953L92.588 12.585H93.351L92.964 10.946ZM91.423 14.009L92.482 10.216H93.536L94.573 14.009H93.732L93.52 13.169H92.429L92.211 14.009H91.423Z
          M94.829 14.009V10.216H96.116L96.714 12.796H96.725L97.36 10.216H98.604V14.009H97.826V11.083H97.815L97.079 14.009H96.317L95.618 11.083H95.607V14.009H94.829Z
          M101.302 13.426H101.688C102.175 13.426 102.27 13.063 102.27 12.112C102.27 11.413 102.27 10.799 101.715 10.799H101.302V13.426ZM100.502 10.216H101.836C102.885 10.216 103.08 10.909 103.08 12.091C103.08 12.674 103.17 14.008 101.805 14.008H100.502V10.216H100.502Z
          M103.458 14.009V10.216H105.544V10.799H104.258V11.734H105.443V12.318H104.258V13.426H105.586V14.009H103.458Z
          M105.857 12.113C105.857 11.109 105.857 10.153 107.176 10.153C107.991 10.153 108.319 10.6 108.287 11.414H107.504C107.504 10.909 107.414 10.72 107.176 10.72C106.725 10.72 106.667 11.14 106.667 12.113C106.667 13.084 106.725 13.505 107.176 13.505C107.546 13.505 107.53 13.032 107.541 12.733H108.33C108.33 13.747 107.922 14.073 107.176 14.073C105.857 14.072 105.857 13.106 105.857 12.113Z
          M110.433 10.216H111.312L110.242 11.918L111.312 14.009H110.412L109.496 12.065H109.485V14.009H108.686V10.216H109.485V11.84H109.496L110.433 10.216Z`,
    },
  ],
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
    wellFinish: "#08080a",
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
    plate: { xMm: 0, yMm: 0, widthMm, heightMm, finish: null },
    keys,
    dials: centres.map(centre => ({
      index: centre.index,
      xMm: keys.firstCentreXMm + centre.column * keys.pitchXMm,
      yMm: keys.firstCentreYMm + centre.row * keys.pitchYMm,
    })),
    ringOuterMm: plainRingMm,
    ringInnerMm: plainRingMm * 0.84,
    knobMm: plainRingMm * 0.64,
    marks: [],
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

export const hasRackEars = (hardware: Hardware): boolean => hardware.kind === "deck" && hardware.ears !== null;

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
