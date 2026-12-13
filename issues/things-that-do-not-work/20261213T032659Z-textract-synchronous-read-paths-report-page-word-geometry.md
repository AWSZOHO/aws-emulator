Issue-Source: trace-sweep-divergence
Issue-Trace: textract-sync-text-detection-and-document-analysis
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: textract-sync-text-detection-and-document-analysis
Issue-Shape-Id: com.amazonaws.textract#Textract
Issue-Key: textract|DetectDocumentText|2xx->2xx|$.Blocks[*].Confidence
Issue-Key: textract|DetectDocumentText|2xx->2xx|$.Blocks[*].Geometry.BoundingBox.Height
Issue-Key: textract|DetectDocumentText|2xx->2xx|$.Blocks[*].Geometry.BoundingBox.Left
Issue-Key: textract|DetectDocumentText|2xx->2xx|$.Blocks[*].Geometry.BoundingBox.Top
Issue-Key: textract|DetectDocumentText|2xx->2xx|$.Blocks[*].Geometry.BoundingBox.Width
Issue-Key: textract|DetectDocumentText|2xx->2xx|$.Blocks[*].Geometry.Polygon[*].X
Issue-Key: textract|DetectDocumentText|2xx->2xx|$.Blocks[*].Geometry.Polygon[*].Y
Issue-Key: textract|DetectDocumentText|2xx->2xx|$.Blocks[*].Geometry.RotationAngle
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*]
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].BlockType
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].Confidence
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].EntityTypes[*]
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].Geometry.BoundingBox.Height
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].Geometry.BoundingBox.Left
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].Geometry.BoundingBox.Top
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].Geometry.BoundingBox.Width
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].Geometry.Polygon[*].X
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].Geometry.Polygon[*].Y
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].Geometry.RotationAngle
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].Relationships[*]
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].Relationships[*].Type
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].Text
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].TextType
Issue-Finder-Service: com.amazonaws.textract#Textract
Issue-Trace-Services: com.amazonaws.textract#Textract
Issue-Commit: 7dd5e644c7fa9f3b3d27e08624a1bce023e6282c

# Textract synchronous read paths report page/word Geometry, Confidence and block structure that do not match the submitted document

> _Note: this issue was identified against the code base at commit `7dd5e644c7fa9f3b3d27e08624a1bce023e6282c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DetectDocumentText

## Description
This issue carries TWO root causes, both on the synchronous read paths of Textract and both grounded in recorded wire steps of fixture `textract-sync-text-detection-and-document-analysis`. Both answer HTTP 200 with a structurally valid body; what diverges is the CONTENT of the `Blocks` list. Numbers quoted below are this recording's examples, not requirements — the requirement is the rule each one illustrates.

Cause 1 of 2: DetectDocumentText — the PAGE block's Geometry is the whole raster instead of the detected page, the polygon corners are listed from the raster origin instead of the corner the text was read from, the LINE/WORD boxes and Confidences come from a synthetic layout instead of the measured ink, and the WORD blocks' Geometry.RotationAngle disagrees with the turn the characters were read at. Fixture `textract-sync-text-detection-and-document-analysis`, step `task#1`.

AWS: Smithy (services/service-com-amazonaws-textract-textract/smithy-model/com-amazonaws-textract-textract.json). DetectDocumentText input {Document required}; output {DocumentMetadata, Blocks: BlockList, DetectDocumentTextModelVersion}; errors AccessDeniedException, BadDocumentException, DocumentTooLargeException, InternalServerError, InvalidParameterException, InvalidS3ObjectException, ProvisionedThroughputExceededException, ThrottlingException, UnsupportedDocumentException. `Geometry$BoundingBox` is "an axis-aligned coarse representation of the location of the recognized item on the document page"; `BoundingBox$Left`/`Top`/`Width`/`Height` are documented as ratios of the overall page, with the upper-left of the image as origin (0,0). `Geometry$Polygon` is "within the bounding box, a fine-grained polygon around the recognized item" (a list of `Point{X,Y}` ratios). `Geometry$RotationAngle` "provides a numerical value corresponding to the rotation of the WORD block. Possible values are 0, 90, 180, and 270." `Block$Confidence` is "the confidence score that Amazon Textract has in the accuracy of the recognized text and the accuracy of the geometry points around the recognized text" (`Percent`, @range 0..100). The requirement is general: every block's BoundingBox/Polygon describe WHERE on the submitted page that block's item actually sits, so for a page whose sheet does not fill the raster the PAGE block's box is a strict sub-rectangle of the raster and its polygon traces that sheet's four corners, and each LINE/WORD box encloses that line's or word's own ink. The recording shows exactly that: PAGE BoundingBox Left 0.0118, Top 0.1004, Width 0.8972, Height 0.8755 with polygon corners (0.9090,0.9760), (0.0118,0.9760), (0.0118,0.1004), (0.9090,0.1004) — a sheet inset in the raster, traced from the corner the text was read from — and per-word Confidences that differ word to word (e.g. 99.93 for one word).

Emulator: HTTP 200, same status as the recording, but the PAGE block reports BoundingBox {Left 0.0, Top 0.0, Width 1.0, Height 1.0} and polygon (0.0,0.0), (1.0,0.0), (1.0,1.0), (0.0,1.0) — the full raster, cornered from the origin — so the sheet is never located and the polygon ordering does not reflect the turn the page was read at. The LINE/WORD blocks come back on the synthetic character grid instead (e.g. a word at Left 0.0356, Top 0.2333, Width 0.2733, Height 0.1733 where the recording measured Left 0.0325, Top 0.2160, Width 0.2760, Height 0.1829) with a flat-looking Confidence (89.88 where the recording has 99.93), and the WORD blocks' Geometry.RotationAngle disagrees with the recorded angle. Notably the WORD/LINE `Text` in this step matches, so the reading of the characters is right and only their measurement is wrong.

Why: a client that uses Textract geometry to crop, highlight or redact a region — the normal use of BoundingBox/Polygon — crops the wrong pixels: a PAGE box of the whole raster makes every child coordinate relative to the wrong frame, and a word box from a fixed grid drifts from the ink by percent-of-page amounts. A client that gates on Confidence sees a score that is not a measurement of what was read, and one that de-rotates using Geometry.RotationAngle leaves the crop turned.

Fix: the shared block derivation in the textract service crate's state (`crate::state::blocks` and the page/word region measurement it draws on — the PAGE geometry taken from the measured sheet rather than the raster, the clockwise polygon ordering from the read corner, the per-word measured box and confidence, and the WORD RotationAngle), not the DetectDocumentText handler, whose validation, metadata and model-version fields agree with the recording.

Traces: textract-sync-text-detection-and-document-analysis#task#1.

Cause 2 of 2: AnalyzeDocument — the same geometry/confidence divergence, PLUS a `Blocks` list whose composition differs from the recording: WORD `Text`, a block's `BlockType` and `TextType`, a KEY_VALUE_SET block's `EntityTypes[0]`, its `Relationships` entries (type and membership) and the blocks from index 6 onward all diverge. Fixture `textract-sync-text-detection-and-document-analysis`, step `task#2`.

AWS: Smithy, same model file. AnalyzeDocument input {Document required, FeatureTypes required, HumanLoopConfig, QueriesConfig, AdaptersConfig}; output {DocumentMetadata, Blocks: BlockList, HumanLoopActivationOutput, AnalyzeDocumentModelVersion}. `Block$BlockType` is documented as returning PAGE, KEY_VALUE_SET, WORD, LINE, TABLE, CELL and SELECTION_ELEMENT for analysis operations; `Block$EntityTypes` returns KEY/VALUE for FORMS analysis and the COLUMN_HEADER/TABLE_* family for TABLES; `Block$Relationships` is "a list of relationship objects that describe how blocks are related to each other" (a LINE carries CHILD to its WORDs, a KEY carries VALUE to its value block); `Block$Text` is "the word or line of text that's recognized by Amazon Textract". The requirement is general and independent of this one page: for a given document and FeatureTypes, the response's block set — the types present, each block's text, its EntityTypes and the relationships linking them — describes the structure actually present on the page, and the geometry rules of Cause 1 apply to every one of those blocks.

Emulator: HTTP 200 (as recorded) but the derived block list diverges from the recorded one in text ($.Blocks[1].Text, $.Blocks[2].Text, $.Blocks[3].Text), in classification ($.Blocks[4].BlockType, $.Blocks[4].TextType), in form entity tagging ($.Blocks[5].EntityTypes[0]), in linkage ($.Blocks[5].Relationships[0].Type and a Relationships entry the recording does not have at that position) and in the tail of the list from $.Blocks[6] on; every block also carries the Cause 1 geometry defects (PAGE box 0,0,1,1 with origin-ordered polygon; word boxes/confidences off the synthetic grid, e.g. 84.53 where the recording measured 94.70).

Why: a client that walks KEY_VALUE_SET blocks through their VALUE relationship, or counts CELL/SELECTION_ELEMENT blocks, reads a different form from the one the page states — fields linked to the wrong value, or a value block that is tagged with the wrong entity type — and nothing in the 200 response signals it. Combined with the wrong geometry, a form-extraction client cannot locate or verify the field it extracted.

Fix: the shared block derivation and its FORMS/TABLES structure in the textract crate's state (the KEY_VALUE_SET/relationship construction and the per-word reading feeding it), plus the same geometry measurement named in Cause 1; the AnalyzeDocument handler's input validation, metadata and model-version fields are not implicated. Two open issues already describe text misreads on other Textract read paths (20261209T084306Z-textract-ocr-still-reports-characters-that-were-never.md and 20261207T090000Z-textract-analyzedocument-forms-value-reads-a-crossbarred-stem-as-a-bare-stem.md); neither owns this fixture step and neither covers the geometry, confidence, block-type, entity-type or relationship divergences reported here.

Traces: textract-sync-text-detection-and-document-analysis#task#2.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator up; /__admin/health 200). 2 divergence clusters, both textract, both verdict=mismatch, neither blocked by a stub and neither owned by an open issue.

[mismatch] fixture textract-sync-text-detection-and-document-analysis, step task#1, DetectDocumentText, expected HTTP 200, actual HTTP 200:
  $.Blocks[0].Geometry.BoundingBox.Height: expected 0.875543475151062, got 1.0
  $.Blocks[0].Geometry.BoundingBox.Left:   expected 0.011839513666927814, got 0.0
  $.Blocks[0].Geometry.BoundingBox.Top:    expected 0.10043054074048996, got 0.0
  $.Blocks[0].Geometry.BoundingBox.Width:  expected 0.8971883058547974, got 1.0
  $.Blocks[0].Geometry.Polygon[0].X/Y: expected 0.9090278148651124 / 0.975973904132843, got 0.0 / 0.0
  $.Blocks[0].Geometry.Polygon[1].X/Y: expected 0.011839591898024082 / 0.9759740233421326, got 1.0 / 0.0
  $.Blocks[0].Geometry.Polygon[2].X/Y: expected 0.011839513666927814 / 0.10043059289455414, got 1.0 / 1.0
  $.Blocks[0].Geometry.Polygon[3].X/Y: expected 0.9090277552604676 / 0.10043054074048996, got 0.0 / 1.0
  $.Blocks[1].Confidence: expected 99.9255599975586, got 89.87938690185547
  $.Blocks[1].Geometry.BoundingBox.{Height,Left,Top,Width}: expected 0.1828515976667404 / 0.03252305090427399 / 0.21599966287612915 / 0.27597329020500183, got 0.1733333319425583 / 0.035555556416511536 / 0.23333333432674408 / 0.2733333110809326
  $.Blocks[1].Geometry.Polygon[*]: diverges the same way (expected corners traced from the read corner, got origin-ordered grid corners)
  further keys in the cluster: $.Blocks[2].Confidence, $.Blocks[2].Geometry.*, $.Blocks[2].Geometry.RotationAngle, $.Blocks[3].Confidence, $.Blocks[3].Geometry.*, $.Blocks[3].Geometry.RotationAngle
  No `Text` key diverges in this step: the characters read are correct, their measurement is not.

[mismatch] fixture textract-sync-text-detection-and-document-analysis, step task#2, AnalyzeDocument, expected HTTP 200, actual HTTP 200:
  $.Blocks[0].Geometry.BoundingBox.{Height,Left,Top,Width}: expected 0.9818877577781676 / 0.009066186845302582 / 0.011760788038372992 / 0.9776000380516052, got 1.0 / 0.0 / 0.0 / 1.0
  $.Blocks[0].Geometry.Polygon[0..3]: expected (0.0103,0.0118), (0.9867,0.0134), (0.9859,0.9936), (0.0091,0.9934); got (0.0,0.0), (1.0,0.0), (1.0,1.0), (0.0,1.0)
  $.Blocks[1].Confidence: expected 94.70218658447266, got 84.52656555175781
  $.Blocks[1].Geometry.BoundingBox.{Height,Left,Top,Width}: expected 0.1839762181043625 / 0.032841674983501434 / 0.2324480265378952 / 0.3802343904972077, got 0.1733333319425583 / 0.03333333507180214 / 0.23333333432674408 / 0.3777777850627899
  additional diverging keys in the cluster: $.Blocks[1].Text, $.Blocks[2].Text, $.Blocks[3].Text, $.Blocks[4].BlockType, $.Blocks[4].TextType, $.Blocks[4].Confidence, $.Blocks[4].Geometry.*, $.Blocks[4].Geometry.RotationAngle, $.Blocks[5].EntityTypes[0], $.Blocks[5].Relationships[0].Type, $.Blocks[5].Relationships[1], $.Blocks[6] (and the blocks after it)

No HTTP status, error code or error message is involved in either cause — both are 200 responses whose payload content diverges. Per-run values (request ids, timestamps) are not part of either finding.

## Steps to Reproduce
1. Clone this branch and build/boot the emulator from the checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus) and look at fixture `textract-sync-text-detection-and-document-analysis`.
3. Step `task#1` calls DetectDocumentText on the fixture's document. Compare the response's `Blocks`: the PAGE block (Blocks[0]) comes back with BoundingBox {Left 0.0, Top 0.0, Width 1.0, Height 1.0} and a polygon ordered from the raster origin, where the recording has the sheet inset in the raster and its polygon traced from the corner the text was read from; the LINE/WORD blocks come back with grid-derived boxes, a uniform-looking Confidence and a Geometry.RotationAngle that disagrees with the recorded turn, while their Text matches.
4. Step `task#2` calls AnalyzeDocument on the same document with the fixture's FeatureTypes. Compare `Blocks`: the same PAGE/word geometry and Confidence divergence, plus diverging WORD Text, a diverging BlockType/TextType at index 4, a diverging EntityTypes[0] and Relationships at index 5, and a different tail of the block list from index 6 on.
5. After a fix, re-replay both steps (textract-sync-text-detection-and-document-analysis#task#1 and #task#2) and also re-run the crate's own suites (`cargo test -p service-com-amazonaws-textract-textract`), since the shared derivation in `src/state.rs` feeds the asynchronous read paths (GetDocumentTextDetection / GetDocumentAnalysis) and AnalyzeExpense as well, and all of them must keep agreeing.
