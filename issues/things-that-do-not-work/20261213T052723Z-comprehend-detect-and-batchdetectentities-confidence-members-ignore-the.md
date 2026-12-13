Issue-Source: trace-sweep-divergence
Issue-Trace: comprehend-detect-suite-single-document
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: comprehend-detect-suite-single-document comprehend-detect-entities-bytes-without-endpoint comprehend-batch-detect-suite
Issue-Shape-Id: com.amazonaws.comprehend#Comprehend_20171127
Issue-Key: comprehend|DetectDominantLanguage|2xx->2xx|$.Languages[*].Score
Issue-Key: comprehend|DetectEntities|2xx->2xx|$.Entities[*].Score
Issue-Key: comprehend|DetectPiiEntities|2xx->2xx|$.Entities[*].Score
Issue-Key: comprehend|DetectSentiment|2xx->2xx|$.SentimentScore.Mixed
Issue-Key: comprehend|DetectSentiment|2xx->2xx|$.SentimentScore.Negative
Issue-Key: comprehend|DetectSentiment|2xx->2xx|$.SentimentScore.Neutral
Issue-Key: comprehend|DetectSentiment|2xx->2xx|$.SentimentScore.Positive
Issue-Key: comprehend|DetectSyntax|2xx->2xx|$.SyntaxTokens[*].PartOfSpeech.Score
Issue-Key: comprehend|DetectToxicContent|2xx->2xx|$.ResultList[*].Labels[*].Score
Issue-Key: comprehend|DetectToxicContent|2xx->2xx|$.ResultList[*].Toxicity
Issue-Key: comprehend|BatchDetectEntities|2xx->2xx|$.ResultList[*].Entities[*].Score
Issue-Finder-Service: com.amazonaws.comprehend#Comprehend_20171127
Issue-Trace-Services: com.amazonaws.comprehend#Comprehend_20171127
Issue-Commit: 0228b1da102430cf85c85d2758b14e496b64a690

# Comprehend Detect* and BatchDetectEntities confidence members ignore the submitted document (8 causes)

> _Note: this issue was identified against the code base at commit `0228b1da102430cf85c85d2758b14e496b64a690`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DetectDominantLanguage

## Description
EIGHT net-new root causes (eight distinct divergence clusters, every one reported by replay with stub_path EMPTY and owned_by EMPTY) in the comprehend crate's synchronous in-process inference engine. A fixer must close ALL EIGHT causes before submitting; they are bundled because they share one fault, not because they are one step.

Shared fault: each of these operations answers HTTP 200 with the correct envelope and the correct structural annotations (entity/phrase/token/label lists present, Index correct where applicable, Type/Tag/LanguageCode/Sentiment enums and - except where noted - Text and offsets all match the recording, no error code, no error message), but every CONFIDENCE member inside that envelope is produced by a per-shape/per-type lookup plus a length-or-index heuristic in the response builder instead of by the analyser that produced the annotation. The signature is uniform across the bundle: the returned floats are drawn from a small recurring pool (values such as exactly 1.0, ~0.99999, ~0.9965, ~0.9523, ~0.8694, ~0.0110) that reappears on unrelated entities, tokens, phrases, documents, members AND operations; they collapse the spread AWS reports between siblings of one response; and they invert the recorded ordering of which annotation is the most and the least trustworthy.

PRIOR ART (named, NOT covering). 20261205T230044Z-comprehend-single-document-and-batch-inference-confidence-scores.md is the same component family and binds exactly these ops/steps, but it is RESOLVED (listed under fixed), so it cannot own a failure: this replay reports owned_by EMPTY for all eight clusters below. Likewise resolved and not covering: 20261201T082840Z-comprehend-inference-confidences-are-synthesized-from-a-shared.md, 20261125T014337Z-comprehend-single-document-detect-confidence-scores-are-drawn.md, 20261113T194011Z-comprehend-single-document-detect-inference-synthesizes-ladder-constant.md. Still OPEN but binding DIFFERENT clusters: 20261212T191417Z-comprehend-batchdetect-fan-out-and-detecttargetedsentiment-synthesize-annotations.md owns BatchDetectDominantLanguage/BatchDetectKeyPhrases/BatchDetectSentiment/BatchDetectSyntax and single-document DetectTargetedSentiment; 20261204T143807Z-comprehend-batchdetecttargetedsentiment-fan-out-returns-a-different-entity-set.md owns comprehend-batch-detect-suite#task#6; 20261210T023323Z-comprehend-detectkeyphrases-still-fills-keyphrase-score-from-a.md owns single-document DetectKeyPhrases. None of them binds BatchDetectEntities, DetectEntities, DetectDominantLanguage, DetectPiiEntities, DetectSentiment, DetectSyntax or DetectToxicContent.

Cause 1 of 8: DetectDominantLanguage reports a language confidence that is a property of the response shape, not of the submitted text. Fixture comprehend-detect-suite-single-document, step task#1.
  AWS: Smithy: DetectDominantLanguage(Text required: CustomerInputString @length min 1, sensitive) -> Languages: ListOfDominantLanguages; errors InvalidRequestException / TextSizeLimitExceededException (400), InternalServerException (500). DominantLanguage = {LanguageCode (RFC 5646), Score 'The level of confidence that Amazon Comprehend has in the accuracy of the detection.'}. Score is therefore the detector's own certainty for THAT text: a short, mixed-language or code-switched document is reported measurably less certain than an unambiguous one.
  Emulator: $.Languages[0].Score diverges while LanguageCode matches - the recording reports a clearly sub-certain value for this document and the emulator returns a near-1.0 value from the same pool that its entity and syntax paths return, i.e. the confidence does not vary with the text.
  Why: language-routing clients gate on Languages[0].Score (auto-translate above a threshold, human review below it). Overstating certainty is the unsafe direction - documents AWS would hold for review are auto-processed, and nothing in the response marks the value as synthesized.
  Fix: the DetectDominantLanguage handler's language scorer in the comprehend crate - emit the detector's own per-document confidence instead of filling Score from a per-shape constant in the response builder.
  Traces: comprehend-detect-suite-single-document#task#1.

Cause 2 of 8: DetectEntities on plain text returns per-entity Scores from the pool, flattening and re-ordering which entity of the document is least trustworthy. Fixture comprehend-detect-suite-single-document, step task#2.
  AWS: Smithy: DetectEntities(Text: CustomerInputString sensitive, LanguageCode, EndpointArn, Bytes, DocumentReaderConfig) -> Entities: ListOfEntities (+DocumentMetadata/DocumentType/Blocks/Errors); errors InvalidRequestException / TextSizeLimitExceededException / UnsupportedLanguageException (400), ResourceUnavailableException (404), InternalServerException (500). Entity = {Score 'The level of confidence that Amazon Comprehend has in the accuracy of the detection.', Type: EntityType, Text @length min 1, BeginOffset, EndOffset}. One confidence per detected entity, derived from that mention's evidence, so entities of one document carry mutually distinct confidences in a stable order.
  Emulator: all six $.Entities[*].Score diverge while every Type, Text and offset matches. The deviation is not a uniform offset: entities the recording reports as near-certain come back in the low 0.8s and an entity recorded at exactly 1.0 comes back just below it, so within one document the recorded ranking of strongest/weakest entity is swapped; the returned values repeat literals this bundle's other operations also return.
  Why: entity consumers threshold Score to decide what to persist or redact and rank by it to pick the best mention per name. A pool-sourced confidence changes which entities a document contributes and reverses which mention is trusted.
  Fix: the DetectEntities handler's entity scorer - one confidence per detected mention computed from that mention in that document, shared with the BatchDetectEntities fan-out.
  Traces: comprehend-detect-suite-single-document#task#2.

Cause 3 of 8: DetectEntities over a Bytes document (no custom EndpointArn) scores the extracted entities from the same pool, so the semi-structured path diverges identically. Fixture comprehend-detect-entities-bytes-without-endpoint, step task#1 (same cluster also at step task#3).
  AWS: Smithy: DetectEntities as in cause 2, with Bytes: SemiStructuredDocumentBlob @length min 1 and DocumentReaderConfig; with no EndpointArn the built-in model is used and Entity.Score is still the detector's confidence for the mention extracted from the decoded document.
  Emulator: $.Entities[0..2].Score all diverge while the entity Type/Text/offsets, DocumentMetadata and DocumentType match. One entity the recording reports at ~0.997 is returned at ~0.716 - a ~0.28 collapse that moves it from 'persist' to 'discard' under any normal threshold - and the other two are nudged into the same near-1.0 band the text path uses.
  Why: byte/document-upload pipelines (the semi-structured path) are exactly the ones that gate extraction on Score before writing to a store; a confidence that is a function of the response shape rather than of the decoded page makes that gate meaningless and, in this direction, silently drops entities AWS reports confidently.
  Fix: the DetectEntities Bytes/DocumentReaderConfig path in the comprehend crate must route the decoded document through the same scorer as the text path, instead of filling Score from the shape table after extraction.
  Traces: comprehend-detect-entities-bytes-without-endpoint#task#1 (and #task#3 in the same cluster).

Cause 4 of 8: DetectPiiEntities reports PII detection confidence from the pool, understating and overstating individual findings. Fixture comprehend-detect-suite-single-document, step task#4.
  AWS: Smithy: DetectPiiEntities(Text required @length min 1, LanguageCode required) -> Entities: ListOfPiiEntities; errors InvalidRequestException / TextSizeLimitExceededException / UnsupportedLanguageException (400), InternalServerException (500). PiiEntity = {Score 'The level of confidence that Amazon Comprehend has in the accuracy of the detection.', Type: PiiEntityType, BeginOffset, EndOffset}. Each finding's Score is the PII detector's certainty about THAT span.
  Emulator: all three $.Entities[*].Score diverge while every Type and span matches. A finding the recording reports at ~0.952 is returned at ~0.992 and findings recorded near-certain are returned lower, so the ranking of which finding is weakest is inverted and the whole set is squeezed into one narrow band.
  Why: redaction and compliance pipelines mask only findings above a configured confidence and route the rest to review. Raising a weak finding over the threshold masks text AWS would not mask; lowering a strong one leaks PII that AWS reports confidently. Both verdicts are decided by the emulator's table rather than by the document.
  Fix: the DetectPiiEntities handler's PII scorer - emit the detector's own per-span confidence instead of a per-type constant.
  Traces: comprehend-detect-suite-single-document#task#4.

Cause 5 of 8: DetectSentiment returns a SentimentScore distribution whose concentration and residual ordering are generated independently of the text. Fixture comprehend-detect-suite-single-document, step task#5.
  AWS: Smithy: DetectSentiment(Text required: CustomerInputString sensitive, LanguageCode required) -> {Sentiment: SentimentType, SentimentScore}; errors as in cause 4. SentimentScore = {Positive, Negative, Neutral, Mixed}, each documented 'The level of confidence that Amazon Comprehend has in the accuracy of its detection of the <SENTIMENT> sentiment'. The four members are ONE distribution for the document, concentrated on the reported Sentiment, with residual members at mutually distinct magnitudes that can span several orders.
  Emulator: all four members diverge while the Sentiment enum matches. The dominant member is diluted by ~0.058 and that mass reappears in a residual member the recording reports as small, inflating it ~8x; another residual moves ~7x in the opposite direction. So the distribution's concentration, and the relative size of its residuals, are not derived from the text.
  Why: clients branch on the whole distribution, not only on Sentiment - 'decisive only above 0.99', 'ambiguous if a second sentiment exceeds 0.05', log-scale residual comparison. Diluting the dominant member flips a decisive verdict to ambiguous, and inflating a residual raises an ambiguity flag AWS would not raise.
  Fix: the DetectSentiment handler's sentiment scorer - one normalised distribution computed from the submitted text and concentrated on the reported Sentiment, with residuals derived from the text rather than from floor/epsilon constants; shared with the BatchDetectSentiment fan-out.
  Traces: comprehend-detect-suite-single-document#task#5.

Cause 6 of 8: DetectSyntax saturates PartOfSpeech.Score to exact full certainty or one of two near-1.0 literals, losing the tagger's per-token certainty. Fixture comprehend-detect-suite-single-document, step task#6.
  AWS: Smithy: DetectSyntax(Text required: CustomerInputString sensitive, LanguageCode required: SyntaxLanguageCode) -> SyntaxTokens: ListOfSyntaxTokens; errors as in cause 4. SyntaxToken = {TokenId, Text, BeginOffset, EndOffset, PartOfSpeech: PartOfSpeechTag}; PartOfSpeechTag = {Tag, Score 'The confidence that Amazon Comprehend has that the part of speech was correctly identified'}. Exact 1.0 is a meaningful report (the tagger IS certain) and ambiguous tokens come back measurably lower.
  Emulator: nineteen tokens diverge in $.SyntaxTokens[*].PartOfSpeech.Score while every Text, TokenId, offset and Tag matches. Tokens the recording reports below full certainty (down to ~0.95) are returned as exactly 1.0, and tokens recorded at exactly 1.0 are returned just below it; the returned values are drawn from a set of about three literals re-used across unrelated tokens - the same literals the BatchDetectSyntax path returns.
  Why: a client that ranks tokens by tagging confidence to build a review queue, or treats exact 1.0 as 'no check needed', gets a queue derived from the emulator's literal set instead of from the text, and loses the uncertainty AWS exposes on genuinely ambiguous tokens.
  Fix: the shared part-of-speech scorer behind DetectSyntax/BatchDetectSyntax - emit the tagger's own per-token confidence, preserving exact full certainty only where the tagger is certain, and remove the near-1.0 literal fallback in the response builder.
  Traces: comprehend-detect-suite-single-document#task#6.

Cause 7 of 8: DetectToxicContent returns per-label Scores and the segment's overall Toxicity from a near-floor constant band instead of measuring the segment. Fixture comprehend-detect-suite-single-document, step task#8.
  AWS: Smithy: DetectToxicContent(TextSegments required: ListOfTextSegments @length min 1, sensitive; LanguageCode required) -> ResultList: ListOfToxicLabels; errors as in cause 4. ToxicLabels = {Labels: ListOfToxicContent 'Array of toxic content types identified in the string', Toxicity 'Overall toxicity score for the string. Value range is zero to one, where one is the highest confidence'}; ToxicContent = {Name: ToxicContentType, Score 'Model confidence in the detected content type. Value range is zero to one'}. Each label's Score and the segment's Toxicity are measurements of that segment, so the labels of one segment differ from each other and Toxicity tracks the segment's strongest signals.
  Emulator: all seven $.ResultList[0].Labels[*].Score plus $.ResultList[0].Toxicity diverge while every label Name matches. The recording spreads the seven labels from ~0.011 to ~0.061; the emulator returns every one inside a ~0.003-wide band just above 0.010 and reports Toxicity at ~0.011 against a recorded ~0.023, so the label that stands out in the recording (~0.061, ~5x its siblings) is flattened to the floor and the overall score no longer reflects it.
  Why: moderation clients compare per-label Scores against per-category thresholds and gate on Toxicity. Flattening every label to a floor constant makes the strongest category indistinguishable from the weakest and suppresses the overall score, so content AWS flags passes the emulator's moderation gate unflagged.
  Fix: the DetectToxicContent handler's per-segment toxicity scorer - compute one Score per detected ToxicContent and the segment's Toxicity from the segment's own text, instead of emitting a per-type constant band from the response builder.
  Traces: comprehend-detect-suite-single-document#task#8.

Cause 8 of 8: the BatchDetectEntities fan-out scores a document's entities differently from the single-document path and from the recording. Fixture comprehend-batch-detect-suite, step task#2.
  AWS: Smithy: BatchDetectEntities(TextList required: CustomerInputStringList @length min 1, sensitive; LanguageCode required) -> ResultList: ListOfDetectEntitiesResult (required) + ErrorList: BatchItemErrorList (required); errors BatchSizeLimitExceededException / InvalidRequestException / TextSizeLimitExceededException / UnsupportedLanguageException (400), InternalServerException (500). BatchDetectEntitiesItemResult = {Index 'zero-based index of the document in the input list', Entities 'one for each entity detected in the document'}. The batch form is a fan-out: document i's Entity[j].Score must be what single-document DetectEntities would report for the same text.
  Emulator: $.ResultList[2].Entities[0].Score and [1].Score diverge while the Index values, ErrorList and every entity Type/Text/offset match - and they diverge in OPPOSITE directions within the same document (one raised, one lowered), so the recorded ordering of the two mentions is swapped. The values again come from the shared pool rather than from the document.
  Why: batch callers compare the entities of one document against each other and against the single-document path to pick the best mention and to threshold. A fan-out whose confidences disagree with its own single-document analyser for identical text makes the batch and non-batch APIs non-interchangeable, which is the one invariant batch callers rely on.
  Fix: the BatchDetectEntities handler must fan out to the same entity scorer the DetectEntities handler uses and emit its per-mention confidence per document, instead of filling ResultList[*].Entities[*].Score from the per-shape table.
  Traces: comprehend-batch-detect-suite#task#2.

In all eight causes the float literals quoted under Evidence are THIS recording's values for ITS OWN input documents and are NOT themselves the requirement. The requirement is the convention: exactly one confidence per annotation, computed from that annotation in the document being reported on; identical between the BatchDetect* fan-out and the single-document Detect* path for the same text; a normalised SentimentScore concentrated on the reported Sentiment with text-derived residuals; per-label toxicity Scores and a segment Toxicity that track the segment; exact full certainty preserved only where the analyser is certain; and never a float literal that recurs across unrelated entities, tokens, labels, documents, members or operations, nor a value that inverts the ordering AWS reports between siblings. HTTP status 200, the absence of any error code or error message, and the Entities/Languages/SyntaxTokens/ResultList/ErrorList/Index envelope are already correct and must stay correct.

## Evidence
All eight clusters: replay verdict 'mismatch', expected HTTP 200 and got HTTP 200, no error code and no error message involved, stub_path EMPTY and owned_by EMPTY. Cluster keys are service=comprehend|<operation>|status=200->200|keys=<members below>.

Cause 1 - comprehend-detect-suite-single-document#task#1, DetectDominantLanguage (LanguageCode matches):
  $.Languages[0].Score: expected 0.9877879619598388, got 0.9999450445175171

Cause 2 - comprehend-detect-suite-single-document#task#2, DetectEntities (all Type/Text/offsets match):
  $.Entities[0].Score: expected 0.9613922834396362, got 0.9965139031410217
  $.Entities[1].Score: expected 1.0,                got 0.9978833794593811   <-- recorded exact full certainty lost
  $.Entities[2].Score: expected 0.998832941055298,  got 0.8286880850791931   <-- near-certain entity returned ~0.83
  $.Entities[3].Score: expected 0.990321397781372,  got 0.8113778233528137
  $.Entities[4].Score: expected 0.9989029169082642, got 0.9967604875564575
  $.Entities[5].Score: expected 0.992952287197113,  got 0.9987515807151794
  -> recorded weakest entity ([0], 0.961) returned as one of the strongest; recorded strong entities ([2],[3]) returned weakest: the ranking is inverted.

Cause 3 - comprehend-detect-entities-bytes-without-endpoint#task#1 (cluster also covers #task#3), DetectEntities over Bytes:
  $.Entities[0].Score: expected 0.999344766139984,  got 0.9956933259963989
  $.Entities[1].Score: expected 0.998554527759552,  got 0.9965165257453918
  $.Entities[2].Score: expected 0.9968968629837036, got 0.715781033039093    <-- ~0.28 collapse

Cause 4 - comprehend-detect-suite-single-document#task#4, DetectPiiEntities (all Type/spans match):
  $.Entities[0].Score: expected 0.9992809891700744, got 0.9941666722297668
  $.Entities[1].Score: expected 0.9519889950752258, got 0.9924736618995667   <-- recorded weakest finding raised ~0.04 into the near-certain band
  $.Entities[2].Score: expected 0.9999270439147948, got 0.9978617429733276

Cause 5 - comprehend-detect-suite-single-document#task#5, DetectSentiment (Sentiment enum matches; all four members diverge):
  Neutral:  expected 0.9914856553077698,      got 0.9334826469421387      (dominant member diluted ~0.058)
  Positive: expected 0.008444002829492092,    got 0.06640077382326126     (~7.9x the recorded mass)
  Mixed:    expected 7.401431048492668e-06,   got 5.1076091040158644e-05  (~6.9x)
  Negative: expected 6.294498598435894e-05,   got 6.54807809041813e-05

Cause 6 - comprehend-detect-suite-single-document#task#6, DetectSyntax (every Text/TokenId/offset/Tag matches; 19 tokens diverge):
  $.SyntaxTokens[0].PartOfSpeech.Score:  expected 0.9999994039535522, got 1.0
  $.SyntaxTokens[2].PartOfSpeech.Score:  expected 0.9999998807907104, got 0.9999899864196777
  $.SyntaxTokens[6].PartOfSpeech.Score:  expected 0.9503836631774902, got 0.9852216839790344
  $.SyntaxTokens[8].PartOfSpeech.Score:  expected 1.0,                got 0.9999899864196777   <-- recorded exact 1.0 lost
  $.SyntaxTokens[11].PartOfSpeech.Score: expected 0.9517213702201844, got 0.9638554453849792
  $.SyntaxTokens[15].PartOfSpeech.Score: expected 0.9910897016525269, got 1.0                 <-- certainty invented
  $.SyntaxTokens[33].PartOfSpeech.Score: expected 0.9870320558547974, got 1.0
  (same pattern on tokens 1, 4, 5, 10, 12, 22, 24, 27, 28, 29, 30, 34)
  -> returned values drawn from ~3 literals (1.0, 0.9999899864196777, 0.9999970197677612) re-used across unrelated tokens.

Cause 7 - comprehend-detect-suite-single-document#task#8, DetectToxicContent (all label Name values match):
  $.ResultList[0].Labels[0].Score: expected 0.018200000748038292,  got 0.013199998997151852
  $.ResultList[0].Labels[1].Score: expected 0.023900000378489494,  got 0.011355931870639324
  $.ResultList[0].Labels[2].Score: expected 0.024800000712275505,  got 0.011012658476829529
  $.ResultList[0].Labels[3].Score: expected 0.01860000006854534,   got 0.010377357713878155
  $.ResultList[0].Labels[4].Score: expected 0.06069999933242798,   got 0.010388349182903767  <-- strongest recorded label flattened to the floor
  $.ResultList[0].Labels[5].Score: expected 0.0198999997228384,    got 0.011568627320230007
  $.ResultList[0].Labels[6].Score: expected 0.01080000028014183,   got 0.010287770070135593
  $.ResultList[0].Toxicity:        expected 0.02260000072419643,   got 0.011170098558068275
  -> recorded spread ~0.011..0.061; returned spread ~0.0103..0.0132 (a ~0.003-wide band).

Cause 8 - comprehend-batch-detect-suite#task#2, BatchDetectEntities (Index values, ErrorList and all entity Type/Text/offsets match):
  $.ResultList[2].Entities[0].Score: expected 0.9917884469032288, got 0.9942507743835449  (raised)
  $.ResultList[2].Entities[1].Score: expected 0.9983819723129272, got 0.9964632391929626  (lowered)
  -> opposite directions inside one document, so the recorded ordering of the two mentions is swapped.

Pooling signature across the bundle: the returned confidences are drawn from a small recurring set (1.0, 0.9999899864196777, 0.9999970197677612, ~0.9965/0.9978, ~0.952, ~0.869, ~0.0110) that appears across unrelated entities, tokens, labels, documents and operations - properties of the emulator's table, not of any submitted text.

## Steps to Reproduce
1. Clone the repo, boot the emulator from the checkout and replay the wire corpus (replay_wire_corpus). Fixtures comprehend-detect-suite-single-document, comprehend-detect-entities-bytes-without-endpoint and comprehend-batch-detect-suite all replay with no blocked and no errored step; replay reports stub_path EMPTY and owned_by EMPTY for all eight steps below.
2. Cause 1: comprehend-detect-suite-single-document step task#1 - DetectDominantLanguage over the fixture's document. Confirm HTTP 200 and a matching LanguageCode, then read $.Languages[0].Score: it comes back near 1.0 against a recording that reports the document as clearly sub-certain.
3. Cause 2: same fixture step task#2 - DetectEntities over the plain-text document. Confirm every entity Type/Text/BeginOffset/EndOffset matches, then read all six $.Entities[*].Score: every one diverges, the entity recorded at exactly 1.0 is returned below it, and the entities the recording reports as strong come back weakest - i.e. the ranking is inverted.
4. Cause 3: comprehend-detect-entities-bytes-without-endpoint step task#1 (and #task#3) - DetectEntities with Bytes and no EndpointArn. Confirm DocumentMetadata/DocumentType and all entity Type/Text/offsets match, then read $.Entities[2].Score: ~0.716 against a recorded ~0.997.
5. Cause 4: comprehend-detect-suite-single-document step task#4 - DetectPiiEntities. Confirm every PII Type and span matches, then read all three $.Entities[*].Score and check that the finding recorded at ~0.952 is returned at ~0.992, collapsing the set into one band.
6. Cause 5: same fixture step task#5 - DetectSentiment. Confirm the Sentiment enum matches, then read all four $.SentimentScore members: every one diverges, the dominant member is diluted by ~0.058 and that mass reappears in Positive (~8x the recorded value).
7. Cause 6: same fixture step task#6 - DetectSyntax. Confirm every token Text/TokenId/offset/Tag matches, then read $.SyntaxTokens[*].PartOfSpeech.Score: 19 tokens diverge, exact 1.0 appears where the recording reports less and is lost where the recording reports 1.0, and only about three distinct literals are ever returned.
8. Cause 7: same fixture step task#8 - DetectToxicContent. Confirm every $.ResultList[0].Labels[*].Name matches, then read the seven label Scores and $.ResultList[0].Toxicity: all eight values sit in a ~0.003-wide band just above 0.010, flattening the label the recording reports at ~0.061 and halving the overall Toxicity.
9. Cause 8: comprehend-batch-detect-suite step task#2 - BatchDetectEntities over the fixture's TextList. Confirm HTTP 200, correct Index values, empty ErrorList and matching entity Type/Text/offsets, then read $.ResultList[2].Entities[0].Score and [1].Score: they move in opposite directions and swap the recorded ordering. Call single-document DetectEntities with the same text and confirm the fan-out does not agree with it either.
10. After the fix, re-replay ALL EIGHT steps - comprehend-detect-suite-single-document#task#1, #task#2, #task#4, #task#5, #task#6, #task#8; comprehend-detect-entities-bytes-without-endpoint#task#1 (and #task#3); comprehend-batch-detect-suite#task#2 - not only the representative task#1. Every Score / SentimentScore member / PartOfSpeech.Score / ToxicContent.Score / Toxicity must match, with HTTP 200, no error, and the envelope, enums, texts and offsets unchanged.
