# heron.stilldash.com design

**Idea.** Focus is still water. The page is a suminagashi basin: stir it and the ink swirls,
leave it alone and it settles into rings.

**Layout.** On the first screen a still column on the left (about 36%) holds the icon, the
name, one line, the download button and the other-OS links. The rest is the live ink basin,
edge to edge. Further down, each heading sits in that column with its text beside it. Below
760px the basin becomes a band under the column and the download button stays above the fold.

**Colour.** Water is `#f4f5f5` in light mode and `#0f1011` in dark. Ink is indigo `#3f6a8a`
and carbon `#22384a`; in dark mode it is pale, `#8fb4d3` and `#c2ccd4`. The accent is the
indigo. There are no cards, glows, shadows or gradients: depth comes only from ink.

**Type.** Alegreya Sans 400 and 700, self-hosted Latin subsets in `public/fonts`.

**Motion.** The basin is the only motion on the page. It is a small WebGL2 fluid in
`public/ink.js`. A drop pushes the ink already on the water outward, using an exact
area-preserving map. The pointer drags currents, ambient drops fall every 6 to 10 seconds,
and the simulation pauses offscreen.

**Fallbacks.**
- Reduced motion shows one still frame.
- Without WebGL or JS, the `img/basin-still-*.webp` image is shown and the caption is hidden.

**Images.** `img/og.png`, `img/basin-still-*.webp` and `../docs/img/social-preview.png` are
renders of `ink.js` with a fixed seed (headless Chrome). The `shot-*.webp` images and the
`demo-*.mp4` videos come from the app's real UI, rendered with mock data.

**Download.** `public/app.js` picks the visitor's OS and the latest release. Keep the ids
`dl-primary`, `dl-label`, `dl-meta`, `dl-others` and `dl-note`.
