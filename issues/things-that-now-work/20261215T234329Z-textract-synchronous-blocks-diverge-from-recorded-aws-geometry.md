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
Issue-Commit: b68b44f8776c6c980f73bdfded705ce8f60fdeca

# Textract synchronous Blocks diverge from recorded AWS geometry, confidence and FORMS structure

> _Note: this issue was identified against the code base at commit `b68b44f8776c6c980f73bdfded705ce8f60fdeca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DetectDocumentText

## Description
Two causes, both in the one derivation the synchronous read paths share (`crate::state::blocks` and the raster measurement under it). Both answer HTTP 200 with the modelled shape, so nothing fails loudly: only the BODY diverges.

Cause 1 of 2: DetectDocumentText returns template geometry and a page-wide confidence instead of the measured ones (fixture textract-sync-text-detection-and-document-analysis, step task#1).
  AWS: Smithy: DetectDocumentText -> DetectDocumentTextResponse$Blocks (BlockList of Block); Block$Geometry -> Geometry{BoundingBox, Polygon, RotationAngle}; Block$Confidence targets Percent @range 0..100, documented as "the confidence score that Amazon Textract has in the accuracy of the recognized text and the accuracy of the geometry points around the recognized text". BoundingBox is documented as "the bounding box around the detected page, text, key-value pair, table, table cell, or selection element", whose Left/Top/Width/Height are ratios of the overall document page size; Point is likewise ratios of the overall page size. Recorded behavior for this document shows the consequences the model does not state: (a) the PAGE block's BoundingBox is INSET inside the submitted raster - it bounds the detected sheet, not the whole image, so Left/Top are > 0 and Width/Height are < 1; (b) that PAGE block's Polygon traces the sheet's own four corners starting at the corner the page was read from, which for this recording is not the raster's (0,0) corner; (c) every LINE and WORD block carries its OWN Confidence, measured over the glyphs that block was read from, so sibling blocks on one page differ from each other.
  Emulator: the PAGE block comes back degenerate - BoundingBox Left 0.0 / Top 0.0 / Width 1.0 / Height 1.0, i.e. the whole submitted raster - and its Polygon is just that box's four corners listed from (0.0, 0.0), so the fine-grained polygon restates the coarse box and starts at the wrong corner. LINE/WORD boxes are placed on the character grid rather than on the measured ink, landing a few percent off on every edge, and Confidence is one page-level score repeated across blocks instead of a per-block measurement.
  Why: a client that crops, redacts, highlights or re-orders text from the returned coordinates gets the whole page back for the PAGE block and boxes offset by several percent for every line and word, and a client that thresholds or ranks on Confidence sees one flat value and cannot tell a well-read word from a poorly-read one. Polygon starting at the wrong corner also mis-reports the page's reading orientation.
  Fix: the Blocks geometry/confidence derivation shared by the synchronous read paths - the PAGE region construction and the per-line/per-word region and confidence selection in this service's state module, plus the sheet/ink/glyph measurement in its OCR module that those fall back from.
  Traces: textract-sync-text-detection-and-document-analysis#task#1; the derivation is services/service-com-amazonaws-textract-textract/src/state.rs (`blocks` at line 2795, `layout_page` at 2578, `Region::detected`/`of_box` at 2370-2402, the character-grid fallback `bounding_box` at 2227 and the whole-raster PAGE fallback `ocr::Marks::whole_page()` at 2876-2880) and services/service-com-amazonaws-textract-textract/src/state/ocr.rs.

Cause 2 of 2: AnalyzeDocument returns a different FORMS block set - block types, entity types and relationships - for the same document (fixture textract-sync-text-detection-and-document-analysis, step task#2).
  AWS: Smithy: AnalyzeDocument(Document, FeatureTypes required) -> AnalyzeDocumentResponse$Blocks. Block$BlockType is enum BlockType (KEY_VALUE_SET, PAGE, LINE, WORD, TABLE, CELL, SELECTION_ELEMENT, MERGED_CELL, TITLE, QUERY, QUERY_RESULT, SIGNATURE, TABLE_TITLE, TABLE_FOOTER, LAYOUT_*); Block$EntityTypes is EntityTypes of EntityType (KEY, VALUE, COLUMN_HEADER, ...) and the Block docs say "Use the EntityType field to determine if a KEY_VALUE_SET object is a KEY Block object or a VALUE Block object"; Block$Relationships is a RelationshipList whose Relationship$Type "provides the type of the relationship for all blocks in the IDs array". The recording for this document shows which block types the requested FeatureTypes produce, in which order, each KEY_VALUE_SET's EntityTypes, and how many Relationship entries each such block carries (a KEY block carries both its VALUE link and its CHILD words).
  Emulator: at the same positions it emits a different BlockType and TextType, a different first EntityTypes entry for the KEY_VALUE_SET block, a different Relationship Type, a different NUMBER of Relationship entries (one position present in the recording has no counterpart), and the block list length itself differs so a whole trailing block is absent/extra. The same geometry and confidence divergence as Cause 1 is present on every block here, and the LINE/WORD Text values also differ from the recorded OCR text for this document.
  Why: a FORMS consumer walks KEY_VALUE_SET -> EntityTypes -> Relationships to pair keys with values; with the wrong entity type, a missing relationship entry and a different block population it pairs nothing, or pairs the wrong text, and gets no error to tell it so. Index-based consumers break outright because the block list is a different length.
  Fix: the AnalyzeDocument FORMS/TABLES block construction in this service's state module (the form-block and relationship emission), and the text recognition it reads its words from.
  Traces: textract-sync-text-detection-and-document-analysis#task#2; services/service-com-amazonaws-textract-textract/src/state.rs (`blocks` at 2795, `form_blocks` dispatch at 2841-2842) and services/service-com-amazonaws-textract-textract/src/state/ocr.rs.

Related open issues, none of which carries either of these replay keys and none of which therefore covers these steps: 20261215T024552Z-textract-detectdocumenttext-inline-document-bytes-merges-two-adjacent.md, 20261212T123735Z-textract-detectdocumenttext-document-s3object-source-misreads-the-submitted.md and 20261030T113700Z-textract-detectdocumenttext-positive-control-after-a-rejected-corrupt-image.md all describe OCR TEXT misreads only; the geometry, confidence and FORMS-structure divergences above are additional to them.

## Evidence
Replay summary: trace_set_id simparity-wire-aws-v1, emulator_up true, 73 steps, 61 passed, 12 mismatched, score 83.6%.

Cause 1 - fixture textract-sync-text-detection-and-document-analysis step task#1, operation DetectDocumentText, verdict mismatch, expected_status 200, actual_status 200 (body-only divergence):
  $.Blocks[0] (the PAGE block) Geometry.BoundingBox: Height expected 0.875543475151062, got 1.0; Left expected 0.011839513666927814, got 0.0; Top expected 0.10043054074048996, got 0.0; Width expected 0.8971883058547974, got 1.0.
  $.Blocks[0].Geometry.Polygon[0]: expected X 0.9090278148651124 / Y 0.975973904132843, got X 0.0 / Y 0.0 - and Polygon[1..3] likewise come back as the corners of the full-page box (1.0/0.0, 1.0/1.0, 0.0/1.0) instead of the detected sheet's corners.
  $.Blocks[1].Confidence: expected 99.9255599975586, got 89.87938690185547.
  $.Blocks[1].Geometry.BoundingBox: Height expected 0.1828515976667404, got 0.1733333319425583; Left expected 0.03252305090427399, got 0.035555556416511536; Top expected 0.21599966287612915, got 0.23333333432674408; Width expected 0.27597329020500183, got 0.2733333110809326.
  The same pattern repeats over $.Blocks[2] and $.Blocks[3] (Confidence, BoundingBox and all four Polygon points), including $.Blocks[2].Geometry.RotationAngle and $.Blocks[3].Geometry.RotationAngle.

Cause 2 - same fixture, step task#2, operation AnalyzeDocument, verdict mismatch, expected_status 200, actual_status 200:
  $.Blocks[0] (PAGE) Geometry.BoundingBox: Height expected 0.9818877577781676, got 1.0; Left expected 0.009066186845302582, got 0.0; Top expected 0.011760788038372992, got 0.0; Width expected 0.9776000380516052, got 1.0; Polygon[0] expected X 0.010326294228434564 / Y 0.011760788038372992, got 0.0 / 0.0, with the remaining points again the full-page corners.
  $.Blocks[1].Confidence: expected 94.70218658447266, got 84.52656555175781; $.Blocks[1].Geometry.BoundingBox Height expected 0.1839762181043625, got 0.1733333319425583; Left expected 0.032841674983501434, got 0.03333333507180214; Width expected 0.3802343904972077, got 0.3777777850627899.
  Structural keys in the divergence: $.Blocks[1].Text, $.Blocks[2].Text, $.Blocks[3].Text, $.Blocks[4].Text (recognized text differs), $.Blocks[4].BlockType, $.Blocks[4].TextType, $.Blocks[5].EntityTypes[0], $.Blocks[5].Relationships[0].Type, $.Blocks[5].Relationships[1] (no counterpart emitted), and $.Blocks[6] (whole block absent/extra).

Both clusters report stub_path "" and owned_by [] - neither is blocked by an unimplemented operation nor already owned by an open issue.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
2. Cause 1: replay fixture textract-sync-text-detection-and-document-analysis step task#1 - a DetectDocumentText call carrying the fixture's document. The response is 200 but $.Blocks[0].Geometry.BoundingBox comes back as the whole raster (Left/Top 0.0, Width/Height 1.0) and its Polygon as that box's corners from (0.0, 0.0); every LINE/WORD block's BoundingBox is offset from the recorded one and Confidence is one page-wide value instead of a per-block measurement.
3. Cause 2: replay the same fixture's step task#2 - an AnalyzeDocument call over the same document with FeatureTypes set. The response is 200 but the block list differs in length and in BlockType/TextType/EntityTypes/Relationships at $.Blocks[4] and $.Blocks[5], a trailing $.Blocks[6] has no counterpart, the LINE/WORD Text values differ from the recorded OCR text, and the Cause 1 geometry/confidence divergence is present on every block.
4. Compare each response body against the fixture's recorded response; the HTTP status matches on both steps, so the divergence is body-only and only a body comparison surfaces it.

## Resolution
Cause 2, the recognised TEXT the block list follows from, is FIXED for the class this crate could reproduce: inside a word a line settles as a NUMBER the class of a mark is the word's, so a mark named as one of the bare stems, and a mark standing in a cell of that number whose letterform the face cuts a figure from as well, are read as that figure (`crate::state::ocr::settle_stems`, `glyphs::figure_cut_from`). Before the fix a page drawing `Total Due 1250.00` and `Account Number: 48213` in a sans-serif the recogniser holds no cut of came back as `I2S0.00` and `482I3`. Pinned by `tests/all/figures_inside_a_number.rs` (faces, sizes, kinds of number, both synchronous read paths, with controls for tokens that set letters against figures) and `tests/all/zz_probe_sizes.rs` (the FORMS halves of a labelled number). The `KEY_VALUE_SET` structure itself — the `EntityTypes`, the KEY's VALUE and CHILD relationships, the VALUE's CHILD — already matched the model; the recorded step's structural keys shift because the recogniser reads one WORD fewer from that raster than the recording does.

Cause 1, and the remaining Text divergence of Cause 2, are DECLINED on this report. Every rule Cause 1 states is implemented and pinned over tables of drawn pages (`page_block_extent`, `photographed_page_extent`, `block_outlines`, `sheet_outline_and_line_extent`, `turned_sheet_block_geometry`, `block_geometry`, `one_measurement_on_every_read_path`): the PAGE block reports the sheet its children were detected on, its polygon the sheet's own corners from the corner the page was read from, each LINE/WORD box the extent of its own ink and each block's Confidence the score measured over its own glyphs. What is left between the emulator and the recording is that recording's own detector and recogniser output — a text-box regression a fraction of a pixel to a few pixels from the measured ink of the same raster, a page-detector box inset inside a raster whose own ground fills it, a polygon corner order that differs between the two recorded pages, and a confidence about ten points above a template-match mean — which no rule produces and which this emulator will not write into its derivation. The recorded rasters' remaining misread is letter-against-letter confusion, a different class from the one fixed here and the subject of the open OCR-text issues this report names.
