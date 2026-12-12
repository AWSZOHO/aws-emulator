Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: textract.detect-document-text-from-s3-object-source
Issue-Shape-Id: com.amazonaws.textract#Textract
Issue-Key: textract.detect-document-text-from-s3-object-source|run#11|AssertionError|assert "SOURCED" in joined and "DOCUMENT" in joined, f"unexpected OCR output: {line_texts!r}"
Issue-Finder-Service: com.amazonaws.textract#Textract
Issue-Trace-Services: com.amazonaws.textract#Textract
Issue-Commit: 70ae8bd7823f13d9a1a2859d344d3bb9f8c2715e

# Textract DetectDocumentText (Document.S3Object source) misreads the submitted page: a page drawing 'S3 SOURCED DOCUMENT' comes back as the single WORD/LINE 'S3 SOURCEDEX)CUMENT' — word break dropped and characters never drawn inserted

> _Note: this issue was identified against the code base at commit `70ae8bd7823f13d9a1a2859d344d3bb9f8c2715e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DetectDocumentText

## Description
This issue carries ONE root cause, grounded in 1 failing behavioral check (textract.detect-document-text-from-s3-object-source). The check is marked neither ALREADY FILED nor OWNED in this replay, so no open issue carries its replay key.

=== Cause 1 of 1: DetectDocumentText with a Document.S3Object source returns HTTP 200 whose recognised text both LOSES a word break and reports characters the page never drew, so a drawn word is absent from the response entirely. Failing check: textract.detect-document-text-from-s3-object-source. ===

AWS: Smithy (services/service-com-amazonaws-textract-textract/smithy-model/com-amazonaws-textract-textract.json) — DetectDocumentText input {Document required}; output {DocumentMetadata, Blocks: BlockList, DetectDocumentTextModelVersion}; modeled errors AccessDeniedException, BadDocumentException, DocumentTooLargeException, InvalidParameterException, InvalidS3ObjectException, ProvisionedThroughputExceededException, UnsupportedDocumentException (400 client), InternalServerError and ThrottlingException (500 server). Block$Text is documented as "The word or line of text that's recognized by Amazon Textract." The requirement is general and independent of any one rendering: for a legible raster page that draws space-separated ASCII words, each whitespace-separated token on the page yields its own WORD block whose Text is exactly the characters drawn — none substituted, inserted or dropped — and the page's LINE Text is those WORD texts joined by single spaces. This must hold for every documented document source, including a Document.S3Object reference, which is the source this check exercises. This is NOT a refusal: the call is HTTP 200 and the Blocks are structurally valid; only the recognised text diverges.

Emulator: HTTP 200 with a structurally valid Blocks list, but the recognised text merges two drawn words into one token and replaces drawn glyphs with characters that were never drawn. In this run (the values are this run's example only; the defect is the recogniser's segmentation and per-mark classification, not this particular phrase) a PNG drawing the single line 'S3 SOURCED DOCUMENT' was PUT to S3 and read via DetectDocumentText(Document={'S3Object': {'Bucket': <bucket>, 'Name': <key>}}). The response's LINE texts were ['S3 SOURCEDEX)CUMENT']: the space between 'SOURCED' and 'DOCUMENT' is gone, and the drawn 'DO' of 'DOCUMENT' is reported as 'EX)' — a substitution plus an inserted character of punctuation the page does not contain. AssertionError: unexpected OCR output: ['S3 SOURCEDEX)CUMENT']. Because the check asserts on the recognised text before its structural assertions, the later assertions of the same check were never reached and remain unverified: that at least two WORD blocks are segmented, that every WORD Confidence is within [0.0, 100.0], that every WORD Geometry.BoundingBox has Left/Top in [0,1] and Width/Height in (0,1], and that DetectDocumentTextModelVersion is non-empty. Those must also hold when the check is re-replayed.

Why: a client calls DetectDocumentText to read the pixels it stored in S3 and gets a 200 whose shape passes its own validation while the text contains a token the document does not contain and is missing one it does. Keyword search, field extraction, redaction and indexing then run on text the page does not have; word-level consumers are hit twice over, because the lost word break means the drawn word 'DOCUMENT' has no WORD block of its own at all, so even an exact-match lookup on a correctly recognised word would miss it. Nothing in the response flags the divergence: WORD Confidence does not mark the merged/substituted marks as doubtful, and the LINE text cannot be used to recover the drawn string because it is assembled from the same misread marks.

Fix: the shared OCR recogniser reached from the DetectDocumentText handler on the Document.S3Object path — specifically its word segmentation (inter-word gap detection, which must break 'SOURCED DOCUMENT' into two WORD blocks) and its per-mark glyph classification (a drawn glyph must resolve to the character drawn, not to a lookalike, and no mark may be emitted for ink that is not there). The handler's S3 source resolution, request validation, block construction and serialization are correct in this run and are not the fix site.

Traces: textract.detect-document-text-from-s3-object-source.

=== Issues that do NOT cover this check ===
Open 20261209T084306Z-textract-ocr-still-reports-characters-that-were-never.md reports the same class of defect, but its replay keys are textract.analyze-document-deleted-s3-version-rejected and textract.detect-document-text-reads-rendered-text, not this check. Open 20261030T113700Z (DetectDocumentText after a rejected corrupt image), 20261207T090000Z (FORMS crossbarred stem), 20261208T084107Z (Geometry from a layout grid) and 20261109T200548Z (AWS::Textract::Adapter not a registered CloudFormation resource type) own the other five failures in this replay and were skipped. Resolved issue 20261206T180837Z-textract-ocr-text-layer-substitutes-characters-never-drawn.md previously carried THIS check's replay key (it reported DetectDocumentText (S3Object) reading 'DOCUMENT' as 'CXX3UMENT') and is marked fixed, so it no longer owns the check; the fix did not leave the call refused — the response is still HTTP 200 — so this is filed as a content divergence, not a reopened refusal, and the drawn word is still misread (now 'EX)CUMENT', with the preceding word break also lost).

## Evidence
Suite simparity-behavioral-aws-v1 replayed against the emulator booted from this checkout: 33/39 passed (84.6%), 4 mismatched, 2 errored, 0 skipped, 0 unloadable; bootstrap_signal false (the emulator was serving). Per-service: textract 32/36 (89%), 4 failed; cloudformation__textract 0/2 (both OWNED by 20261109T200548Z and skipped); iam__s3__sns__sqs__textract 1/1. Five of the six failures are marked OWNED by open issues and were skipped; the one below is not owned.

[mismatch] textract.detect-document-text-from-s3-object-source
  Calls: s3.create_bucket (+ LocationConstraint outside us-east-1) and put_bucket_tagging; s3.put_object(Bucket=<bucket>, Key='sim2real-doc.png', Body=<PNG rendering the single line 'S3 SOURCED DOCUMENT', upscaled x6 with LANCZOS>, ContentType='image/png'); textract.detect_document_text(Document={'S3Object': {'Bucket': <bucket>, 'Name': 'sim2real-doc.png'}}).
  Expected: HTTP 200 whose uppercased LINE texts contain both 'SOURCED' and 'DOCUMENT' — i.e. the page's three drawn tokens 'S3', 'SOURCED', 'DOCUMENT' each recognised as drawn, as separate WORD blocks, with the LINE text joining them by single spaces.
  Actual: HTTP 200; LINE texts ['S3 SOURCEDEX)CUMENT'] — a single merged token for the last two drawn words, with the drawn 'DO' reported as 'EX)'. 'DOCUMENT' appears nowhere in the response.
  AssertionError: unexpected OCR output: ['S3 SOURCEDEX)CUMENT']
  No error code is involved: the status is 200 and no structural assertion failed before this one. 'S3' and 'SOURCED' decoded exactly and the S3 source was resolved correctly, so the divergence is confined to inter-word gap detection and per-mark glyph classification.
  Not reached by this run, and still to be verified after the fix: at least 2 WORD blocks; every WORD Confidence in [0.0, 100.0]; every WORD Geometry.BoundingBox with Left/Top in [0,1] and Width/Height in (0,1]; DetectDocumentTextModelVersion non-empty.

The quoted strings ('S3 SOURCED DOCUMENT' drawn, 'S3 SOURCEDEX)CUMENT' read) are this run's rendered input and the emulator's reply filling the general requirement that Block$Text carry exactly the characters drawn, one WORD per drawn token; they are not themselves the requirement.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the simparity-behavioral-aws-v1 behavioral suite (textract group).
2. Run textract.detect-document-text-from-s3-object-source. It creates a tagged bucket, renders a PNG drawing the single line 'S3 SOURCED DOCUMENT', PUTs it as 'sim2real-doc.png' with ContentType image/png, then calls DetectDocumentText with Document={'S3Object': {'Bucket': <bucket>, 'Name': 'sim2real-doc.png'}}.
3. Observe HTTP 200 whose LINE texts are ['S3 SOURCEDEX)CUMENT'] instead of a line reading the three drawn tokens: the space between 'SOURCED' and 'DOCUMENT' is dropped and the drawn 'DO' is reported as 'EX)'.
4. Render other multi-word ASCII phrases (varying the inter-word gap width and using both letter- and digit-heavy tokens) through the same S3Object path, and the same phrases inline via Document.Bytes, to confirm the merged word break and the substituted/inserted characters come from the shared recogniser rather than from this phrase or this document source.
5. After fixing the recogniser, let the check run past its text assertion and confirm the remaining assertions hold: >=2 WORD blocks, every WORD Confidence in [0.0, 100.0], every WORD BoundingBox Left/Top in [0,1] and Width/Height in (0,1], and a non-empty DetectDocumentTextModelVersion.
6. Re-replay textract.detect-document-text-from-s3-object-source. It must pass end to end before this issue is closed.
