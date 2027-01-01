# PptxGenJS-compatible API (ADR-0037), M1 demos — manual check in Microsoft 365 PowerPoint

ADR-0037 acceptance criterion 9: "PowerPoint opens the milestone outputs without repair".
This bundle covers part of it. ADR-0037 § "Conformance" (PowerPoint) asks for the demo outputs
of **blank and loaded** decks: no repair prompt, PNG export, save and reopen (the ADR-0028
procedure). Only blank-deck outputs are here. Loaded-deck outputs come with the existing-deck
tests (criterion 7), which do not exist yet, so **this check alone does not close criterion 9**.

Each upstream PptxGenJS 4.0.1 demo module was run twice by
`packages/pptx/test/pptxgenjs/run-demo.mjs`, the script the CI harness uses:

| Module | Ours (`@ooxml-rs/pptx/pptxgenjs`) | Upstream (`pptxgenjs@4.0.1`) |
|---|---|---|
| `demo_text` (6 slides) | `demo_text.ours.pptx` | `demo_text.upstream.pptx` |
| `demo_shape` (2 slides) | `demo_shape.ours.pptx` | `demo_shape.upstream.pptx` |
| `demo_image` (5 slides) | `demo_image.ours.pptx` | `demo_image.upstream.pptx` |

The semantic harness already finds the 10 M1 slides equal (text 01–03, 05, 06; image 01–05).
This check is for what it cannot see: repair prompts, rendering, and editing behaviour.
Slides text 04 and shape 01–02 are not M1: ours refused some of their options (listed in B4,
C1 and C2), so those objects are missing in ours by design. Check those slides for "no repair"
and for the objects that are present in ours only.

Open each pair side by side (or switch windows on the same slide). "Same" means no difference you
can see at 100 % zoom; note any difference with the slide number and the object.

Known differences that are expected and not failures: upstream writes a notes page for every slide
(ours only for slides with notes), upstream's slides use a layout named `DEFAULT` and ours the
template's `Blank` layout (the Layout menu shows different names), and section ids differ.
`demo_image` slide 2 prints the image paths as text; they are absolute paths on the machine that
built the bundle (upstream's demo writes them so), in both files.

## A. Every file (6 files)

- [ ] A1. Each of the 6 files opens with no repair dialog ("PowerPoint found a problem with
  content…") and no "protected view" error other than the usual download warning.
- [ ] A2. Sections: the Slide pane shows one section (`Text`, `Shapes` or `Images`) holding all
  the module's slides, the same in ours and upstream.
- [ ] A3. Save ours with Ctrl+S (keep the format), close and reopen: still no repair dialog.
- [ ] A4. Export each of the 6 files to PNG (File > Export > Change File Type > PNG, "All
  Slides", or the ADR-0028 VM script): the export finishes, with one PNG per slide (6, 2 and 5).

## B. `demo_text` (M1: slides 1, 2, 3, 5, 6)

- [ ] B1. Slide 1 (alignment, %, transparency): black background, grey default text. The blue box
  reads "Transparency 50%" half transparent; green box top/left, red box bottom/right with no
  margin; "^ (50%/50%)" starts at the slide centre; the sub/superscript line and the escaped
  characters `' " & < >` look the same as upstream.
- [ ] B2. Slide 2 (multi-line formatting, line spacing): fonts, sizes, strike, underline and the
  yellow highlight match upstream; "lineSpacing (Exactly) 40pt", "Multiple 1.5" and the bulleted
  "lineSpacing 35pt" boxes have the same line heights as upstream.
- [ ] B3. Slide 3 (bullets): indent levels 0–3, `indent: 10/30`, the custom characters ►, ◑, ◌.
  **Numbered bullets**: the numbers (1. 2., a. b., i. ii., the list starting at 5, and the
  "Line 1–3" list) have the same font, size and colour as upstream, and as their item text.
- [ ] B4. Slide 4 (not M1): opens; the hyperlinks, tab stops and the shadowed text
  "type:outer, offset:10, blur:3" match upstream. Outline and glow text are missing in ours (refused).
- [ ] B5. Slide 5 (text fit): the three Lorem-ipsum boxes look like upstream. Then type a space in
  the `shrink` and the `resize` box, in ours and in upstream: the text shrinks / the box grows the
  same way in both.
- [ ] B6. Slide 6 (scheme colours): TEXT1/TEXT2/BACKGROUND1/2 and ACCENT1–6 fills and text colours
  match upstream. If the theme colours differ, note which.

## C. `demo_shape` (not M1; check what is present)

Counted in the generated decks: ours has 6 of upstream's 13 shapes on slide 1 and 7 of 13 on
slide 2 (the title table aside).

- [ ] C1. Slide 1. Present in ours, compare with upstream: the rectangle rotated 45°, the oval
  rotated 90°, the lines at y = 4.4, 5.2 and 5.6 in (dash, width, arrow head) and the right
  triangle on the right. Missing in ours (refused option in brackets): the unrotated rectangle
  (`line.type`), the unrotated oval (`fill.type`), the custom geometry (`points`), the rounded
  rectangle (`lineSize`), the arc (`angleRange`), the line at y = 4.8 in (`lineHead`) and the
  right triangle on the left (`shapeName`).
- [ ] C2. Slide 2. Present in ours, compare with upstream: RECTANGLE, RECTANGLE (rotate:45),
  LINE size=1, 2 and 3, RIGHT-TRIANGLE and HYPERLINK-SHAPE (Ctrl+click opens the link).
  Missing in ours: OVAL (transparency:50) and OVAL (rotate:90, transparency:75) (`fill.type`),
  CUSTOM (`points`), ROUNDED-RECTANGLE (`line.size`), ARC (`angleRange`) and LINE size=4
  (`line.transparency`).
- [ ] C3. The shapes of slide 1 have no text. Click inside the rectangle rotated 45° in ours and in
  upstream and type "abc": the text appears in the same place (centred, middle) with the same
  font, size and colour in both. Repeat with the right triangle on the right. Undo afterwards.

## D. `demo_image` (M1: slides 1–5)

Most demo images are generated stand-ins of the upstream images' format and pixel size
(ADR-0037 Q6, `upstream/replacements.txt`); both files use the same bytes.

- [ ] D1. Slide 1 (image types): animated GIF (2 frames, animates in slide show), GIF, PNG from
  base64, JPG, PNG and SVG. The SVG (Mastodon logo, bottom right) is **50 % transparent** in both. The
  "Hyperlink Image" opens the GitHub page on Ctrl+click, tooltip "Visit Homepage".
- [ ] D2. Slide 2 (image paths): the four images have the same crop and aspect as upstream.
- [ ] D3. Slide 3 (sizing and rounding): `contain`, `cover` and `crop` show the same part of the
  image as upstream, and `rounding:true` is a circle.
- [ ] D4. Slide 3, **the large grey "Rounding" rectangle** (top right, behind the two square
  images; added with `addShape` and no text). Ours writes an empty text body
  (`<a:bodyPr/><a:lstStyle/><a:p/>`), upstream writes none:
  - it looks the same as upstream (fill, outline, size and position);
  - click its visible grey part in each file and type "abc": the text's horizontal and vertical
    alignment, font, size and colour are the same in ours and upstream. Undo afterwards.

  The three other grey rectangles (`contain`, `cover`, `crop`) have the same empty text body, but
  an image of exactly their size covers each of them, so they cannot be seen or clicked; a click
  selects the image. D4 checks the Rounding rectangle only.
- [ ] D5. Slide 4 (rotation): the three images rotated 45°, 180° and 315° match upstream.
- [ ] D6. Slide 5 (shadows): `type:none` has no shadow; `type:inner` and `type:outer` have the same
  shadow colour, opacity, blur, distance and direction (toward the lower right, 320°) as upstream.
  Format Picture > Effects > Shadow shows the same values in both.
- [ ] D7. Every slide: the slide number at the bottom centre is blue and shows the right number in
  both; the speaker notes read "API Docs: https://gitbrent.github.io/…".

## Report

For each failed item: item id, file (ours or upstream), slide number, and a screenshot of both.
