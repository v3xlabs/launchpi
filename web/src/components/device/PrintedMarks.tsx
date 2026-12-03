import { Component, For, JSX } from "solid-js";

import { DeviceMark } from "./hardware";

const fontFamily = "system-ui, -apple-system, \"Segoe UI\", sans-serif";
const lineHeightEm = 1.05;
const inkContext = document.createElement("canvas").getContext("2d");

/** A run's ink per unit of font size: left and right of its origin, its ascent, and its advance. */
const inkOf = (text: string, weight: number) => {
  if (inkContext === null) throw new Error("This browser cannot measure text: it has no 2D canvas.");

  inkContext.font = `${weight} 100px ${fontFamily}`;
  const metrics = inkContext.measureText(text);

  return {
    left: -metrics.actualBoundingBoxLeft / 100,
    right: metrics.actualBoundingBoxRight / 100,
    ascent: metrics.actualBoundingBoxAscent / 100,
    advance: metrics.width / 100,
  };
};

/** Novation's logo, traced from the Mini Mk3 render, in a 100 unit square. */
const NovationLogo: Component<{ centreXMm: number; centreYMm: number; sizeMm: number; }> = properties => (
  <svg
    x={properties.centreXMm - properties.sizeMm / 2}
    y={properties.centreYMm - properties.sizeMm / 2}
    width={properties.sizeMm}
    height={properties.sizeMm}
    viewBox="0 0 100 100"
  >
    <rect
      width="100"
      height="100"
      rx="8"
      fill="#f4f5f6"
    />
    <path d="M51 8 L71 27 L29 68 L10 49 Z" fill="#111214" />
    <path d="M35.4 74 L76.6 32.4 L86.4 41.8 A14 14 0 0 1 86.5 61.4 L55.2 93.4 Z" fill="#111214" />
  </svg>
);

/** The marks never change for a body, so each one is drawn once. */
const markElement = (mark: DeviceMark): JSX.Element => {
  switch (mark.kind) {
    case "word": {
      // The system font differs per platform, so the word is stretched to the ink box measured on
      // the photo instead of trusting a font size.
      const ink = inkOf(mark.text, mark.weight);
      const sizeMm = (mark.baselineMm - mark.topMm) / ink.ascent;
      const stretch = (mark.rightMm - mark.leftMm) / ((ink.right - ink.left) * sizeMm);

      return (
        <text
          x={mark.leftMm - ink.left * sizeMm * stretch}
          y={mark.baselineMm}
          font-size={String(sizeMm)}
          font-weight={mark.weight}
          fill={mark.color}
          textLength={ink.advance * sizeMm * stretch}
          lengthAdjust="spacingAndGlyphs"
        >
          {mark.text}
        </text>
      );
    }
    case "text": {
      const lines = mark.text.split("\n");

      return (
        <text
          y={mark.yMm}
          font-size={String(mark.sizeMm)}
          font-weight={mark.weight}
          fill={mark.color}
          text-anchor={mark.anchor}
          dominant-baseline={mark.baseline}
        >
          <For each={lines}>
            {(text, index) => (
              <tspan x={mark.xMm} dy={`${index() === 0 ? (-(lines.length - 1) / 2) * lineHeightEm : lineHeightEm}em`}>
                {text}
              </tspan>
            )}
          </For>
        </text>
      );
    }
    case "rect": {
      return (
        <rect
          x={mark.leftMm}
          y={mark.topMm}
          width={mark.rightMm - mark.leftMm}
          height={mark.bottomMm - mark.topMm}
          rx={mark.radiusMm}
          fill={mark.fill ?? "none"}
          stroke={mark.stroke ?? "none"}
          stroke-width={mark.strokeMm}
        />
      );
    }
    case "line": {
      return (
        <line
          x1={mark.x1Mm}
          y1={mark.y1Mm}
          x2={mark.x2Mm}
          y2={mark.y2Mm}
          stroke={mark.color}
          stroke-width={mark.widthMm}
        />
      );
    }
    case "path": {
      return (
        <path
          d={mark.d}
          fill="none"
          stroke={mark.stroke}
          stroke-width={mark.strokeMm}
        />
      );
    }
    case "box": {
      return (
        <>
          <rect
            x={mark.centreXMm - mark.widthMm / 2}
            y={mark.centreYMm - mark.heightMm / 2}
            width={mark.widthMm}
            height={mark.heightMm}
            rx={0.8}
            fill={mark.fill}
          />
          <text
            x={mark.centreXMm}
            y={mark.centreYMm}
            font-size={String(mark.sizeMm)}
            font-weight={600}
            fill={mark.color}
            text-anchor="middle"
            dominant-baseline="central"
          >
            {mark.text}
          </text>
        </>
      );
    }
    case "novation_logo": {
      return <NovationLogo centreXMm={mark.centreXMm} centreYMm={mark.centreYMm} sizeMm={mark.sizeMm} />;
    }
    case "logo_cell": {
      return (
        <>
          <rect
            x={mark.centreXMm - mark.sizeMm / 2}
            y={mark.centreYMm - mark.sizeMm / 2}
            width={mark.sizeMm}
            height={mark.sizeMm}
            rx={1.2}
            fill="#121316"
          />
          <NovationLogo centreXMm={mark.logoXMm} centreYMm={mark.logoYMm} sizeMm={mark.logoMm} />
        </>
      );
    }
    case "centre_diamond": {
      return (
        <rect
          x={mark.centreXMm - mark.sizeMm / 2}
          y={mark.centreYMm - mark.sizeMm / 2}
          width={mark.sizeMm}
          height={mark.sizeMm}
          rx={0.4}
          transform={`rotate(45 ${mark.centreXMm} ${mark.centreYMm})`}
          fill={mark.isLogo ? "#0b0b0c" : "#202124"}
          stroke={mark.isLogo ? "#3b3d42" : "none"}
          stroke-width={0.3}
        />
      );
    }
  }
};

/** Print on a Launchpad's top face, drawn in millimetres over the whole body. */
export const PrintedMarks: Component<{ widthMm: number; heightMm: number; marks: DeviceMark[]; }> = properties => (
  <svg
    class="device-print"
    viewBox={`0 0 ${properties.widthMm} ${properties.heightMm}`}
    font-family={fontFamily}
    aria-hidden="true"
  >
    <For each={properties.marks}>{markElement}</For>
  </svg>
);
