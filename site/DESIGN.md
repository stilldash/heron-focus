# heron.stilldash.com design

**Idea.** The product shows itself. At the top, centred: the icon, the name, one line and the
download button for the visitor's OS. Right under it is the real demo video. Below that, each
heading sits in a left column (about 36%) with its text beside it. Under 760px everything is
one column.

**Colour.** The background is `#f4f5f5` in light mode and `#0f1011` in dark. The only accent is
steel blue: `#3f6a8a` in light mode, `#8fb4d3` in dark. There are no cards, glows, shadows or
gradients. The demo video and screenshots follow the colour scheme.

**Type.** Alegreya Sans 400 and 700, self-hosted Latin subsets in `public/fonts`.

**Images.**
- `img/og.png` and `../docs/img/social-preview.png` are plain renders of the icon, name and
  line, made with headless Chrome.
- The `shot-*.webp` images and the `demo-*.mp4` videos come from the app's real UI, rendered
  with mock data.

**Download.** `public/app.js` picks the visitor's OS and the latest release. Keep the ids
`dl-primary`, `dl-label`, `dl-meta`, `dl-others` and `dl-note`.
