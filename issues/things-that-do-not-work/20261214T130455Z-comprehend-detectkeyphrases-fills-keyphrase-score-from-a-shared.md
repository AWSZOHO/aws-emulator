Issue-Source: trace-sweep-divergence
Issue-Trace: comprehend-detect-suite-single-document
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: comprehend-detect-suite-single-document
Issue-Shape-Id: com.amazonaws.comprehend#Comprehend_20171127
Issue-Key: comprehend|DetectKeyPhrases|2xx->2xx|$.KeyPhrases[*].Score
Issue-Finder-Service: com.amazonaws.comprehend#Comprehend_20171127
Issue-Trace-Services: com.amazonaws.comprehend#Comprehend_20171127
Issue-Commit: 5920ae4cbb3eebdf8a593ad42395f6de6accf684

# Comprehend DetectKeyPhrases fills KeyPhrase.Score from a shared confidence pool instead of the key-phrase detector

> _Note: this issue was identified against the code base at commit `5920ae4cbb3eebdf8a593ad42395f6de6accf684`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DetectKeyPhrases

## Description
ONE net-new root cause (one divergence cluster, reported by replay with stub_path EMPTY and owned_by EMPTY) in the comprehend crate's single-document key-phrase inference path.

Cause 1 of 1: DetectKeyPhrases returns the correct 200 envelope and the correct segmentation, but every KeyPhrase.Score is drawn from the emulator's shared confidence pool rather than computed by the detector that produced the phrase. Fixture comprehend-detect-suite-single-document, step task#3.
  AWS: Smithy (com.amazonaws.comprehend#Comprehend_20171127): DetectKeyPhrases(Text required: CustomerInputString @length min 1, sensitive; LanguageCode required: LanguageCode enum) -> KeyPhrases: ListOfKeyPhrases; errors InvalidRequestException / TextSizeLimitExceededException / UnsupportedLanguageException (400), InternalServerException (500). KeyPhrase = {Score 'The level of confidence that Amazon Comprehend has in the accuracy of the detection.', Text 'The text of a key noun phrase' @length min 1, BeginOffset, EndOffset}. Score is therefore one confidence per detected phrase, derived from THAT phrase's evidence in THAT document, so the phrases of one document carry mutually distinct confidences in a stable ordering of most- to least-trustworthy.
  Emulator: HTTP 200 as recorded, and every KeyPhrase Text/BeginOffset/EndOffset matches the recording, but all eight $.KeyPhrases[*].Score diverge. The returned floats sit in one narrow near-1.0 band and repeat literals this emulator also returns on unrelated operations for unrelated annotations (e.g. the same 0.9999450445175171 it returns for $.Languages[0].Score of DetectDominantLanguage on the same fixture at task#1), i.e. the value is a property of the response shape/index, not of the phrase. The spread the recording reports between siblings is collapsed and the ordering is inverted: the phrase the recording reports as the most trustworthy of the document is returned as the emulator's least trustworthy one, and the recording's weakest phrase is returned in the middle of the band.
  Why: key-phrase consumers threshold Score to decide which phrases to persist, index or surface, and rank by it to pick the best phrases of a document. A pool-sourced confidence makes that ranking a property of the emulator's table, so a client sees a different 'top phrase' than AWS would return and gets no signal that the value is synthesized. Nothing in the response marks it as such.
  Fix: the DetectKeyPhrases handler's key-phrase scorer in the comprehend crate (services/service-com-amazonaws-comprehend-comprehend-20171127) - emit the detector's own per-phrase confidence for the phrase extracted from the submitted document, and remove the per-shape/per-index constant fallback in the response builder; share the scorer with the BatchDetectKeyPhrases fan-out so batch and single-document agree for identical text.
  Traces: comprehend-detect-suite-single-document#task#3.

PRIOR ART (named, NOT covering). Three issues in this exact component family are RESOLVED and therefore cannot own this failure, which replay reports with owned_by EMPTY: 20261210T023323Z-comprehend-detectkeyphrases-still-fills-keyphrase-score-from-a.md, 20261207T210359Z-comprehend-detectkeyphrases-fills-keyphrase-score-from-a-per.md and 20261205T061246Z-comprehend-detectkeyphrases-segments-a-single-document-into-a.md (segmentation, now correct - Text and offsets match). Still OPEN but binding DIFFERENT clusters: 20261213T052723Z-comprehend-detect-and-batchdetectentities-confidence-members-ignore-the.md (DetectDominantLanguage/DetectEntities/DetectPiiEntities/DetectSentiment/DetectSyntax/DetectToxicContent/BatchDetectEntities - explicitly not DetectKeyPhrases) and 20261212T191417Z-comprehend-batchdetect-fan-out-and-detecttargetedsentiment-synthesize-annotations.md (the BatchDetect* fan-out, including BatchDetectKeyPhrases). Neither binds comprehend-detect-suite-single-document#task#3.

The float literals quoted under Evidence are THIS recording's values for ITS OWN document and are NOT themselves the requirement. The requirement is the convention: exactly one confidence per detected key phrase, computed from that phrase in the document being reported on; identical to what the BatchDetectKeyPhrases fan-out reports for the same text; never a float literal that recurs across unrelated phrases, documents or operations; and never a value that inverts the ordering AWS reports between the phrases of one document. HTTP status 200, the absence of any error code or error message, and the KeyPhrases/Text/BeginOffset/EndOffset envelope are already correct and must stay correct.

## Evidence
Replay cluster: service=comprehend|DetectKeyPhrases|status=200->200|keys=$.KeyPhrases[0].Score,$.KeyPhrases[1].Score,$.KeyPhrases[2].Score,$.KeyPhrases[3].Score,$.KeyPhrases[4].Score,$.KeyPhrases[5].Score,$.KeyPhrases[6].Score,$.KeyPhrases[7].Score. Verdict 'mismatch', expected HTTP 200 and got HTTP 200, no error code and no error message involved, stub_path EMPTY, owned_by EMPTY, affected_count 1 (comprehend-detect-suite-single-document#task#3).

Fixture comprehend-detect-suite-single-document, step task#3, DetectKeyPhrases (every KeyPhrase Text/BeginOffset/EndOffset matches):
  $.KeyPhrases[0].Score: expected 0.9998900890350342, got 0.9999450445175171
  $.KeyPhrases[1].Score: expected 0.9994580149650574, got 0.9999706745147705
  $.KeyPhrases[2].Score: expected 0.999082088470459,  got 0.9998518824577332   <-- recording's weakest phrase returned mid-band
  $.KeyPhrases[3].Score: expected 0.999917447566986,  got 0.9999573826789856
  $.KeyPhrases[4].Score: expected 0.9999727010726928, got 0.9997563362121582   <-- recording's strongest phrase returned as the weakest
  $.KeyPhrases[5].Score: expected 0.9998921751976012, got 0.9999027252197266
  $.KeyPhrases[6].Score: expected 0.9999499917030334, got 0.9999244809150696
  $.KeyPhrases[7].Score: expected 0.9996790885925292, got 0.9998578429222107

Pooling signature: 0.9999450445175171 is returned here for $.KeyPhrases[0].Score and, on the same fixture at task#1, for $.Languages[0].Score of DetectDominantLanguage - the same literal for an unrelated annotation of an unrelated operation, which is what identifies the value as table-sourced rather than detector-sourced. Across the eight phrases the recorded spread (~0.99908..0.99997) is replaced by a differently-ordered band, so the recorded most/least trustworthy phrases of the document are swapped.

## Steps to Reproduce
1. Clone the repo, boot the emulator from the checkout and replay the wire corpus (replay_wire_corpus). Fixture comprehend-detect-suite-single-document replays with no blocked and no errored step; replay reports stub_path EMPTY and owned_by EMPTY for step task#3.
2. Issue the fixture's DetectKeyPhrases call (step task#3): POST with X-Amz-Target Comprehend_20171127.DetectKeyPhrases and the fixture's {Text, LanguageCode} body.
3. Confirm HTTP 200, no error code/message, and that every $.KeyPhrases[*].Text, BeginOffset and EndOffset matches the recording - the segmentation is correct.
4. Read all eight $.KeyPhrases[*].Score: every one diverges from the recording. Check that they occupy one narrow near-1.0 band and that the phrase the recording reports as the strongest ([4]) is returned as the emulator's weakest.
5. Compare $.KeyPhrases[0].Score with $.Languages[0].Score returned by step task#1 of the same fixture (DetectDominantLanguage): both are 0.9999450445175171, confirming the confidence comes from a shared table rather than from the key-phrase detector.
6. Call BatchDetectKeyPhrases with the same single document and confirm the fan-out does not agree with the single-document path either.
7. After the fix, re-replay comprehend-detect-suite-single-document#task#3: every $.KeyPhrases[*].Score must match, with HTTP 200, no error, and the phrase texts and offsets unchanged.
