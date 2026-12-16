Issue-Source: trace-sweep-divergence
Issue-Trace: comprehend-batch-detect-suite
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: comprehend-batch-detect-suite comprehend-batch-key-phrases-whole-call-refusals comprehend-batch-syntax-whole-call-refusals comprehend-detect-suite-single-document
Issue-Shape-Id: com.amazonaws.comprehend#Comprehend_20171127
Issue-Key: comprehend|BatchDetectDominantLanguage|2xx->2xx|$.ResultList[*].Languages[*].Score
Issue-Key: comprehend|BatchDetectKeyPhrases|2xx->2xx|$.ResultList[*].KeyPhrases[*].Score
Issue-Key: comprehend|BatchDetectSentiment|2xx->2xx|$.ResultList[*].SentimentScore.Mixed
Issue-Key: comprehend|BatchDetectSentiment|2xx->2xx|$.ResultList[*].SentimentScore.Negative
Issue-Key: comprehend|BatchDetectSentiment|2xx->2xx|$.ResultList[*].SentimentScore.Neutral
Issue-Key: comprehend|BatchDetectSentiment|2xx->2xx|$.ResultList[*].SentimentScore.Positive
Issue-Key: comprehend|BatchDetectSyntax|2xx->2xx|$.ResultList[*].SyntaxTokens[*].PartOfSpeech.Score
Issue-Key: comprehend|BatchDetectKeyPhrases|2xx->2xx|$.ResultList[*].KeyPhrases[*]
Issue-Key: comprehend|BatchDetectKeyPhrases|2xx->2xx|$.ResultList[*].KeyPhrases[*].EndOffset
Issue-Key: comprehend|BatchDetectKeyPhrases|2xx->2xx|$.ResultList[*].KeyPhrases[*].Text
Issue-Key: comprehend|BatchDetectSyntax|2xx->2xx|$.ResultList[*].SyntaxTokens[*].PartOfSpeech.Tag
Issue-Key: comprehend|DetectTargetedSentiment|2xx->2xx|$.Entities[*].Mentions[*].BeginOffset
Issue-Key: comprehend|DetectTargetedSentiment|2xx->2xx|$.Entities[*].Mentions[*].EndOffset
Issue-Key: comprehend|DetectTargetedSentiment|2xx->2xx|$.Entities[*].Mentions[*].GroupScore
Issue-Key: comprehend|DetectTargetedSentiment|2xx->2xx|$.Entities[*].Mentions[*].MentionSentiment.SentimentScore.Negative
Issue-Key: comprehend|DetectTargetedSentiment|2xx->2xx|$.Entities[*].Mentions[*].MentionSentiment.SentimentScore.Neutral
Issue-Key: comprehend|DetectTargetedSentiment|2xx->2xx|$.Entities[*].Mentions[*].MentionSentiment.SentimentScore.Positive
Issue-Key: comprehend|DetectTargetedSentiment|2xx->2xx|$.Entities[*].Mentions[*].Score
Issue-Key: comprehend|DetectTargetedSentiment|2xx->2xx|$.Entities[*].Mentions[*].Text
Issue-Key: comprehend|DetectTargetedSentiment|2xx->2xx|$.Entities[*].Mentions[*].Type
Issue-Finder-Service: com.amazonaws.comprehend#Comprehend_20171127
Issue-Trace-Services: com.amazonaws.comprehend#Comprehend_20171127
Issue-Commit: 0689616f12f960ca28a9ed102d01917480141f60

# Comprehend BatchDetect fan-out and DetectTargetedSentiment synthesize annotations and confidences from a per-shape table instead of the submitted document (7 causes)

> _Note: this issue was identified against the code base at commit `0689616f12f960ca28a9ed102d01917480141f60`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchDetectDominantLanguage

## Description
SEVEN net-new root causes (seven distinct divergence clusters, every one reported with stub_path EMPTY and owned_by EMPTY) in the comprehend crate's synchronous in-process inference engine: the BatchDetect* fan-out analyzers (dominant language, key phrases, sentiment, syntax) and the single-document DetectTargetedSentiment analyzer. A fixer must close all SEVEN causes before submitting.

Shared fault: every one of these operations answers HTTP 200 with the correct envelope (ResultList/ErrorList present, per-document Index correct, no error code, no error message), but the ANALYSIS CONTENT inside the envelope is produced by a per-shape/per-type table and a length-based heuristic in the response builder rather than by analysing the document that was submitted. The symptom family is uniform: confidence members (DominantLanguage.Score, KeyPhrase.Score, SentimentScore.{Positive,Negative,Neutral,Mixed}, PartOfSpeechTag.Score, TargetedSentimentMention.Score/GroupScore and MentionSentiment.SentimentScore) collapse into narrow bands, re-use the SAME float literal across unrelated tokens, documents and operations, and invert the ordering AWS reports between siblings; and where the heuristic also decides WHAT was annotated it emits the wrong annotation outright (a part-of-speech Tag of PROPN where AWS reports NOUN, a key-phrase span that runs to the end of the document instead of the phrase boundary, a different targeted-sentiment mention for the same text).

PRIOR ART (named, NOT covering): 20261205T230044Z-comprehend-single-document-and-batch-inference-confidence-scores.md is OPEN and is the same component family, but its replay key binds only BatchDetectEntities / DetectEntities / DetectDominantLanguage / DetectPiiEntities / DetectSentiment / DetectSyntax / DetectToxicContent on comprehend-batch-detect-suite#task#2, comprehend-detect-entities-bytes-without-endpoint#task#1,#3 and comprehend-detect-suite-single-document#task#1,#2,#4,#5,#6,#8 - none of the seven clusters below is bound to it. 20261204T143807Z-comprehend-batchdetecttargetedsentiment-fan-out-returns-a-different-entity-set.md is OPEN and owns the BATCH targeted-sentiment step comprehend-batch-detect-suite#task#6; the SINGLE-DOCUMENT DetectTargetedSentiment step in cause 7 is a separate cluster it does not own. 20261210T023323Z-comprehend-detectkeyphrases-still-fills-keyphrase-score-from-a.md is OPEN and owns the single-document DetectKeyPhrases step; the two BatchDetectKeyPhrases clusters below are not owned by it. Replay reports owned_by EMPTY for all seven steps here.

Cause 1 of 7: BatchDetectDominantLanguage returns a language confidence that is not derived from each document - all three documents come back inside one narrow near-certain band. Fixture comprehend-batch-detect-suite, step task#1.
  AWS: Smithy: BatchDetectDominantLanguage(TextList required: CustomerInputStringList, sensitive) -> ResultList: ListOfDetectDominantLanguageResult (required) + ErrorList: BatchItemErrorList (required); errors BatchSizeLimitExceededException / InvalidRequestException / TextSizeLimitExceededException (400), InternalServerException (500). DominantLanguage = {LanguageCode (RFC 5646), Score 'The level of confidence that Amazon Comprehend has in the accuracy of the detection.'}. The batch form is a fan-out: document i's Languages[0].Score must be what single-document DetectDominantLanguage would report for that text, so a short or mixed-language document comes back measurably less confident than an unambiguous one.
  Emulator: every document's $.ResultList[*].Languages[0].Score diverges while every LanguageCode matches. The recording spreads the three documents over roughly 0.973..0.9994; the emulator returns all three inside a ~0.002-wide band at the top of the scale, raising the document the recording reports as the LEAST certain by ~0.027. The confidence is therefore a property of the shape, not of the document.
  Why: language-routing clients gate on Languages[0].Score (auto-translate above a threshold, otherwise queue for human review) and compare documents of one batch against each other. Overstating the weakest document's confidence is the unsafe direction: documents AWS holds for review are auto-processed, and no field in the response signals the substitution.
  Fix: the BatchDetectDominantLanguage handler's per-document language scorer in the comprehend crate - fan out to the same detector the single-document path uses and emit its confidence per document, instead of filling Score from a per-shape constant in the response builder.
  Traces: comprehend-batch-detect-suite#task#1.

Cause 2 of 7: BatchDetectKeyPhrases returns key-phrase confidences from a literal table, inverting which phrase of a document is the least trustworthy. Fixture comprehend-batch-detect-suite, step task#3.
  AWS: Smithy: BatchDetectKeyPhrases(TextList required, LanguageCode required) -> ResultList + ErrorList (both required); errors as in cause 1 plus UnsupportedLanguageException (400). KeyPhrase = {Score 'The level of confidence that Amazon Comprehend has in the accuracy of the detection.', Text @length min 1, BeginOffset, EndOffset}. Each phrase's Score is the extractor's own confidence for that phrase in that document, so phrases of one document carry mutually distinct confidences in a stable order.
  Emulator: six $.ResultList[*].KeyPhrases[*].Score values diverge across the three documents while every phrase Text and offset matches. The direction is not a uniform offset: the phrase the recording singles out as weak (~0.912, against siblings at 0.9999+) is returned near-certain, and a phrase the recording reports at 0.99995 is returned at ~0.952 - so within the same document the recorded ranking of 'most confident' and 'least confident' phrase is swapped. The returned values re-use the same handful of near-1.0 / ~0.95 literals that the syntax and single-document paths return.
  Why: key-phrase consumers threshold Score to decide what to index or surface and rank by it to pick the top phrases. A table-sourced confidence changes which phrases a document contributes and reverses which phrase is trusted.
  Fix: the BatchDetectKeyPhrases handler's phrase scorer - one confidence per extracted phrase, computed from that phrase's evidence in that document, shared with the single-document DetectKeyPhrases path.
  Traces: comprehend-batch-detect-suite#task#3.

Cause 3 of 7: BatchDetectSentiment returns a SentimentScore distribution whose SHAPE is wrong - the dominant member is diluted and mass is moved into members the recording reports as negligible. Fixture comprehend-batch-detect-suite, step task#4.
  AWS: Smithy: BatchDetectSentiment(TextList required, LanguageCode required) -> ResultList + ErrorList (both required); errors as in cause 2. SentimentScore = {Positive, Negative, Neutral, Mixed}, each 'The level of confidence that Amazon Comprehend has in the accuracy of its detection of the <SENTIMENT> sentiment'. The four members are ONE distribution per document, concentrated on the reported Sentiment, with residual members at mutually distinct magnitudes that can span several orders.
  Emulator: ALL TWELVE members (four per document, three documents) diverge while every document's Sentiment enum matches. On the first document the dominant member is diluted by roughly 0.36 and that mass reappears in a member the recording reports as negligible, inflating it by about two orders of magnitude; on the second document a residual member is returned roughly 475x its recorded magnitude; on the third the residual members move by one to two orders of magnitude in the opposite direction. So the distribution is not merely imprecise - its concentration and the relative ordering of its residuals are generated independently of the text.
  Why: clients branch on the whole distribution, not only on Sentiment: 'confident only above 0.99', 'ambiguous if a second sentiment exceeds 0.05', log-scale comparison of residuals. Diluting the dominant member flips a decisive verdict to ambiguous and inflating a residual raises an ambiguity flag AWS would not raise, per document of the batch.
  Fix: the BatchDetectSentiment handler's sentiment scorer - one normalised distribution per document computed from that document's text and concentrated on the reported Sentiment, with residuals derived from the text rather than from floor/epsilon constants.
  Traces: comprehend-batch-detect-suite#task#4.

Cause 4 of 7: BatchDetectSyntax fills PartOfSpeech.Score from a three-value literal set, so the tagger's per-token certainty is not reproduced and the same literal recurs across unrelated tokens and documents. Fixture comprehend-batch-detect-suite, step task#5.
  AWS: Smithy: BatchDetectSyntax(TextList required, LanguageCode required: SyntaxLanguageCode) -> ResultList + ErrorList (both required); errors as in cause 2. SyntaxToken = {TokenId, Text @length min 1, BeginOffset, EndOffset, PartOfSpeech: PartOfSpeechTag}; PartOfSpeechTag = {Tag: PartOfSpeechTagType, Score 'The confidence that Amazon Comprehend has that the part of speech was correctly identified'}. The score is the tagger's own per-token confidence, so exact full certainty (1.0) is a meaningful report and ambiguous tokens come back measurably lower.
  Emulator: seven tokens across the three documents diverge in $.ResultList[*].SyntaxTokens[*].PartOfSpeech.Score while every Text, TokenId, offset and Tag of this step matches. Tokens the recording reports at exactly 1.0 are returned just below it and tokens recorded just below 1.0 are returned at exactly 1.0 - and the returned values are drawn from a set of only three literals, the same literals appearing on unrelated tokens in different documents. The scorer is keyed on the shape, not on the token.
  Why: a client that ranks tokens by tagging confidence to build a review queue, or treats exact 1.0 as 'no need to check', gets a queue derived from the emulator's literal table rather than from the text.
  Fix: the shared part-of-speech scorer behind BatchDetectSyntax/DetectSyntax - emit the tagger's own confidence per token, preserving exact full certainty, and remove the near-1.0 literal fallback in the response builder.
  Traces: comprehend-batch-detect-suite#task#5.

Cause 5 of 7: BatchDetectKeyPhrases segments a long repetitive document by the document's end rather than by phrase boundaries - the first phrase's span runs to the document limit and the document's phrase COUNT differs. Fixture comprehend-batch-key-phrases-whole-call-refusals, step task#1.
  AWS: Smithy: BatchDetectKeyPhrases as in cause 2; KeyPhrase.Text is documented 'The text of a key noun phrase' with BeginOffset/EndOffset 'the zero-based offset from the beginning of the source text to the first/last character in the key phrase'. A phrase's span is therefore bounded by the phrase AWS actually extracted, which on a long document of repeated noun phrases ends at a phrase boundary strictly inside the document, and the number of KeyPhrases entries is the number of phrases extracted - not a function of the document's length.
  Emulator: for the long document of the batch the first key phrase comes back with EndOffset equal to the document's full length (5000) where the recording ends the phrase at 4949 - i.e. a phrase boundary ~51 characters earlier - and the corresponding Text spans the whole repeated run instead of the extracted phrase; the two sides also disagree on the document's second key phrase ($.ResultList[1].KeyPhrases[1] present on one side only), so the phrase COUNT for that document differs. The first document's phrase scores diverge in the same table-sourced way as cause 2 (a phrase recorded at 0.99991 returned at ~0.952). Hypothesis: the segmenter takes the span from the document bounds when a repeated phrase extends past its window, rather than closing the phrase at the last extracted token; neither the Smithy model nor the recording states the mechanism.
  Why: clients slice the source text with BeginOffset/EndOffset to highlight or redact phrases. A span that runs to the end of the document highlights text that is not part of the phrase, and a differing phrase count changes how many phrases a document contributes, so offset-based extraction validated on the emulator mis-slices against AWS.
  Fix: the BatchDetectKeyPhrases handler's segmenter plus its scorer - close each phrase at its own last token and report one entry per extracted phrase, independent of the document's length.
  Traces: comprehend-batch-key-phrases-whole-call-refusals#task#1.

Cause 6 of 7: BatchDetectSyntax mislabels common nouns as PROPN and reports exact full certainty for every token of the document. Fixture comprehend-batch-syntax-whole-call-refusals, step task#1.
  AWS: Smithy: BatchDetectSyntax as in cause 4; PartOfSpeechTag.Tag targets the PartOfSpeechTagType enum and 'identifies the part of speech that the token represents', with Score the tagger's confidence in that identification. The two members are consistent with each other: a token AWS tags with only ~0.55-0.75 confidence is a token whose part of speech is genuinely ambiguous, and NOUN vs PROPN is decided by the token's role in the sentence, not by its position in a list.
  Emulator: around a hundred keys diverge for this document. Every PartOfSpeech.Score is returned as exactly 1.0 or one of two near-1.0 literals, while the recording reports a broad spread from ~0.545 to ~0.978 - so the emulator claims certainty on precisely the tokens AWS reports as uncertain. On top of that, PartOfSpeech.Tag itself diverges on many tokens: tokens the recording tags NOUN come back as PROPN (tokens 6, 10, 13, 17, 18, 23, 24, 25, 28, 29, 33, 36, 40, 41, 44, 45, 46, 55, 57, 63, 67, 68, 69, 70 of the second document). So the wrong annotation is served with maximal confidence.
  Why: downstream grammar, indexing and entity-candidate logic branches on Tag (PROPN candidates become named-entity mentions, NOUN candidates do not), and treats 1.0 as 'no review needed'. A document whose common nouns are all promoted to proper nouns at full confidence yields a different candidate set from AWS for the same text, and nothing in the response marks it as a guess.
  Fix: the shared part-of-speech tagger and scorer behind BatchDetectSyntax/DetectSyntax - decide Tag from the token's syntactic context and emit the tagger's own confidence, instead of defaulting unmatched tokens to PROPN with a full-certainty literal.
  Traces: comprehend-batch-syntax-whole-call-refusals#task#1.

Cause 7 of 7: single-document DetectTargetedSentiment returns a different entity/mention set for the submitted text - wrong mention Text, wrong mention Type, wrong spans, and mention sentiment distributions from the table. Fixture comprehend-detect-suite-single-document, step task#7.
  AWS: Smithy: DetectTargetedSentiment(Text required: CustomerInputString @length min 1, sensitive; LanguageCode required) -> Entities: ListOfTargetedSentimentEntities; errors InvalidRequestException / TextSizeLimitExceededException / UnsupportedLanguageException (400), InternalServerException (500). TargetedSentimentMention = {Score 'Model confidence that the entity is relevant. Value range is zero to one', GroupScore 'The confidence that all the entities mentioned in the group relate to the same entity', Text 'The text in the document that identifies the entity', Type: TargetedSentimentEntityType, MentionSentiment, BeginOffset/EndOffset 'the offset into the document text where the mention begins/ends'}. Each mention therefore names a specific substring of the submitted text, at that substring's offsets, with the type and sentiment of that mention.
  Emulator: the entity list for the same document is a different list. For the third entity the recording reports the mention Text 'john.smith@example.com' with Type OTHER at offsets 196..218, while the emulator returns the mention Text 'Example Corp' with Type ORGANIZATION at offsets 150..162 - a different substring of the same document in that position - and the fourth and fifth entities' mention Text/Type/offsets diverge the same way. Alongside that, every mention's Score and MentionSentiment.SentimentScore members diverge (a mention recorded at 0.99995 returned at ~0.797; a neutral-dominated mention's residual Positive member returned at ~0.31 against a recorded ~1e-06), and a GroupScore the recording reports at 0.99996 is returned as exactly 1.0 - the same full-certainty literal the syntax path uses.
  Why: targeted-sentiment clients key on the mention's Text/offsets to attribute sentiment to a named target ('how do customers feel about <entity>'), so a mention list that names different substrings attributes sentiment to the wrong target and drops the entity AWS reports entirely; a GroupScore pinned to 1.0 also suppresses the co-reference uncertainty AWS exposes.
  Fix: the DetectTargetedSentiment handler's entity/mention extractor and its mention scorer - build the mention list from the submitted text (one mention per occurrence, with that occurrence's offsets and type, grouped by co-reference) and score each mention and its sentiment distribution from that mention, instead of emitting a table-driven list and constant confidences.
  Traces: comprehend-detect-suite-single-document#task#7.

In all seven causes the float literals, offsets and entity strings quoted under Evidence are THIS recording's values for ITS OWN input documents and are NOT themselves the requirement. The requirement is the convention: exactly one confidence per annotation, computed from that annotation in the document being reported on; identical between the BatchDetect* fan-out and the single-document Detect* path for the same text; a normalised SentimentScore concentrated on the reported Sentiment with per-document residuals; exact full certainty preserved only where the analyser is certain; phrase and mention spans closed at their own boundaries; part-of-speech Tag decided from syntactic context; and never a float literal that recurs across unrelated tokens, documents, members or operations, nor a value that inverts the ordering AWS reports between siblings. HTTP status 200, the absence of any error code or error message, and the ResultList/ErrorList/Index envelope are already correct and must stay correct.

## Evidence
All seven clusters: replay verdict 'mismatch', expected HTTP 200 and got HTTP 200, no error code and no error message involved, stub_path EMPTY and owned_by EMPTY. Cluster keys are service=comprehend|<operation>|status=200->200|keys=<members below>.

Cause 1 - comprehend-batch-detect-suite#task#1, BatchDetectDominantLanguage (all LanguageCode values match):
  $.ResultList[0].Languages[0].Score: expected 0.9994072318077089, got 0.9997373223304749
  $.ResultList[1].Languages[0].Score: expected 0.973076343536377,   got 0.9997750520706177   <-- weakest document raised ~0.027 into the near-certain band
  $.ResultList[2].Languages[0].Score: expected 0.9928982257843018,  got 0.9979028701782227
  -> recorded spread ~0.026 across the batch; returned spread ~0.002.

Cause 2 - comprehend-batch-detect-suite#task#3, BatchDetectKeyPhrases (all phrase Text/offsets match):
  $.ResultList[0].KeyPhrases[0].Score: expected 0.999966561794281,  got 0.9998992085456848
  $.ResultList[0].KeyPhrases[1].Score: expected 0.9999895691871644, got 0.9998672604560852
  $.ResultList[1].KeyPhrases[0].Score: expected 0.9998527765274048, got 0.9999434351921082
  $.ResultList[2].KeyPhrases[0].Score: expected 0.9999842643737792, got 0.9999426603317261
  $.ResultList[2].KeyPhrases[1].Score: expected 0.9115143418312072, got 0.9999070763587952  <-- recorded WEAK phrase returned near-certain
  $.ResultList[2].KeyPhrases[2].Score: expected 0.999948501586914,  got 0.952233076095581   <-- recorded near-certain phrase returned ~0.95
  -> within document 2 the recorded ranking of KeyPhrases[1] vs [2] is swapped.

Cause 3 - comprehend-batch-detect-suite#task#4, BatchDetectSentiment (every document's Sentiment enum matches; all 12 members diverge):
  doc0 Mixed:    expected 0.893014132976532,        got 0.5322549939155579      (dominant member diluted ~0.36)
  doc0 Neutral:  expected 0.0034317385870963335,    got 0.26545947790145874     (~77x the recorded mass)
  doc0 Positive: expected 0.1019948422908783,       got 0.20155544579029083
  doc0 Negative: expected 0.0015593204880133271,    got 0.0007301165605895221
  doc1 Negative: expected 0.9998328685760498,       got 0.9781676530838013
  doc1 Neutral:  expected 4.58155082014855e-05,     got 0.021805059164762497    (~476x)
  doc1 Positive: expected 7.088874554028735e-05,    got 1.5489227735088207e-05
  doc1 Mixed:    expected 5.03755800309591e-05,     got 1.1793676094384864e-05
  doc2 Neutral:  expected 0.9963847398757936,       got 0.9998676180839539
  doc2 Positive: expected 0.0027404760476201773,    got 5.315420276019722e-05   (~52x low)
  doc2 Negative: expected 0.0008524285512976348,    got 5.274427167023532e-05   (~16x low)
  doc2 Mixed:    expected 2.23561091843294e-05,     got 2.647422115842346e-05

Cause 4 - comprehend-batch-detect-suite#task#5, BatchDetectSyntax (every Text/TokenId/offset/Tag of this step matches):
  $.ResultList[0].SyntaxTokens[4].PartOfSpeech.Score: expected 0.9999988079071044, got 1.0
  $.ResultList[0].SyntaxTokens[7].PartOfSpeech.Score: expected 1.0,                got 0.9999899864196777
  $.ResultList[1].SyntaxTokens[1].PartOfSpeech.Score: expected 0.9999998807907104, got 0.9999899864196777
  $.ResultList[1].SyntaxTokens[3].PartOfSpeech.Score: expected 0.999995231628418,  got 0.9999970197677612
  $.ResultList[2].SyntaxTokens[1].PartOfSpeech.Score: expected 1.0,                got 0.9999970197677612
  $.ResultList[2].SyntaxTokens[2].PartOfSpeech.Score: expected 1.0,                got 0.9999899864196777
  $.ResultList[2].SyntaxTokens[3].PartOfSpeech.Score: expected 1.0,                got 0.9999899864196777
  -> only three distinct returned literals (1.0, 0.9999899864196777, 0.9999970197677612), re-used across unrelated tokens in different documents; exact 1.0 lost where recorded and invented where not.

Cause 5 - comprehend-batch-key-phrases-whole-call-refusals#task#1, BatchDetectKeyPhrases:
  $.ResultList[1].KeyPhrases[0].EndOffset: expected 4949, got 5000   <-- span extended to the document's full length
  $.ResultList[1].KeyPhrases[0].Text: value_mismatch - recorded phrase ends at the 4949 boundary, returned text spans the whole repeated 'river stone ...' run
  $.ResultList[1].KeyPhrases[0].Score: expected 0.8039007782936096, got 0.9999997615814209
  $.ResultList[1].KeyPhrases[1]: present on one side only -> the document's key-phrase COUNT differs
  $.ResultList[0].KeyPhrases[0].Score: expected 0.9999857544898988, got 0.999929666519165
  $.ResultList[0].KeyPhrases[1].Score: expected 0.9999053478240968, got 0.9521424174308777

Cause 6 - comprehend-batch-syntax-whole-call-refusals#task#1, BatchDetectSyntax (~100 diverging keys):
  $.ResultList[0].SyntaxTokens[0].PartOfSpeech.Score: expected 0.9574857354164124, got 1.0
  $.ResultList[0].SyntaxTokens[1].PartOfSpeech.Score: expected 0.999964475631714,  got 1.0
  $.ResultList[1].SyntaxTokens[0].PartOfSpeech.Score: expected 0.7270651459693909, got 0.9999979734420776
  $.ResultList[1].SyntaxTokens[1..70].PartOfSpeech.Score: recorded 0.5447..0.9776, every one returned as exactly 1.0
  $.ResultList[1].SyntaxTokens[6].PartOfSpeech.Tag:  expected 'NOUN', got 'PROPN'
  $.ResultList[1].SyntaxTokens[10].PartOfSpeech.Tag: expected 'NOUN', got 'PROPN'
  $.ResultList[1].SyntaxTokens[13].PartOfSpeech.Tag: expected 'NOUN', got 'PROPN'
  (same NOUN->PROPN substitution on tokens 17, 18, 23, 24, 25, 28, 29, 33, 36, 40, 41, 44, 45, 46, 55, 57, 63, 67, 68, 69, 70)

Cause 7 - comprehend-detect-suite-single-document#task#7, DetectTargetedSentiment:
  $.Entities[2].Mentions[0].Text:        expected 'john.smith@example.com', got 'Example Corp'
  $.Entities[2].Mentions[0].Type:        expected 'OTHER',                  got 'ORGANIZATION'
  $.Entities[2].Mentions[0].BeginOffset: expected 196, got 150
  $.Entities[2].Mentions[0].EndOffset:   expected 218, got 162
  $.Entities[2].Mentions[0].GroupScore:  expected 0.9999629855155944, got 1.0
  $.Entities[3].Mentions[0] and $.Entities[4].Mentions[0]: Text/Type/BeginOffset/EndOffset/Score all diverge the same way
  $.Entities[1].Mentions[0].Score:       expected 0.9999549984931946, got 0.7968154549598694
  $.Entities[0].Mentions[0].Score:       expected 0.9986129999160768, got 0.9581864476203918
  $.Entities[0].Mentions[0].MentionSentiment.SentimentScore.Neutral:  expected 0.9999979734420776, got 0.6901867985725403
  $.Entities[0].Mentions[0].MentionSentiment.SentimentScore.Positive: expected 9.999999974752427e-07, got 0.3097713887691498

Pooling signature across the bundle: the returned confidences are drawn from a small recurring literal set (1.0, 0.9999899864196777, 0.9999970197677612, ~0.952, ~0.869) that appears across unrelated tokens, phrases, documents and operations, and where the heuristic also chooses the annotation it defaults to PROPN / to the document's end offset / to a different mention. These are properties of the emulator's table, not of any submitted text.

## Steps to Reproduce
1. Clone the repo, boot the emulator from the checkout and replay the wire corpus (replay_wire_corpus). Fixtures comprehend-batch-detect-suite, comprehend-batch-key-phrases-whole-call-refusals, comprehend-batch-syntax-whole-call-refusals and comprehend-detect-suite-single-document all replay with no blocked and no errored step; replay reports stub_path EMPTY and owned_by EMPTY for all seven steps below.
2. Cause 1: comprehend-batch-detect-suite step task#1 - BatchDetectDominantLanguage over the fixture's three-document TextList. Confirm HTTP 200, three ResultList entries with correct Index, empty ErrorList and matching LanguageCode values. Read $.ResultList[*].Languages[0].Score: all three diverge and the document the recording reports at ~0.973 comes back at ~0.9998, collapsing the batch's spread.
3. Cause 2: same fixture step task#3 - BatchDetectKeyPhrases. Read $.ResultList[*].KeyPhrases[*].Score: six values diverge while every phrase Text/offset matches; check that document 2's recorded weak phrase (~0.912) is returned near-certain and its recorded near-certain phrase is returned ~0.952, i.e. the pair's order is swapped.
4. Cause 3: same fixture step task#4 - BatchDetectSentiment. Read all four $.ResultList[*].SentimentScore members for all three documents: every one of the twelve diverges while the Sentiment enums match; confirm the first document's dominant member is diluted ~0.36 with that mass reappearing in a recorded-negligible member, and the second document's residual member returned ~475x too large.
5. Cause 4: same fixture step task#5 - BatchDetectSyntax. Read $.ResultList[*].SyntaxTokens[*].PartOfSpeech.Score: seven tokens diverge while every Text/TokenId/offset/Tag matches; confirm only three distinct returned literals and that exact 1.0 appears where the recording reports less and is lost where the recording reports 1.0.
6. Cause 5: comprehend-batch-key-phrases-whole-call-refusals step task#1 - BatchDetectKeyPhrases over the long repetitive document. Read $.ResultList[1].KeyPhrases[0].EndOffset (5000 against a recorded 4949) and its Text (spans the whole repeated run), and confirm the document's KeyPhrases list length differs ($.ResultList[1].KeyPhrases[1]). Slice the submitted text with the returned offsets and confirm it is not the phrase.
7. Cause 6: comprehend-batch-syntax-whole-call-refusals step task#1 - BatchDetectSyntax. Read $.ResultList[1].SyntaxTokens[*].PartOfSpeech: every Score is 1.0 (or one of two near-1.0 literals) against a recorded 0.545..0.978 spread, and Tag is 'PROPN' on the ~24 tokens the recording tags 'NOUN'.
8. Cause 7: comprehend-detect-suite-single-document step task#7 - DetectTargetedSentiment. Read $.Entities[2..4].Mentions[0]: Text/Type/BeginOffset/EndOffset name a different substring of the same document ('Example Corp' ORGANIZATION at 150..162 against a recorded 'john.smith@example.com' OTHER at 196..218); read each mention's Score, GroupScore and MentionSentiment.SentimentScore and confirm the table-sourced values, including GroupScore returned as exactly 1.0.
9. After the fix, re-replay ALL SEVEN steps - comprehend-batch-detect-suite#task#1, #task#3, #task#4, #task#5; comprehend-batch-key-phrases-whole-call-refusals#task#1; comprehend-batch-syntax-whole-call-refusals#task#1; comprehend-detect-suite-single-document#task#7 - not only the representative task#1. Every Score / SentimentScore member / PartOfSpeech.{Tag,Score} / KeyPhrase span and count / targeted-sentiment mention must match, with HTTP 200, no error, and the envelope unchanged.
