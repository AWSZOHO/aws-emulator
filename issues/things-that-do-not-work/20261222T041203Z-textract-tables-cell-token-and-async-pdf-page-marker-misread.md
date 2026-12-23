Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: textract.analyze-document-tables-cell-grid-maps-rendered-tokens textract.get-document-text-detection-pages-three-page-pdf-by-max-results
Issue-Shape-Id: com.amazonaws.textract#Textract
Issue-Key: textract.analyze-document-tables-cell-grid-maps-rendered-tokens|run#14|AssertionError|assert holders == [pos], f"token {token!r} rendered at {pos!r} was read in cells {holders!r}"
Issue-Key: textract.get-document-text-detection-pages-three-page-pdf-by-max-results|run#27|AssertionError|assert where == [n], f"marker {marker!r} rendered on page {n} was read on pages {where!r}"
Issue-Finder-Service: com.amazonaws.textract#Textract
Issue-Trace-Services: com.amazonaws.textract#Textract
Issue-Commit: 2733d2ac349ef48bed6d940323a6c1ad1b792b84

# Textract still reads a token the page printed in a TABLES cell, and the marker printed on one page of a multi-page PDF, as something the page never drew

> _Split out of `20261222T041203Z-textract-ocr-text-layer-drops-and-misreads-rendered.md`, whose
> other two causes are resolved: the recogniser's template bank held no SERIF family, so a page set
> in the face most printed documents are set in was read as the grotesque letter each of its letters
> stands nearest. That family is now in the bank, which fixed causes 1 and 2 of that report
> (`textract.detect-document-text-line-and-word-geometry-follows-render-layout` and
> `textract.analyze-document-truncated-png-rejected`). These two causes still diverge, so they keep
> their own keys here._

## Operation
AnalyzeDocument

## Description
Two causes of the parent report, both on 200 responses and both in the recognised CONTENT rather
than in the structure around it.

Cause 1 of 2: AnalyzeDocument(TABLES) CELL blocks do not carry the token rendered at their
(RowIndex, ColumnIndex).
AWS: Smithy: Block$RowIndex "The row in which a table cell is located. The first row position is 1",
Block$ColumnIndex the same for its column, both returned only by the analysis operations; a CELL is
a CHILD of a TABLE and holds its text through its own CHILD WORD blocks. For a ruled grid with one
printed token per cell, the token rendered at row r, column c is reachable as a CHILD WORD of the
CELL whose RowIndex is r and ColumnIndex is c, and of no other cell.
Emulator: replay reports the token 'BRICK' rendered at (RowIndex 1, ColumnIndex 2) "was read in
cells []" — the TABLE and CELL blocks are returned and no orphan-cell assertion fires, so the cell
grid itself is right and the cell's CHILD WORD text does not include the token.
Traces: textract.analyze-document-tables-cell-grid-maps-rendered-tokens.

Cause 2 of 2: GetDocumentTextDetection on a multi-page PDF omits one page's distinctive text.
AWS: Smithy: GetDocumentTextDetection(JobId required, MaxResults, NextToken) -> JobStatus, Blocks,
NextToken, DocumentMetadata; Block$Page "The page on which a block was detected ... Page values
greater than 1 are only returned for multipage documents that are in PDF or TIFF format". The union
of all paged responses of a SUCCEEDED job covers every page of the PDF, so a word printed only on
page n appears in a WORD or LINE block whose Page is n.
Emulator: the job reaches SUCCEEDED with DocumentMetadata.Pages 3 and pages correctly over
MaxResults=50 (PAGE blocks on pages [1,2,3]), but the marker printed only on page 2 is in no
returned block: replay reports marker 'QUARTZ' rendered on page 2 "was read on pages []". Every
structural assertion before it passes, so the defect is the recognised text of that page's content.
Traces: textract.get-document-text-detection-pages-three-page-pdf-by-max-results.

## Evidence
Behavioral replay of simparity-behavioral-aws-v1 against the emulator, after the serif family was
added to the recogniser's bank:

[mismatch] textract.analyze-document-tables-cell-grid-maps-rendered-tokens
  AssertionError: token 'BRICK' rendered at (1, 2) was read in cells []

[mismatch] textract.get-document-text-detection-pages-three-page-pdf-by-max-results
  AssertionError: marker 'QUARTZ' rendered on page 2 was read on pages []

## What the parent fix established, so the next fixer need not repeat it
Both causes are the shared OCR text layer
(`services/service-com-amazonaws-textract-textract/src/state/ocr.rs`, reached by every read path
through `read_raster` / `read_pixels`), and neither reproduces from the report's own description in
this checkout:

* `tests/all/serif_typeface.rs::analyze_document_maps_a_serif_grid_to_the_cells_its_tokens_were_printed_in`
  renders a ruled 3x3 grid in the serif face with one token centred in each cell, reads it through
  AnalyzeDocument(FeatureTypes=["TABLES"]) and gets every token as a CHILD WORD of the CELL at its
  own 1-based (RowIndex, ColumnIndex) and of no other — so neither the reading nor the cell
  assembly diverges at the sizes, rule thicknesses and cell paddings that suite covers;
* `src/state/ocr/serif_pages.rs` and `tests/all/serif_typeface.rs` read the same words ('BRICK',
  'QUARTZ' among them) as drawn over a table of serif pages: 16 to 60 pixels as drawn, enlarged two
  and six times, bilevel, on a sheet sized for a page, one word to a line and three.

So the residue is a property of those two RECORDED renders — the face, the size, the sheet or the
way the PDF carries its pages — that the report does not state and that the pages above do not
reproduce. The next step is to pin which of those the recordings use, rather than to re-tune the
recogniser blind.

## Steps to Reproduce
1. Cause 1: render a PNG with a ruled 3x3 table, one distinct printed token centred in each cell;
   call AnalyzeDocument(Document.Bytes, FeatureTypes=['TABLES']); for each CELL, join its CHILD WORD
   Texts and index by (RowIndex, ColumnIndex) — the token rendered in a cell is found under no
   (RowIndex, ColumnIndex). Replay textract.analyze-document-tables-cell-grid-maps-rendered-tokens.
2. Cause 2: build a 3-page PDF where each page prints one marker word unique to that page, put it in
   S3, StartDocumentTextDetection on it, poll GetDocumentTextDetection(MaxResults=50) to SUCCEEDED
   and page via NextToken to the end; search the union of blocks for each marker — a page's marker
   is in no block. Replay
   textract.get-document-text-detection-pages-three-page-pdf-by-max-results.
