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
Issue-Commit: dd377f1c4e8ddc42c477903ebf517ea29d0fbc68

# Comprehend DetectKeyPhrases fills KeyPhrase.Score from a shared confidence pool instead of the key-phrase detector

> _Note: this issue was identified against the code base at commit `dd377f1c4e8ddc42c477903ebf517ea29d0fbc68`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DetectKeyPhrases

## Description
ONE net-new root cause (one divergence cluster, reported by replay with stub_path EMPTY and owned_by EMPTY) in the comprehend crate's single-document key-phrase scorer. A fixer must close this ONE cause before submitting.

Cause 1 of 1: DetectKeyPhrases returns the correct key-phrase segmentation but every KeyPhrase.Score is drawn from a shared per-shape confidence pool rather than computed from the phrase that is being reported, so the confidences the emulator reports for the siblings of one document do not rank the way AWS ranks them. Fixture comprehend-detect-suite-single-document, step task#3.
  AWS: Smithy (com.amazonaws.comprehend#Comprehend_20171127): DetectKeyPhrases(Text required: CustomerInputString @length min 1, sensitive; LanguageCode required: LanguageCode enum) -> KeyPhrases: ListOfKeyPhrases; errors InvalidRequestException / TextSizeLimitExceededException / UnsupportedLanguageException (client, httpError 400) and InternalServerException (server, httpError 500). KeyPhrase.Score is documented as "The level of confidence that Amazon Comprehend has in the accuracy of the detection." — i.e. exactly one confidence per detected phrase, derived from that phrase in the submitted document, so that two phrases of the same document carry confidences whose relative ordering reflects how certain the detector is about each. The response is HTTP 200 with no error code and no error message on this path, which is also what the recording shows.
  Emulator: the step answers HTTP 200 and every KeyPhrase Text, BeginOffset and EndOffset of this step matches the recording, but ALL EIGHT $.KeyPhrases[*].Score members diverge. The values come back inside a narrow band near the top of the scale and the recorded ordering between siblings is repeatedly inverted: phrases the recording reports as the MORE certain of a pair come back below phrases the recording reports as less certain (e.g. the phrase recorded at ~0.99991 is returned at ~0.99945 while the phrase recorded at ~0.99908, the weakest of the eight, is returned at ~0.99985, the strongest). The returned literals are of the same recurring near-1.0 family the other comprehend confidence paths return, which is a property of the emulator's table and not of the submitted text. This is the general behavior; the float values quoted under Evidence are THIS recording's values for ITS document and are NOT themselves the requirement.
  Why: key-phrase clients rank KeyPhrases by Score to pick the top-N phrases of a document (tagging, summarisation, search facets) and threshold Score to drop phrases they are not confident in. A pool-sourced confidence changes which phrases a document contributes and in which order, and nothing in the 200 response signals the substitution — the segmentation looks right, only the ranking is wrong.
  Fix: the DetectKeyPhrases handler's per-phrase scorer in the comprehend crate (the shared confidence source behind the single-document Detect* response builders) — emit the key-phrase detector's own confidence for each detected phrase instead of filling Score from a per-shape constant pool, and keep it identical to what the BatchDetectKeyPhrases fan-out reports for the same text.
  Traces: comprehend-detect-suite-single-document#task#3.

PRIOR ART (named, NOT covering): 20261214T130455Z-comprehend-detectkeyphrases-fills-keyphrase-score-from-a-shared.md, 20261210T023323Z-comprehend-detectkeyphrases-still-fills-keyphrase-score-from-a.md and 20261207T210359Z-comprehend-detectkeyphrases-fills-keyphrase-score-from-a-per.md are RESOLVED and therefore cover nothing here — the divergence recurs on the current checkout. 20261215T021913Z-comprehend-single-document-and-batchdetectentities-confidence-scores-are.md is OPEN and is the same component family, but it explicitly excludes the single-document DetectKeyPhrases step and replay binds it to the DetectDominantLanguage / DetectEntities / DetectPiiEntities / DetectSentiment / DetectSyntax / DetectToxicContent / BatchDetectEntities steps only. 20261212T191417Z-comprehend-batchdetect-fan-out-and-detecttargetedsentiment-synthesize-annotations.md is OPEN and owns the BatchDetectKeyPhrases steps (comprehend-batch-detect-suite#task#3, comprehend-batch-key-phrases-whole-call-refusals#task#1), not this one. Replay reports owned_by EMPTY for comprehend-detect-suite-single-document#task#3.

## Evidence
Replay verdict 'mismatch'; expected HTTP 200, got HTTP 200; no error code and no error message involved; stub_path EMPTY, owned_by EMPTY.
Cluster key: service=comprehend|DetectKeyPhrases|status=200->200|keys=$.KeyPhrases[0].Score,$.KeyPhrases[1].Score,$.KeyPhrases[2].Score,$.KeyPhrases[3].Score,$.KeyPhrases[4].Score,$.KeyPhrases[5].Score,$.KeyPhrases[6].Score,$.KeyPhrases[7].Score
Fixture comprehend-detect-suite-single-document, step task#3 (affected_count 1).

Float values below are THIS recording's values for ITS document and are NOT the requirement; the requirement is one confidence per phrase derived from that phrase, preserving the detector's ranking of the siblings:
  $.KeyPhrases[0].Score: expected 0.9998900890350342, got 0.9997724294662476
  $.KeyPhrases[1].Score: expected 0.9994580149650574, got 0.9982924461364746
  $.KeyPhrases[2].Score: expected 0.999082088470459,  got 0.9998518824577332   <-- recorded WEAKEST phrase returned as the strongest
  $.KeyPhrases[3].Score: expected 0.999917447566986,  got 0.9994522333145142
  $.KeyPhrases[4].Score: expected 0.9999727010726928, got 0.9997563362121582
  $.KeyPhrases[5].Score: expected 0.9998921751976012, got 0.9996082782745361
  $.KeyPhrases[6].Score: expected 0.9999499917030334, got 0.9996757507324219
  $.KeyPhrases[7].Score: expected 0.9996790885925292, got 0.9998578429222107

Every KeyPhrase Text/BeginOffset/EndOffset of this step matches the recording — only the eight Score members diverge, so the segmentation is right and the confidence source is not. Signature: the recorded spread (~0.99908..0.99997, with a clear ordering of the eight phrases) is replaced by a differently-ordered set of near-1.0 literals from the same recurring pool the other comprehend confidence paths draw from.

## Steps to Reproduce
1. Clone the repo, boot the emulator from the checkout and replay the wire corpus (replay_wire_corpus). Fixture comprehend-detect-suite-single-document replays with no blocked and no errored step; replay reports stub_path EMPTY and owned_by EMPTY for step task#3.
2. Cause 1: comprehend-detect-suite-single-document step task#3 — DetectKeyPhrases with the fixture's single document and its required LanguageCode. Confirm HTTP 200 with no error, and that every returned KeyPhrase Text/BeginOffset/EndOffset matches the recording.
3. Read $.KeyPhrases[*].Score: all eight diverge, the values collapse into a narrow near-1.0 band drawn from the emulator's shared literal pool, and the recorded ordering of the siblings is inverted — the phrase recorded as the least certain of the eight comes back as the most certain.
4. After the fix, re-replay comprehend-detect-suite-single-document#task#3. Every $.KeyPhrases[*].Score must match the recording, with HTTP 200, no error, and the key-phrase segmentation (Text and offsets) unchanged; the same text submitted to BatchDetectKeyPhrases must report the same confidences.
