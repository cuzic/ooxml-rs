# PowerPoint template fixture

`powerpoint-probe.pptx` was created in PowerPoint for Microsoft 365 and saved
using the procedure in `spikes/pptx-template/powerpoint_probe.ps1`.

The source SHA-256 is
`64bd2e8f404e25b82d01bc42aab7759fdccac99e01c9068d238949f0728515bc`.
To adapt it to ADR-0028 §1, insert separate paragraphs for `{{.}}` and
`{{/bullets}}` between the opening marker and the fixed paragraph on slide 2. Each new run
uses `lang="en-US" altLang="ja-JP"`, matching the language pair that
PowerPoint writes for Latin tag text in a Japanese authoring environment.
Add a `タイトル: 20字以内の見出し` directive to slide 2's notes for its Japanese
title tag. Slide 1 already has a matching `title` tag and directive.
The existing PowerPoint runs, proofing attributes and notes slide-number fields
are unchanged.

The creator and last-modified-by properties in `docProps/core.xml` were set
to `ooxml-rs`.
