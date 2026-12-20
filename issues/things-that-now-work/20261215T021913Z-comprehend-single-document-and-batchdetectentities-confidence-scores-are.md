Issue-Source: trace-sweep-divergence
Issue-Trace: comprehend-batch-detect-suite
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: comprehend-batch-detect-suite comprehend-detect-entities-bytes-without-endpoint comprehend-detect-suite-single-document
Issue-Shape-Id: com.amazonaws.comprehend#Comprehend_20171127
Issue-Key: comprehend|BatchDetectEntities|2xx->2xx|$.ResultList[*].Entities[*].Score
Issue-Key: comprehend|DetectEntities|2xx->2xx|$.Entities[*].Score
Issue-Key: comprehend|DetectDominantLanguage|2xx->2xx|$.Languages[*].Score
Issue-Key: comprehend|DetectPiiEntities|2xx->2xx|$.Entities[*].Score
Issue-Key: comprehend|DetectSentiment|2xx->2xx|$.SentimentScore.Mixed
Issue-Key: comprehend|DetectSentiment|2xx->2xx|$.SentimentScore.Negative
Issue-Key: comprehend|DetectSentiment|2xx->2xx|$.SentimentScore.Neutral
Issue-Key: comprehend|DetectSentiment|2xx->2xx|$.SentimentScore.Positive
Issue-Key: comprehend|DetectSyntax|2xx->2xx|$.SyntaxTokens[*].PartOfSpeech.Score
Issue-Key: comprehend|DetectToxicContent|2xx->2xx|$.ResultList[*].Labels[*].Score
Issue-Key: comprehend|DetectToxicContent|2xx->2xx|$.ResultList[*].Toxicity
Issue-Finder-Service: com.amazonaws.comprehend#Comprehend_20171127
Issue-Trace-Services: com.amazonaws.comprehend#Comprehend_20171127
Issue-Commit: 771217e3716f0eceaf3cd38ff6f86104c26aff69

# Comprehend single-document and BatchDetectEntities confidence scores are synthesized from a shared pool instead of the submitted detection

> _Note: this issue was identified against the code base at commit `771217e3716f0eceaf3cd38ff6f86104c26aff69`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchDetectEntities

## Description
EIGHT net-new root causes (eight distinct divergence clusters, every one reported by replay with stub_path EMPTY and owned_by EMPTY) in the comprehend crate's synchronous inference scorers. A fixer must close all EIGHT causes before submitting.

Shared fault: every one of these operations answers HTTP 200 with the correct envelope and the correct annotation identity (entity Type/Text/offsets, LanguageCode, Sentiment enum, PartOfSpeech.Tag, toxic Label Name all match the recording where they are not themselves called out below), but every CONFIDENCE member in the payload is filled from a shared per-shape pool of float literals rather than computed from the detection being reported. The symptom family is uniform across the eight clusters: values collapse into narrow bands, the same float literal recurs across unrelated detections and operations, and the ordering AWS reports between sibling detections of one document is inverted (a detection the recording reports as the LEAST certain comes back near-certain, and a detection recorded at or near full certainty comes back well below its siblings).

The general requirement, not this recording's numbers: exactly one confidence per detection, derived from that detection in the document being scored; identical between the BatchDetect* fan-out and the single-document Detect* path for the same text; a SentimentScore that is one normalised distribution per document concentrated on the reported Sentiment with residuals derived from the text; exact full certainty (1.0) preserved only where the analyser is certain; and never a literal that recurs across unrelated detections or that reverses the recorded ranking of siblings. The concrete float values quoted under Evidence are THIS recording's values for ITS input documents and are NOT the requirement.

PRIOR ART (named, NOT covering): 20261212T191417Z-comprehend-batchdetect-fan-out-and-detecttargetedsentiment-synthesize-annotations.md is OPEN and is the same component family, but replay binds it to BatchDetectDominantLanguage/BatchDetectKeyPhrases/BatchDetectSentiment/BatchDetectSyntax and the single-document DetectTargetedSentiment steps only; replay reports owned_by EMPTY for all eight steps below. 20261214T130455Z-comprehend-detectkeyphrases-fills-keyphrase-score-from-a-shared.md is OPEN and owns the single-document DetectKeyPhrases step, which is NOT in this bundle. The earlier confidence-score issues (20261205T230044Z-comprehend-single-document-and-batch-inference-confidence-scores.md and the other 'uncalibrated score' files) are RESOLVED and therefore cover nothing here.

Cause 1 of 8: BatchDetectEntities returns per-entity confidences from the pool, inverting which entity of a document is the least trustworthy. Fixture comprehend-batch-detect-suite, step task#2.
  AWS: Smithy: BatchDetectEntities(TextList required: CustomerInputStringList sensitive, LanguageCode required) -> ResultList + ErrorList (both required); errors BatchSizeLimitExceededException / InvalidRequestException / TextSizeLimitExceededException / UnsupportedLanguageException (400), InternalServerException (500). Entity = {Score 'The level of confidence that Amazon Comprehend has in the accuracy of the detection.', Type: EntityType, Text @length min 1, BeginOffset, EndOffset}. The batch form is a fan-out: document i's Entities[j].Score must be what single-document DetectEntities would report for that same span.
  Emulator: on the third document both entity Scores diverge while every Type/Text/offset matches, and the recorded ordering of the pair is swapped - the entity the recording reports as the weaker of the two comes back the stronger.
  Why: entity-extraction clients threshold Score to decide what to keep and rank by Score to pick the best candidate per document; a pool-sourced confidence changes which entities a document contributes and which one is treated as the best, and nothing in the 200 response signals the substitution.
  Fix: the BatchDetectEntities handler's per-entity scorer in the comprehend crate - fan out to the same detector the single-document path uses and emit its confidence per entity, instead of filling Score from a per-shape constant in the response builder.
  Traces: comprehend-batch-detect-suite#task#2.

Cause 2 of 8: DetectEntities (bytes input, no endpoint) returns a confidence an order of magnitude off for one entity of the document. Fixture comprehend-detect-entities-bytes-without-endpoint, step task#1 (same cluster also covers step task#3).
  AWS: Smithy: DetectEntities(Text: CustomerInputString sensitive, Bytes: SemiStructuredDocumentBlob, DocumentReaderConfig, LanguageCode, EndpointArn) -> Entities: ListOfEntities; Entity.Score as above. For a byte/plain-text document AWS reports a near-certain confidence for each unambiguous entity it extracts.
  Emulator: all three $.Entities[*].Score diverge while every Type/Text/offset matches; the third entity, recorded at ~0.997, comes back at ~0.72 - a drop of ~0.28 that moves it below any usual keep threshold - while the first two are nudged in the opposite direction.
  Why: a client that keeps entities above a fixed confidence (0.8/0.9 are the common gates) drops an entity on the emulator that AWS keeps, for the same bytes.
  Fix: the DetectEntities handler's entity scorer / the shared confidence source behind it in the comprehend crate.
  Traces: comprehend-detect-entities-bytes-without-endpoint#task#1.

Cause 3 of 8: DetectDominantLanguage reports near-certain confidence for a document the recording reports as measurably less certain. Fixture comprehend-detect-suite-single-document, step task#1.
  AWS: Smithy: DetectDominantLanguage(Text required: CustomerInputString @length min 1, sensitive) -> Languages: ListOfDominantLanguages; errors InvalidRequestException / TextSizeLimitExceededException (400), InternalServerException (500). DominantLanguage = {LanguageCode (RFC 5646), Score 'The level of confidence that Amazon Comprehend has in the accuracy of the detection.'}, so the score is a property of the submitted text.
  Emulator: $.Languages[0].Score diverges while LanguageCode matches - the document recorded at ~0.988 is returned at ~0.99995, i.e. pushed to the top of the scale.
  Why: language-routing clients gate on Languages[0].Score (auto-process above a threshold, queue for review below). Overstating confidence is the unsafe direction: a document AWS would hold for review is auto-processed.
  Fix: the DetectDominantLanguage handler's language scorer in the comprehend crate.
  Traces: comprehend-detect-suite-single-document#task#1.

Cause 4 of 8: single-document DetectEntities returns pool confidences, losing exact full certainty and dropping two entities by ~0.17-0.18. Fixture comprehend-detect-suite-single-document, step task#2.
  AWS: Smithy: DetectEntities as in cause 2; Entity.Score is the detector's own confidence for that span, and exact 1.0 is a meaningful report of certainty.
  Emulator: all six $.Entities[*].Score diverge while every Type/Text/offset matches. The entity recorded at exactly 1.0 comes back at ~0.998; two entities recorded at ~0.999 and ~0.990 come back at ~0.829 and ~0.811, i.e. roughly 0.17-0.18 lower, while others are raised - so both the magnitudes and the ranking are generated independently of the document.
  Why: as cause 2, plus clients that treat exact 1.0 as 'no review needed' lose that signal.
  Fix: the DetectEntities handler's entity scorer, shared with the BatchDetectEntities fan-out.
  Traces: comprehend-detect-suite-single-document#task#2.

Cause 5 of 8: DetectPiiEntities returns PII confidences from the pool, raising the one PII span the recording reports as uncertain. Fixture comprehend-detect-suite-single-document, step task#4.
  AWS: Smithy: DetectPiiEntities(Text required: String @length min 1, sensitive; LanguageCode required) -> Entities: ListOfPiiEntities; errors InvalidRequestException / TextSizeLimitExceededException / UnsupportedLanguageException (400), InternalServerException (500). PiiEntity = {Score 'The level of confidence that Amazon Comprehend has in the accuracy of the detection', Type: PiiEntityType, BeginOffset, EndOffset}.
  Emulator: all three $.Entities[*].Score diverge while every Type and offset matches; the span recorded at ~0.952 (clearly the weakest of the three) is returned at ~0.992, and the span recorded at ~0.99993 is returned at ~0.998, collapsing a ~0.048-wide recorded spread into a ~0.005-wide band.
  Why: redaction pipelines redact above a confidence gate and route the rest for review; inflating the weakest PII span's confidence redacts (or auto-approves) text AWS would send to review, and the collapse removes the signal that distinguishes the spans.
  Fix: the DetectPiiEntities handler's PII scorer in the comprehend crate.
  Traces: comprehend-detect-suite-single-document#task#4.

Cause 6 of 8: DetectSentiment returns a SentimentScore distribution whose shape is wrong - the dominant member is diluted and the mass reappears in members the recording reports as negligible. Fixture comprehend-detect-suite-single-document, step task#5.
  AWS: Smithy: DetectSentiment(Text required, LanguageCode required) -> {Sentiment: SentimentType, SentimentScore}. SentimentScore = {Positive, Negative, Neutral, Mixed}, each documented as 'The level of confidence that Amazon Comprehend has in the accuracy of its detection of the <SENTIMENT> sentiment'. The four members form ONE distribution per document, concentrated on the reported Sentiment, with residual members at mutually distinct magnitudes that can span orders.
  Emulator: all four members diverge while the Sentiment enum matches. The dominant member is diluted by ~0.058, the Positive residual is returned ~7.9x its recorded magnitude and the Mixed residual ~6.9x, so the concentration of the distribution and the relative size of its residuals are not derived from the text.
  Why: clients branch on the whole distribution ('confident only above 0.99', 'ambiguous if a second sentiment exceeds 0.05'), not just on Sentiment; diluting the dominant member flips a decisive verdict to ambiguous and inflating a residual raises an ambiguity flag AWS would not raise.
  Fix: the DetectSentiment handler's sentiment scorer - one normalised per-document distribution concentrated on the reported Sentiment, residuals computed from the text rather than from floor/epsilon constants.
  Traces: comprehend-detect-suite-single-document#task#5.

Cause 7 of 8: DetectSyntax fills PartOfSpeech.Score from a three-literal set, inventing exact full certainty where the recording reports less and losing it where the recording reports 1.0. Fixture comprehend-detect-suite-single-document, step task#6.
  AWS: Smithy: DetectSyntax(Text required, LanguageCode required: SyntaxLanguageCode) -> SyntaxTokens: ListOfSyntaxTokens; SyntaxToken = {TokenId, Text @length min 1, BeginOffset, EndOffset, PartOfSpeech: PartOfSpeechTag}; PartOfSpeechTag = {Tag, Score 'The confidence that Amazon Comprehend has that the part of speech was correctly identified'}. The score is the tagger's own per-token confidence, so exact 1.0 is a meaningful report and ambiguous tokens come back measurably lower.
  Emulator: nineteen tokens diverge in $.SyntaxTokens[*].PartOfSpeech.Score while every Text, TokenId, offset and Tag of this step matches. Tokens recorded just below 1.0 are returned as exactly 1.0, tokens recorded at exactly 1.0 are returned at 0.9999899864196777, and the two genuinely uncertain tokens (recorded ~0.950 and ~0.952) are returned higher (~0.985 and ~0.964). Only a handful of distinct literals is returned, re-used across unrelated tokens - the same literals the batch syntax path returns.
  Why: a client that ranks tokens by tagging confidence to build a review queue, or treats exact 1.0 as 'no need to check', gets a queue derived from the emulator's literal table rather than from the text.
  Fix: the shared part-of-speech scorer behind DetectSyntax/BatchDetectSyntax - emit the tagger's own per-token confidence and remove the near-1.0 literal fallback in the response builder.
  Traces: comprehend-detect-suite-single-document#task#6.

Cause 8 of 8: DetectToxicContent collapses every toxicity label score and the overall Toxicity into one narrow band around a floor constant. Fixture comprehend-detect-suite-single-document, step task#8.
  AWS: Smithy: DetectToxicContent(TextSegments required: ListOfTextSegments @length min 1, sensitive; LanguageCode required) -> ResultList: ListOfToxicLabels; errors InvalidRequestException / TextSizeLimitExceededException / UnsupportedLanguageException (400), InternalServerException (500). Each result carries per-label Score values and an overall Toxicity, so the per-label scores differ from each other according to the segment's content and the overall Toxicity reflects them.
  Emulator: all seven $.ResultList[0].Labels[*].Score plus $.ResultList[0].Toxicity diverge while every Label Name matches. The recording spreads the seven labels over ~0.0108..0.0607; the emulator returns all seven inside ~0.0103..0.0132, and the overall Toxicity recorded at ~0.0226 is returned at ~0.0112 - roughly half. The label the recording singles out as the most toxic (~0.0607, ~5.6x its siblings) is returned indistinguishable from the rest.
  Why: moderation clients compare per-label scores against per-label thresholds and rank labels to report 'why' a segment was flagged, and gate on overall Toxicity. A flattened per-label profile reports the wrong reason, and an overall Toxicity returned at half the recorded value moves a segment below a moderation gate it should cross.
  Fix: the DetectToxicContent handler's toxicity scorer in the comprehend crate - per-label confidences computed from the segment, with Toxicity derived from them, instead of a floor constant plus jitter.
  Traces: comprehend-detect-suite-single-document#task#8.

## Evidence
All eight clusters: replay verdict 'mismatch', expected HTTP 200 and got HTTP 200, no error code and no error message involved, stub_path EMPTY and owned_by EMPTY. Cluster keys are service=comprehend|<operation>|status=200->200|keys=<members below>. Float values below are THIS recording's values and are NOT themselves the requirement.

Cause 1 - comprehend-batch-detect-suite#task#2, BatchDetectEntities (all Type/Text/offsets match):
  $.ResultList[2].Entities[0].Score: expected 0.9917884469032288, got 0.9942507743835449
  $.ResultList[2].Entities[1].Score: expected 0.9983819723129272, got 0.9964632391929626
  -> the recorded ranking of the pair is swapped.

Cause 2 - comprehend-detect-entities-bytes-without-endpoint#task#1 (cluster also covers #task#3), DetectEntities:
  $.Entities[0].Score: expected 0.999344766139984,  got 0.9956933259963989
  $.Entities[1].Score: expected 0.998554527759552,  got 0.9965165257453918
  $.Entities[2].Score: expected 0.9968968629837036, got 0.715781033039093   <-- ~0.28 below the recorded value

Cause 3 - comprehend-detect-suite-single-document#task#1, DetectDominantLanguage (LanguageCode matches):
  $.Languages[0].Score: expected 0.9877879619598388, got 0.9999450445175171

Cause 4 - comprehend-detect-suite-single-document#task#2, DetectEntities (all Type/Text/offsets match):
  $.Entities[0].Score: expected 0.9613922834396362, got 0.9965139031410217
  $.Entities[1].Score: expected 1.0,                got 0.9978833794593811   <-- exact full certainty lost
  $.Entities[2].Score: expected 0.998832941055298,  got 0.8286880850791931
  $.Entities[3].Score: expected 0.990321397781372,  got 0.8113778233528137
  $.Entities[4].Score: expected 0.9989029169082642, got 0.9967604875564575
  $.Entities[5].Score: expected 0.992952287197113,  got 0.9987515807151794

Cause 5 - comprehend-detect-suite-single-document#task#4, DetectPiiEntities (all Type/offsets match):
  $.Entities[0].Score: expected 0.9992809891700744, got 0.9941666722297668
  $.Entities[1].Score: expected 0.9519889950752258, got 0.9924736618995667   <-- recorded weakest span raised ~0.04
  $.Entities[2].Score: expected 0.9999270439147948, got 0.9978617429733276

Cause 6 - comprehend-detect-suite-single-document#task#5, DetectSentiment (Sentiment enum matches; all four members diverge):
  $.SentimentScore.Neutral:  expected 0.9914856553077698,     got 0.9334826469421387   (dominant member diluted ~0.058)
  $.SentimentScore.Positive: expected 0.008444002829492092,   got 0.06640077382326126  (~7.9x)
  $.SentimentScore.Mixed:    expected 7.401431048492668e-06,  got 5.1076091040158644e-05 (~6.9x)
  $.SentimentScore.Negative: expected 6.294498598435894e-05,  got 6.54807809041813e-05

Cause 7 - comprehend-detect-suite-single-document#task#6, DetectSyntax (every Text/TokenId/offset/Tag matches; 19 keys diverge):
  $.SyntaxTokens[0].PartOfSpeech.Score:  expected 0.9999994039535522, got 1.0
  $.SyntaxTokens[2].PartOfSpeech.Score:  expected 0.9999998807907104, got 0.9999899864196777
  $.SyntaxTokens[6].PartOfSpeech.Score:  expected 0.9503836631774902, got 0.9852216839790344
  $.SyntaxTokens[8].PartOfSpeech.Score:  expected 1.0,                got 0.9999899864196777   <-- exact 1.0 lost
  $.SyntaxTokens[11].PartOfSpeech.Score: expected 0.9517213702201844, got 0.9638554453849792
  $.SyntaxTokens[15].PartOfSpeech.Score: expected 0.9910897016525269, got 1.0                 <-- exact 1.0 invented
  $.SyntaxTokens[33].PartOfSpeech.Score: expected 0.9870320558547974, got 1.0
  (same pattern on tokens 1, 4, 5, 10, 12, 22, 24, 27, 28, 29, 30, 34)

Cause 8 - comprehend-detect-suite-single-document#task#8, DetectToxicContent (every Label Name matches):
  $.ResultList[0].Labels[0].Score: expected 0.018200000748038292, got 0.013199998997151852
  $.ResultList[0].Labels[1].Score: expected 0.023900000378489494, got 0.011355931870639324
  $.ResultList[0].Labels[2].Score: expected 0.024800000712275505, got 0.011012658476829529
  $.ResultList[0].Labels[3].Score: expected 0.01860000006854534,  got 0.010377357713878155
  $.ResultList[0].Labels[4].Score: expected 0.06069999933242798,  got 0.010388349182903767   <-- most-toxic label flattened to the floor
  $.ResultList[0].Labels[5].Score: expected 0.0198999997228384,   got 0.011568627320230007
  $.ResultList[0].Labels[6].Score: expected 0.01080000028014183,  got 0.010287770070135593
  $.ResultList[0].Toxicity:        expected 0.02260000072419643,  got 0.011170098558068275   (~half)

Pooling signature across the bundle: the returned confidences come from a small recurring literal set (1.0, 0.9999899864196777, ~0.996, ~0.011-0.013) that appears across unrelated entities, tokens, labels, documents and operations, and the recorded ranking of siblings within a document is repeatedly inverted. Those are properties of the emulator's table, not of any submitted text.

## Steps to Reproduce
1. Clone the repo, boot the emulator from the checkout and replay the wire corpus (replay_wire_corpus). Fixtures comprehend-batch-detect-suite, comprehend-detect-entities-bytes-without-endpoint and comprehend-detect-suite-single-document replay with no blocked and no errored step; replay reports stub_path EMPTY and owned_by EMPTY for all eight steps below.
2. Cause 1: comprehend-batch-detect-suite step task#2 - BatchDetectEntities over the fixture's three-document TextList. Confirm HTTP 200, correct ResultList/Index/ErrorList and matching entity Type/Text/offsets, then read $.ResultList[2].Entities[0..1].Score: both diverge and the recorded ranking of the pair is reversed.
3. Cause 2: comprehend-detect-entities-bytes-without-endpoint step task#1 - DetectEntities with Bytes input and no EndpointArn. Read $.Entities[*].Score: the third entity comes back at ~0.72 against a recorded ~0.997, below a 0.8/0.9 keep gate.
4. Cause 3: comprehend-detect-suite-single-document step task#1 - DetectDominantLanguage. Read $.Languages[0].Score: ~0.99995 against a recorded ~0.988, with LanguageCode matching.
5. Cause 4: same fixture step task#2 - DetectEntities. Read all six $.Entities[*].Score: every one diverges while Type/Text/offsets match; the entity recorded at exactly 1.0 returns ~0.998 and two entities drop by ~0.17-0.18.
6. Cause 5: same fixture step task#4 - DetectPiiEntities. Read $.Entities[*].Score: the span recorded at ~0.952 returns ~0.992 and the recorded ~0.048-wide spread collapses to ~0.005.
7. Cause 6: same fixture step task#5 - DetectSentiment. Read all four $.SentimentScore members: the Sentiment enum matches but the dominant member is diluted ~0.058 and the Positive/Mixed residuals come back ~7x too large.
8. Cause 7: same fixture step task#6 - DetectSyntax. Read $.SyntaxTokens[*].PartOfSpeech.Score: 19 tokens diverge while every Text/TokenId/offset/Tag matches; exact 1.0 appears where the recording reports less and is lost where the recording reports 1.0, and only a few distinct literals are returned.
9. Cause 8: same fixture step task#8 - DetectToxicContent. Read $.ResultList[0].Labels[*].Score and $.ResultList[0].Toxicity: the seven labels collapse into a ~0.003-wide band around a floor constant (recorded spread ~0.0108..0.0607) and Toxicity returns ~0.0112 against a recorded ~0.0226.
10. After the fix, re-replay ALL EIGHT steps - comprehend-batch-detect-suite#task#2; comprehend-detect-entities-bytes-without-endpoint#task#1; comprehend-detect-suite-single-document#task#1, #task#2, #task#4, #task#5, #task#6, #task#8 - not only the representative task#2. Every Score / SentimentScore member / PartOfSpeech.Score / Labels[*].Score / Toxicity must match, with HTTP 200, no error, and the envelope and annotation identity unchanged.
