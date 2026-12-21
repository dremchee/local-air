---
name: Local Air
description: Bilingual marketing site and audience guides for the Qingping CGS1.
colors:
  silver: "#d6d6d6"
  contour: "#cacaca"
  graph-guide: "#9c9c9c"
  paper: "#0d0d0d"
  comparison: "#080808"
  footer: "#050505"
  text: "#dedede"
  annotation: "#aaa"
  rule: "#393939"
  active: "white"
typography:
  display:
    fontFamily: "Archivo, var(--vp-font-family-base)"
    fontSize: "9.96cqw"
    fontWeight: 400
    lineHeight: 0.94
    letterSpacing: "-.04em"
  index:
    fontFamily: "Archivo, var(--vp-font-family-base)"
    fontSize: "10.65cqw"
    fontWeight: 400
    lineHeight: 0.94
    letterSpacing: "-.01em"
  qualifier:
    fontFamily: "var(--vp-font-family-base)"
    fontSize: "1.64cqw"
    fontWeight: 320
    lineHeight: 1.08
    letterSpacing: ".015em"
  headline:
    fontFamily: "Archivo, var(--vp-font-family-base)"
    fontSize: "6.35cqw"
    fontWeight: 400
    lineHeight: 1
    letterSpacing: "-.04em"
  title:
    fontFamily: "var(--vp-font-family-base)"
    fontSize: "clamp(20px, 2.1cqw, 38px)"
    fontWeight: 500
    lineHeight: 1.1
    letterSpacing: "-.02em"
  body:
    fontFamily: "var(--vp-font-family-base)"
    fontSize: "clamp(16px, 1.37vw, 26px)"
    fontWeight: 330
    lineHeight: 1.35
    letterSpacing: ".002em"
  label:
    fontFamily: "var(--vp-font-family-base)"
    fontSize: "1.94cqw"
    fontWeight: 560
    lineHeight: 1.1
    letterSpacing: ".015em"
spacing:
  inset: "4cqw"
  mobile-inset: "5cqw"
  chapter-gap: "9cqw"
  switch-gap: "1.5em"
components:
  mast:
    textColor: "{colors.silver}"
    typography: "{typography.display}"
    padding: "1.45cqw 3.25cqw 0"
  comparison-row:
    backgroundColor: "{colors.comparison}"
    textColor: "{colors.text}"
    padding: "2.4cqw 0"
  guide-nav:
    textColor: "{colors.text}"
    padding: "1.7em 0"
  switch:
    textColor: "{colors.annotation}"
    padding: ".7em 0"
  switch-pressed:
    textColor: "{colors.active}"
  action:
    typography: "{typography.title}"
    textColor: "{colors.text}"
  copy:
    textColor: "{colors.text}"
---

# Design System: Local Air

## Overview

**Creative North Star: "The Numbered Technical Manual"**

A large chapter number and a short heading frame a single CGS1. The opening drawing shows how the display fits together. As the reader scrolls, the same device comes to life and turns to show the screen, side and USB connection.

This system applies to the English and Russian marketing pages and audience guides under `site/.vitepress/theme/promo`. The device display, management panel and VitePress documentation have their own styling.

**Key Characteristics:**

- Large silver indices and compact explanations at opposite edges of a dark field.
- One continuous view of the hardware across chapters 01–05.
- Paired descriptions with schematic illustrations and a working screen preview.

## Colors

The page, monitor and sample displays share a monochrome palette.

### Primary

- **Silver** (#d6d6d6) carries the chapter title and index. **Contour** (#cacaca) traces the parts through every stage of assembly.
- **Active** (white) marks focused links, hover feedback and the selected example.

### Neutral

- **Paper** (#0d0d0d) fills the stage, model faces and display. **Comparison** (#080808) and **Footer** (#050505) darken successive sections.
- **Text** (#dedede) carries the main copy and display drawing. **Graph guide** (#9c9c9c) marks reference lines inside the display. **Annotation** (#aaa) supports sample values and captions.
- **Rule** (#393939) separates comparisons.

**The Contour Rule.** Match the faces to the page so that only the edges describe the hardware, even after assembly.

## Typography

Archivo Regular supplies Latin display type and numerals. The VitePress base stack starts with Inter for prose and supplies the Cyrillic fallback. The hierarchy scales with the width of the page container.

### Hierarchy

- **Display and index** share a tight line box. Keep the smaller two-line qualifier beside the title and align the index to the far right.
- **Headline** introduces the guide in sentence case. Balance its lines within one column.
- **Title and label** distinguish the two sides of a comparison and group links in the opening directory. Both use uppercase.
- **Body** opens up to 1.48 line height in comparison rows and 1.55 in guide paragraphs. Use tabular numerals for sensor lists.

## Layout

Use the full page width. On desktop, inset chapter copy by 4cqw and leave 9cqw between two equal columns. The opening directory pairs a short overview with the installation link and secondary navigation. Use a 1.1 to 1 column ratio on wide screens. Guide articles use two columns with 9cqw between rows and 10cqw between columns.

Pin the stage only when it fits in the viewport. Center the model at 44% of the stage height on desktop. Reserve the central half of the width for the moving device and wrap side captions within 20cqw each. At 1100px and below, center the model at 43% and equalize the directory columns.

At 760px and below, stack the descriptions, place the illustrations and preview controls below the model and replace the five sample channels with a count. Use 5cqw copy insets. Compact the stage for phones up to 829px tall. At 550px tall and below, keep the chapter text visible through transitions.

## Elevation & Depth

**The Single Stage Rule.** Keep one transparent Three.js canvas anchored through the first five chapters. Use perspective, occlusion and the spacing between layers to convey depth. Keep the surrounding page flat, without shadows, glow or background lettering.

## Shapes

Use straight rules and thin icon strokes. Separate comparison rows with a single hairline. Let the monitor silhouette and screen supply the curves.

## Components

### Assembly

One damped scroll timeline starts with a close view of the assembled monitor. The camera pulls back, the layers spread horizontally, turn through 360 degrees and pause, then the rear panel, housing, carrier, seal and display settle into place in sequence. The assembled device retains its outlines and shows a monochrome 720 × 720 drawing on the LCD. Local storage, display customization, MQTT and USB installation each have a defined view. Chapter 06 returns to ordinary page flow. Reduced motion shows the assembled device with discrete changes of view. Show a single short hairline with a moving segment until the first rendered frame. Only fall back to the grayscale contour if the model or WebGL is unavailable. During the orbit, technical leaders extend from the moving geometry to six facts from HARDWARE.md. Keep labels fixed on the page grid and show one at a time on phones. Only the complete assembly rotates. Each separated layer drifts slightly sideways and vertically while preserving its original orientation relative to the body. The active layer grows up to 8.5% in sync with the leader and settles back before it seats. Motion is a function of scroll position only. The hardware list below the comparison also makes these facts available without animation.

### Chapter heading and directory

Place the language switch opposite the product name. Set the installation link in the same type as the overview heading, with a thin rule and a single arrow beside the label. Group the comparison, documentation and release links below it as plain text links. Keyboard focus adds a 2px white outline with a 4px offset.

### Chapter previews and comparison rows

In chapters 02 and 05, use line icons and short captions for local storage and USB installation. In chapter 03, let readers switch among three clock faces and adjust the illustrated screen brightness. Keep those controls local to the preview. In chapter 06, give the linked topic 22% of the grid and split the remaining space equally between firmware descriptions. At phone widths, repeat the firmware name above each description.

### Guide navigation and examples

Underline the current guide. Use plain text buttons with a 2px bottom line for the pressed example. The selection changes a display drawing, readings or a command in place. The home guide shares the same screen drawing as the model. Confirm a successful copy in the button and show manual selection instructions in the caption if copying fails.

## Do's and Don'ts

### Do:

- **Do** keep headings, explanations and links in the document so they remain available without WebGL.
- **Do** keep stock and Local Air descriptions in the same reading order in both languages.
- **Do** preserve the 2px focus outline and its 4px offset.

### Don't:

- **Don't** add manual rotation, scroll snapping or automatic camera loops.
- **Don't** shade the model or place lettering or a halo behind it.
- **Don't** imply that the preview controls change a connected device.
