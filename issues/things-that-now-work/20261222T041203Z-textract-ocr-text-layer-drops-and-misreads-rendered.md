Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: textract.detect-document-text-line-and-word-geometry-follows-render-layout textract.analyze-document-truncated-png-rejected
Issue-Shape-Id: com.amazonaws.textract#Textract
Issue-Key: textract.detect-document-text-line-and-word-geometry-follows-render-layout|run#7|AssertionError|assert all(len(v) == 1 for v in found.values()), (
Issue-Key: textract.analyze-document-truncated-png-rejected|run#9|AssertionError|assert set(_WORDS) <= words, f"WORD blocks {sorted(words)!r} miss some of {list(_WORDS)!r}"
Issue-Finder-Service: com.amazonaws.textract#Textract
Issue-Trace-Services: com.amazonaws.textract#Textract
Issue-Commit: 2733d2ac349ef48bed6d940323a6c1ad1b792b84

# Textract OCR text layer drops and misreads rendered words across AnalyzeDocument (FORMS/TABLES), DetectDocumentText and GetDocumentTextDetection

> _Resolved for causes 1 and 2 only._ The recogniser's template bank held four families and
> every one of them was a grotesque or a pixel face, so a page set in a SERIF face — which is
> what most printed documents are set in — was read as the grotesque letter each of its letters
> stands nearest: a serif `G` as an `O` (the recorded `LEDOER`), a serif `C` as a `G`. The serif
> outline face is now the bank's fifth family
> (`services/service-com-amazonaws-textract-textract/src/state/ocr/glyphs.rs`), and the two
> checks whose keys this file still carries pass.
>
> Causes 3 and 4 of the original report — the `TABLES` cell token and the marker on page 2 of a
> three-page PDF — are NOT resolved and were split out, with their own keys, to
> `issues/things-that-do-not-work/20261222T041203Z-textract-tables-cell-token-and-async-pdf-page-marker-misread.md`.

> _Note: this issue was identified against the code base at commit `2733d2ac349ef48bed6d940323a6c1ad1b792b84`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AnalyzeDocument

## Description
Four net-new root causes in the textract document-reading path, all on 200 responses. The structural envelope (block types, parentage, paging, Page numbers) is right; the recognized CONTENT is not. Related open issues do NOT cover these checks (the replay reports no owner for any of them): 20261220T225747Z-textract-analyzedocument-misrecognizes-printed-glyphs-and-drops-punctuation.md and 20261215T024552Z-textract-detectdocumenttext-inline-document-bytes-merges-two-adjacent.md and 20261030T113700Z-textract-detectdocumenttext-positive-control-after-a-rejected-corrupt-image.md are wire-corpus steps on a single rendered label line; 20261220T050546Z-textract-document-insights-and-analyzedocument-diverge-deleted-blueprint.md is the blueprint/insights refusal path.

Cause 1 of 4: DetectDocumentText drops rendered words from the page entirely.
AWS: Smithy: DetectDocumentText(Document required) -> Blocks: BlockList; Block$Text is 'The word or line of text that's recognized by Amazon Textract', a WORD being 'one or more ISO basic Latin script characters that aren't separated by spaces', a LINE 'a string of space-delimited, contiguous words'. The model fixes no values, so recorded behavior only: every word printed on the page appears as exactly one WORD block whose Text is that word's characters, and as a CHILD of the LINE block covering the rendered line. The words are values of the request (the rendered document); the requirement is that each rendered word is read exactly once.
Emulator: for a page printing five lines of three large words each, whole words are absent from the Blocks list. Replay reports the line rendered as 'COPPER MEADOW SIGNAL' read back as {'COPPER': 0, 'MEADOW': 1, 'SIGNAL': 0} WORD blocks — two of three rendered words produce no WORD block at all, while the LINE/WORD scaffolding for the rest is returned normally with HTTP 200 and no warning or confidence signal.
Why: a client uses DetectDocumentText as the page's text layer. Silently omitting words on a 200 response is data loss with no signal: search/extraction over the returned blocks cannot find text that is on the page, and geometry consumers see a page whose LINEs do not cover their own content.
Fix: the glyph/word recognition the DetectDocumentText handler runs over the rendered page before it assembles PAGE/LINE/WORD blocks (the shared OCR text layer), specifically its word segmentation — not the block assembler, whose structure is already correct.
Traces: textract.detect-document-text-line-and-word-geometry-follows-render-layout.

Cause 2 of 4: AnalyzeDocument(FORMS) substitutes glyphs inside a recognized word.
AWS: Smithy: AnalyzeDocument(Document, FeatureTypes required) -> Blocks; Block$Text as above. Recorded behavior only for the values: the WORD blocks spell the characters drawn on the page, character for character, so a page printing 'QUARTERLY' and 'LEDGER' on their own lines yields WORD blocks with exactly those strings. The printed strings are values of the request's rendered document; the requirement is exact reproduction.
Emulator: the WORD block set comes back as ['LEDOER', 'QUARTERLY'] for a page drawing QUARTERLY and LEDGER: the 'G' of LEDGER is recognized as 'O' (HTTP 200, DocumentMetadata {Pages: 1} correct, neighbouring word correct). This is per-glyph substitution, not a wholesale failure.
Why: consumers key on printed labels and field text; one substituted letter on a 200 response is silent corruption — key/value matching, regex extraction and any persisted OCR layer store text the page does not draw, with no error or confidence drop marking it.
Fix: the shared glyph-recognition step behind the AnalyzeDocument handler's block assembly (same text layer as cause 1), its per-character classification.
Traces: textract.analyze-document-truncated-png-rejected.

Cause 3 of 4: AnalyzeDocument(TABLES) CELL blocks do not carry the token rendered at their (RowIndex, ColumnIndex).
AWS: Smithy: Block$RowIndex 'The row in which a table cell is located. The first row position is 1', Block$ColumnIndex 'The column in which a table cell appears. The first column position is 1', both returned only by the analysis operations; CELL blocks are CHILD of a TABLE block and hold their text through CHILD WORD blocks (Block$Relationships: 'a LINE block object contains a CHILD relationship type with the WORD blocks that make it up'). Recorded behavior only for the values: for a ruled grid with one printed token per cell, the token rendered at row r, column c is reachable as a CHILD WORD of the CELL whose RowIndex is r and ColumnIndex is c, and of no other cell.
Emulator: tokens rendered in the grid are reachable from no CELL at all. Replay: token 'BRICK' rendered at (RowIndex 1, ColumnIndex 2) 'was read in cells []' — the TABLE and CELL blocks are returned (no orphan-cell assertion fired) but the cell's CHILD WORD text does not include the rendered token, on HTTP 200.
Why: TABLES exists so a client can rebuild the table by (RowIndex, ColumnIndex). A cell grid whose cells do not carry their own rendered token yields an empty or wrongly-populated table with no error, so downstream extraction silently reconstructs a table the document does not contain.
Fix: the TABLES feature path of the AnalyzeDocument handler — the assignment of recognized WORD blocks to CELL blocks and the CELL CHILD relationships it emits (and, where the word was never recognized, the shared text layer of cause 1).
Traces: textract.analyze-document-tables-cell-grid-maps-rendered-tokens.

Cause 4 of 4: GetDocumentTextDetection on a multi-page PDF omits an entire page's distinctive text.
AWS: Smithy: GetDocumentTextDetection(JobId required, MaxResults, NextToken) -> JobStatus, Blocks, NextToken, DocumentMetadata; Block$Page 'The page on which a block was detected ... Page values greater than 1 are only returned for multipage documents that are in PDF or TIFF format'. Recorded behavior only for the values: the union of all paged responses of a SUCCEEDED job covers every page of the PDF, and a word printed only on page n appears in a WORD or LINE block whose Page is n.
Emulator: the job reaches SUCCEEDED with DocumentMetadata.Pages 3 and pages correctly over MaxResults=50 (PAGE blocks on pages [1,2,3]), but the marker word printed only on page 2 is in no returned block: replay reports marker 'QUARTZ' rendered on page 2 'was read on pages []'. The structural assertions before it all passed, so the defect is the recognized text of that page's content, not the paging.
Why: a client paging an async text-detection job treats the union of responses as the whole document. Text missing for a page it reports as present and SUCCEEDED means per-page extraction silently returns nothing for content that is there, with no Warnings entry or non-SUCCEEDED status to detect it.
Fix: the async text-detection job's page rendering/recognition stage behind GetDocumentTextDetection (the same OCR text layer as cause 1, applied per PDF page) — not the pagination or the job state machine.
Traces: textract.get-document-text-detection-pages-three-page-pdf-by-max-results.

## Evidence
Behavioral replay of simparity-behavioral-aws-v1 against the emulator: 61/78 passed; textract 55/64 (86%), 9 failed, of which 5 are OWNED by open issues and these 4 are unowned.

[mismatch] textract.detect-document-text-line-and-word-geometry-follows-render-layout
  AssertionError: rendered words ['COPPER', 'MEADOW', 'SIGNAL'] were read {'COPPER': 0, 'MEADOW': 1, 'SIGNAL': 0} times
  Expected: one WORD block per rendered word. Actual: two of the three rendered words produce no WORD block (HTTP 200).

[mismatch] textract.analyze-document-truncated-png-rejected
  AssertionError: WORD blocks ['LEDOER', 'QUARTERLY'] miss some of ['QUARTERLY', 'LEDGER']
  Expected: WORD Text 'LEDGER' for the line printing LEDGER. Actual: 'LEDOER' (G read as O), HTTP 200, DocumentMetadata {'Pages': 1} correct. 'QUARTERLY' and 'LEDGER' are the page's own content (request values); the requirement is exact reproduction of whatever is drawn.

[mismatch] textract.analyze-document-tables-cell-grid-maps-rendered-tokens
  AssertionError: token 'BRICK' rendered at (1, 2) was read in cells []
  Expected: the token rendered at row 1, column 2 reachable as a CHILD WORD of the CELL with RowIndex 1 / ColumnIndex 2 and no other. Actual: reachable from no CELL. TABLE/CELL blocks themselves returned, no orphan cells. (1,2) and 'BRICK' are this render's values filling the general rule.

[mismatch] textract.get-document-text-detection-pages-three-page-pdf-by-max-results
  AssertionError: marker 'QUARTZ' rendered on page 2 was read on pages []
  Expected: a word printed only on page n appears in a WORD/LINE block with Page == n. Actual: absent from the union of all paged responses, while JobStatus SUCCEEDED, DocumentMetadata.Pages == 3, PAGE blocks [1, 2, 3] and MaxResults=50 paging all behaved.

Smithy consulted (services/service-com-amazonaws-textract-textract): AnalyzeDocument (Document + FeatureTypes required; output DocumentMetadata/Blocks/AnalyzeDocumentModelVersion), DetectDocumentText (Document required; output DocumentMetadata/Blocks/DetectDocumentTextModelVersion), GetDocumentTextDetection (JobId required, MaxResults range min 1, NextToken; output JobStatus/Blocks/NextToken/Warnings), and shape Block (Text, BlockType WORD/LINE/TABLE/CELL, RowIndex/ColumnIndex 'first position is 1', Page, Relationships CHILD).

## Steps to Reproduce
Cause 1: render a PNG with five printed lines of three large words each at differing indents; call DetectDocumentText with Document.Bytes; collect WORD blocks by normalized text — words from the rendered lines are missing (each rendered word must appear exactly once). Replay textract.detect-document-text-line-and-word-geometry-follows-render-layout.

Cause 2: render a PNG printing two large words on separate lines; call AnalyzeDocument(Document.Bytes, FeatureTypes=['FORMS']); compare the WORD Text set to the printed words — one word comes back with a substituted glyph. Replay textract.analyze-document-truncated-png-rejected.

Cause 3: render a PNG with a ruled 3x3 table, one distinct printed token centred in each cell; call AnalyzeDocument(Document.Bytes, FeatureTypes=['TABLES']); for each CELL, join its CHILD WORD Texts and index by (RowIndex, ColumnIndex) — the token rendered in a cell is found under no (RowIndex, ColumnIndex). Replay textract.analyze-document-tables-cell-grid-maps-rendered-tokens.

Cause 4: build a 3-page PDF where each page prints one marker word unique to that page, put it in S3, StartDocumentTextDetection on it, poll GetDocumentTextDetection(MaxResults=50) to SUCCEEDED and page via NextToken to the end; search the union of blocks for each marker — a page's marker is in no block. Replay textract.get-document-text-detection-pages-three-page-pdf-by-max-results.
