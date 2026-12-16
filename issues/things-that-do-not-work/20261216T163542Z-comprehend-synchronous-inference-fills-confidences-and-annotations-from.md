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
Issue-Key: comprehend|BatchDetectTargetedSentiment|2xx->2xx|$.ResultList[*].Entities[*].Mentions[*].GroupScore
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
Issue-Related: 20261215T021913Z-comprehend-batchdetecttargetedsentiment-fan-out-returns-a-different-entity.md
Issue-Finder-Service: com.amazonaws.comprehend#Comprehend_20171127
Issue-Trace-Services: com.amazonaws.comprehend#Comprehend_20171127
Issue-Commit: ec5be8515ade93563ce00b58a9aa1b0e1b326973

# Comprehend synchronous inference fills confidences and annotations from per-shape tables instead of the submitted document (8 causes)

> _Note: this issue was identified against the code base at commit `ec5be8515ade93563ce00b58a9aa1b0e1b326973`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchDetectDominantLanguage

## Description
EIGHT net-new root causes in the comprehend crate's synchronous (non-job) inference paths, each one its own replay divergence cluster reported with stub_path EMPTY and owned_by EMPTY. All eight share one fault: every confidence member - and, where the heuristic also decides WHAT was annotated, the annotation itself - is produced from a per-shape literal table / token heuristic rather than computed from the document that was submitted, and the response is served with HTTP 200 so no client can tell. A fixer must close all EIGHT causes below before submitting.

Cause 1 of 8 - BatchDetectDominantLanguage: per-document language confidence does not vary with the document. Fixture comprehend-batch-detect-suite, step task#1.
  AWS: Smithy: BatchDetectDominantLanguage(TextList required: CustomerInputStringList, @length min 1, sensitive) -> ResultList: ListOfDetectDominantLanguageResult (required) + ErrorList: BatchItemErrorList (required); errors BatchSizeLimitExceededException/InvalidRequestException/TextSizeLimitExceededException (400), InternalServerException (500). DominantLanguage.Score is documented 'The level of confidence that Amazon Comprehend has in the accuracy of the detection', so it is a property of THAT document's identification: the batch form is a fan-out, so entry i must carry what single-document DetectDominantLanguage would report for TextList[i].
  Emulator: HTTP 200 and the ResultList/ErrorList/Index envelope are correct, but every $.ResultList[i].Languages[0].Score lands in one narrow band regardless of the document (0.9997373223304749 / 0.9997750520706177 / 0.9979028701782227 for the three documents) where the recording spreads them per document, including a markedly lower-confidence identification (0.973076343536377) that the emulator returns as near-certain.
  Why: a client that thresholds on Score to decide whether a language identification is trustworthy (route for translation, or fall back to a default locale) never sees a low-confidence identification, so the low-confidence branch of its logic is never exercised against the emulator and ships untested.
  Fix: the BatchDetectDominantLanguage handler's language-identification scorer in the comprehend crate - derive Score from the identification performed on TextList[i], via the same analyzer the single-document path uses.
  Traces: comprehend-batch-detect-suite#task#1.

Cause 2 of 8 - BatchDetectKeyPhrases: key-phrase confidence drawn from a shared near-1.0 pool. Fixture comprehend-batch-detect-suite, step task#3.
  AWS: Smithy: BatchDetectKeyPhrases(TextList required, LanguageCode required) -> ResultList: ListOfDetectKeyPhrasesResult (required) + ErrorList (required); errors BatchSizeLimitExceededException/InvalidRequestException/TextSizeLimitExceededException/UnsupportedLanguageException (400), InternalServerException (500). KeyPhrase.Score is 'The level of confidence that Amazon Comprehend has in the accuracy of the detection' for that phrase, so it varies per extracted phrase.
  Emulator: HTTP 200 with the right phrase set, but all six diverging $.ResultList[*].KeyPhrases[*].Score values come back inside a single 0.9993..0.9998 band. The recording contains a genuinely weaker phrase at 0.9115143418312072, which the emulator returns as 0.9996064901351929 - i.e. the weakest phrase in the batch is reported as one of the strongest.
  Why: key-phrase pipelines rank and cut phrases by Score; a flat pool makes every phrase look equally certain, so relevance ranking and any confidence cut-off validated against the emulator behaves differently against AWS.
  Fix: the BatchDetectKeyPhrases handler's key-phrase scorer in the comprehend crate - score each phrase from its own extraction, not from a shared constant pool.
  Traces: comprehend-batch-detect-suite#task#3.

Cause 3 of 8 - BatchDetectSentiment: SentimentScore distribution is not computed from the document. Fixture comprehend-batch-detect-suite, step task#4.
  AWS: Smithy: BatchDetectSentiment(TextList required, LanguageCode required) -> ResultList: ListOfDetectSentimentResult (required) + ErrorList (required); SentimentScore = {Positive, Negative, Neutral, Mixed}, each documented as 'The level of confidence that Amazon Comprehend has in the accuracy of its detection of the <X> sentiment'. The four members are that document's confidence distribution over the sentiment classes.
  Emulator: HTTP 200 and the Sentiment label itself matches, but all twelve SentimentScore members across the three documents diverge, and the divergence is structural rather than numeric noise: a document the recording scores as strongly MIXED (Mixed 0.893014132976532, Neutral 0.0034317385870963335) is returned with Mixed 0.5322549939155579 and Neutral 0.26545947790145874, i.e. the probability mass is redistributed toward Neutral; a strongly negative document recorded at Negative 0.9998328685760498 / Neutral 4.58155082014855e-05 comes back at Negative 0.9781676530838013 / Neutral 0.021805059164762497. The emulator's residual mass is parked on Neutral in every document instead of following the text.
  Why: clients branch on the margin between the top two SentimentScore members (escalate only when the winning class is confidently ahead). A redistributed distribution changes that margin, so escalation thresholds tuned against the emulator misfire against AWS - with HTTP 200 and a correct-looking Sentiment label hiding it.
  Fix: the BatchDetectSentiment handler's sentiment scorer in the comprehend crate - emit a distribution computed from the document (summing to 1 across the four classes) instead of a label plus a fixed residual layout.
  Traces: comprehend-batch-detect-suite#task#4.

Cause 4 of 8 - BatchDetectSyntax: PartOfSpeech.Score pinned to a three-value literal set. Fixture comprehend-batch-detect-suite, step task#5.
  AWS: Smithy: BatchDetectSyntax(TextList required, LanguageCode: SyntaxLanguageCode required) -> ResultList: ListOfDetectSyntaxResult (required) + ErrorList (required). PartOfSpeechTag = {Tag: PartOfSpeechTagType, Score 'The confidence that Amazon Comprehend has that the part of speech was correctly identified'} - one SyntaxToken per word, each with its own tagging confidence.
  Emulator: HTTP 200 with a correct token/offset list, but every diverging $.ResultList[*].SyntaxTokens[*].PartOfSpeech.Score is one of exactly three literals - 1.0, 0.9999899864196777, 0.9999970197677612 - reused across unrelated tokens and documents, where the recording gives each token its own value (0.9999988079071044, 0.999995231628418, ...). The returned value tracks the emulator's tag table, not the token.
  Why: a consumer that drops low-confidence tags before building a dependency or chunking layer sees every tag as certain, so its filtering path never runs against the emulator.
  Fix: the BatchDetectSyntax handler's part-of-speech scorer in the comprehend crate - compute Score per token from the tagging decision for that token.
  Traces: comprehend-batch-detect-suite#task#5.

Cause 5 of 8 - BatchDetectTargetedSentiment: wrong mention, extra co-reference group and inverted mention sentiment. Fixture comprehend-batch-detect-suite, step task#6.
  AWS: Smithy: BatchDetectTargetedSentiment(TextList required, LanguageCode required) -> ResultList: ListOfDetectTargetedSentimentResult (required) + ErrorList (required). TargetedSentimentEntity = {DescriptiveMentionIndex 'One or more index into the Mentions array that provides the best name for the entity group', Mentions 'An array of mentions of the entity in the document. The array represents a co-reference group'}; TargetedSentimentMention = {Score 'Model confidence that the entity is relevant', GroupScore 'The confidence that all the entities mentioned in the group relate to the same entity', Text 'The text in the document that identifies the entity', Type: TargetedSentimentEntityType, MentionSentiment, BeginOffset/EndOffset 'the offset into the document text where the mention begins/ends'}. Each mention therefore names one specific substring of the submitted document, at that substring's offsets, with that mention's own type and sentiment, one co-reference group per entity.
  Emulator: HTTP 200, envelope correct, 38 keys diverge, and three things go wrong together: (a) the group's mention names a different substring - the first document's first entity comes back as Text 'flight' / Type OTHER at offsets 4..10 where the recording reports Text 'staff' / Type PERSON at 31..36; (b) the entity COUNT differs because the recorded entity is additionally emitted as its own extra group ($.ResultList[0].Entities[1], $.ResultList[1].Entities[2] exist on the emulator side only), so one entity is split across two co-reference groups; (c) MentionSentiment is inverted or flattened - a mention recorded POSITIVE (Positive 1.0) comes back NEGATIVE with Negative 0.9888158440589905, a mention recorded NEUTRAL comes back NEGATIVE - while Score/GroupScore come from the same pooled literals (a mention recorded at 0.9999759793281556 returns 0.3800559639930725).
  Why: targeted sentiment is consumed by target: clients key on the mention Text/offsets to attribute an opinion to a named entity and on DescriptiveMentionIndex/GroupScore to name the group. A different substring attributes the opinion to the wrong target, an extra group double-counts one entity, and an inverted MentionSentiment reports the opposite opinion.
  Fix: the BatchDetectTargetedSentiment handler's entity/mention extractor, co-reference grouper and mention scorer in the comprehend crate - fan out to the same analyzer the single-document path uses and read mentions off the submitted text.
  Traces: comprehend-batch-detect-suite#task#6. PRIOR ART (named, NOT covering): the OPEN issue 20261215T021913Z-comprehend-batchdetecttargetedsentiment-fan-out-returns-a-different-entity.md describes this operation, but replay still reports owned_by EMPTY for this cluster, so its replay key is not carried by that issue and the cause is re-filed here; 20261204T143807Z-...-returns-a-different-entity-set.md and 20261212T191417Z-comprehend-batchdetect-fan-out-and-detecttargetedsentiment-synthesize-annotations.md are RESOLVED and cover nothing.

Cause 6 of 8 - BatchDetectKeyPhrases over a long document: the segmenter returns one phrase spanning the whole document. Fixture comprehend-batch-key-phrases-whole-call-refusals, step task#1.
  AWS: Smithy: KeyPhrase = {Score, Text 'The text of a key noun phrase' (@length min 1), BeginOffset 'zero-based offset ... to the first character in the key phrase', EndOffset 'zero-based offset ... to the last character in the key phrase'}. A key phrase is a NOUN PHRASE, so a long document yields several bounded phrases whose offsets stop at phrase boundaries, never one phrase covering the input end to end.
  Emulator: HTTP 200, but for the long second document the first phrase is returned with EndOffset 5000 - the full document length - where the recording ends that phrase at 4949, its Text is correspondingly the entire repeated-token run instead of the recorded phrase, and the following phrase the recording reports ($.ResultList[1].KeyPhrases[1]) does not line up. Scores on the short document are again drawn from the near-1.0 pool (0.9993250370025635 / 0.9997495412826538 against recorded 0.9999857544898988 / 0.9999053478240968).
  Why: a client that slices the source text with BeginOffset/EndOffset to highlight phrases gets one highlight covering the whole document, and any per-phrase aggregation (counts, dedup, ranking) collapses to a single bucket.
  Fix: the BatchDetectKeyPhrases handler's phrase segmenter in the comprehend crate - bound each phrase at its noun-phrase boundary and emit the full phrase list, rather than letting the last phrase run to the end of the input; plus the same per-phrase scorer as Cause 2.
  Traces: comprehend-batch-key-phrases-whole-call-refusals#task#1.

Cause 7 of 8 - BatchDetectSyntax over a long document: Score pinned to 1.0 and nouns mis-tagged PROPN. Fixture comprehend-batch-syntax-whole-call-refusals, step task#1.
  AWS: Smithy: PartOfSpeechTag = {Tag: PartOfSpeechTagType enum, Score}. Tag must be the part of speech of that token - a lowercase common noun is NOUN, PROPN is reserved for proper nouns - and Score is the confidence in THAT tagging decision, which for ambiguous tokens is well below 1.
  Emulator: HTTP 200, but essentially every token of the long document comes back with PartOfSpeech.Score exactly 1.0 where the recording reports ordinary ambiguity (0.7270651459693909, 0.6122575402259827, 0.544773519039154, ...), and a run of tokens the recording tags NOUN is returned as PROPN (tokens 6, 10, 13, 17, 18, 23, 24, 25, 28, 29, 33, 36, 40, 41, 44, 45, 46, 55, 57, 63, 67, 68, 69, 70 of result 1). So the emulator both over-states certainty and mis-classifies the tag it is certain about.
  Why: a consumer extracting proper nouns by filtering Tag == PROPN picks up common nouns, and because Score is 1.0 there is no confidence signal left to filter them back out - the failure is silent and served with HTTP 200.
  Fix: the BatchDetectSyntax handler's tagger and its scorer in the comprehend crate - classify NOUN vs PROPN from the token (capitalisation/lexicon) and emit the tagger's real confidence instead of 1.0.
  Traces: comprehend-batch-syntax-whole-call-refusals#task#1.

Cause 8 of 8 - DetectTargetedSentiment (single document): mention spans shifted and mention sentiment flattened. Fixture comprehend-detect-suite-single-document, step task#7.
  AWS: Smithy: DetectTargetedSentiment(Text required: CustomerInputString @length min 1, sensitive; LanguageCode required) -> Entities: ListOfTargetedSentimentEntities; errors InvalidRequestException/TextSizeLimitExceededException/UnsupportedLanguageException (400), InternalServerException (500). Same member contract as Cause 5: each mention's Text/BeginOffset/EndOffset must name the substring of the submitted Text it was found at, and MentionSentiment/Score/GroupScore must be computed for that mention.
  Emulator: HTTP 200, but 36 keys diverge: Entities[2..4] mentions name different substrings at different offsets (Entities[2].Mentions[0] at 150..162 where the recording reports 196..218, with a different Text and Type), GroupScore is pinned near the top of the range (0.9998584389686584 / 0.9997559189796448 against recorded 1.0) and MentionSentiment.SentimentScore is flattened toward a fixed layout (a mention recorded Neutral 0.9999979734420776 / Positive 9.999999974752427e-07 returns Neutral 0.6901867985725403 / Positive 0.3097713887691498), while Score comes from the same pool (0.9986129999160768 -> 0.9581864476203918, 0.9999549984931946 -> 0.7968154549598694).
  Why: as in Cause 5, the opinion is attributed to the wrong span of the document, and the flattened distribution destroys the confidence margin clients use to accept a target's sentiment.
  Fix: the DetectTargetedSentiment handler's mention extractor and mention scorer in the comprehend crate - locate mentions in the submitted Text and score each mention from its own context. Fixing this and Cause 5 in one analyzer is the intended shape.
  Traces: comprehend-detect-suite-single-document#task#7.

Across all eight causes the quoted strings, offsets and float values are THESE recordings' values for THEIR own inputs and are not themselves the requirement; the requirement is the convention above - annotations read off the submitted document at that document's offsets, and every Score/GroupScore/SentimentScore member computed from the annotation being reported.

OTHER PRIOR ART (named, NOT covering): the OPEN issues 20261215T021913Z-comprehend-single-document-and-batchdetectentities-confidence-scores-are.md and 20261215T161256Z-comprehend-detectkeyphrases-fills-keyphrase-score-from-a-shared--r2.md own the DetectEntities / DetectKeyPhrases / DetectSentiment / DetectSyntax / DetectPiiEntities / DetectToxicContent / BatchDetectEntities clusters (replay reports those as owned_by), which is why those steps are NOT re-filed here; replay reports owned_by EMPTY for all eight clusters above. The earlier BatchDetect* confidence issues (20261029T172519Z, 20261120T213134Z, 20261127T063924Z, 20261206T025224Z, 20261212T191417Z) are all RESOLVED and therefore cover nothing.

## Evidence
Replay of trace set simparity-wire-aws-v1: emulator_up true, bootstrap_signal false, 247 steps, 166 passed, 81 mismatched, score 67.2%. Eight clusters below are reported with stub_path EMPTY and owned_by EMPTY (affected_count 1 each). Every one of them returned HTTP 200 where HTTP 200 was expected, with no error code and no error message - the divergence is entirely in the response body.

Cause 1 - comprehend-batch-detect-suite#task#1, key service=comprehend|BatchDetectDominantLanguage|status=200->200:
  $.ResultList[0].Languages[0].Score: expected 0.9994072318077089, got 0.9997373223304749
  $.ResultList[1].Languages[0].Score: expected 0.973076343536377,  got 0.9997750520706177
  $.ResultList[2].Languages[0].Score: expected 0.9928982257843018, got 0.9979028701782227

Cause 2 - comprehend-batch-detect-suite#task#3, key service=comprehend|BatchDetectKeyPhrases|status=200->200:
  $.ResultList[0].KeyPhrases[0].Score: expected 0.999966561794281,  got 0.9995425939559937
  $.ResultList[0].KeyPhrases[1].Score: expected 0.9999895691871644, got 0.9994258284568787
  $.ResultList[1].KeyPhrases[0].Score: expected 0.9998527765274048, got 0.9993639588356018
  $.ResultList[2].KeyPhrases[0].Score: expected 0.9999842643737792, got 0.9994443655014038
  $.ResultList[2].KeyPhrases[1].Score: expected 0.9115143418312072, got 0.9996064901351929   <- weakest phrase returned as near-certain
  $.ResultList[2].KeyPhrases[2].Score: expected 0.999948501586914,  got 0.9998447299003601

Cause 3 - comprehend-batch-detect-suite#task#4, key service=comprehend|BatchDetectSentiment|status=200->200 (all 12 SentimentScore members diverge; Sentiment label matches):
  $.ResultList[0].SentimentScore.Mixed:    expected 0.893014132976532,        got 0.5322549939155579
  $.ResultList[0].SentimentScore.Neutral:  expected 0.0034317385870963335,    got 0.26545947790145874
  $.ResultList[0].SentimentScore.Positive: expected 0.1019948422908783,       got 0.20155544579029083
  $.ResultList[0].SentimentScore.Negative: expected 0.0015593204880133271,    got 0.0007301165605895221
  $.ResultList[1].SentimentScore.Negative: expected 0.9998328685760498,       got 0.9781676530838013
  $.ResultList[1].SentimentScore.Neutral:  expected 4.58155082014855e-05,     got 0.021805059164762497
  $.ResultList[2].SentimentScore.Neutral:  expected 0.9963847398757936,       got 0.9998676180839539
  $.ResultList[2].SentimentScore.Positive: expected 0.0027404760476201773,    got 5.315420276019722e-05

Cause 4 - comprehend-batch-detect-suite#task#5, key service=comprehend|BatchDetectSyntax|status=200->200:
  $.ResultList[0].SyntaxTokens[4].PartOfSpeech.Score: expected 0.9999988079071044,  got 1.0
  $.ResultList[0].SyntaxTokens[7].PartOfSpeech.Score: expected 1.0,                 got 0.9999899864196777
  $.ResultList[1].SyntaxTokens[1].PartOfSpeech.Score: expected 0.9999998807907104,  got 0.9999899864196777
  $.ResultList[1].SyntaxTokens[3].PartOfSpeech.Score: expected 0.999995231628418,   got 0.9999970197677612
  $.ResultList[2].SyntaxTokens[1..3].PartOfSpeech.Score: expected 1.0, got 0.9999970197677612 / 0.9999899864196777 / 0.9999899864196777
  -> the returned values are drawn from the three-literal set {1.0, 0.9999899864196777, 0.9999970197677612}.

Cause 5 - comprehend-batch-detect-suite#task#6, key service=comprehend|BatchDetectTargetedSentiment|status=200->200 (38 keys):
  $.ResultList[0].Entities[0].Mentions[0].Text:        expected 'staff',  got 'flight'
  $.ResultList[0].Entities[0].Mentions[0].Type:        expected 'PERSON', got 'OTHER'
  $.ResultList[0].Entities[0].Mentions[0].BeginOffset: expected 31, got 4
  $.ResultList[0].Entities[0].Mentions[0].EndOffset:   expected 36, got 10
  $.ResultList[0].Entities[0].Mentions[0].MentionSentiment.Sentiment: expected 'POSITIVE', got 'NEGATIVE'
  $.ResultList[0].Entities[0].Mentions[0].MentionSentiment.SentimentScore.Positive: expected 1.0, got 1.4099491636443418e-05
  $.ResultList[0].Entities[0].Mentions[0].MentionSentiment.SentimentScore.Negative: expected 0.0, got 0.9888158440589905
  $.ResultList[0].Entities[0].Mentions[0].Score:       expected 0.9999759793281556, got 0.3800559639930725
  $.ResultList[0].Entities[1]: extra (expected None, got a second group {'DescriptiveMentionIndex': [0], 'Mentions': [{'Text': 'staff', 'Type': 'PERSON', 'BeginOffset': 31, 'EndOffset': 36, 'GroupScore': 0.9994447231292725, ...}]})
  $.ResultList[1].Entities[0].Mentions[0].MentionSentiment.Sentiment: expected 'NEUTRAL', got 'NEGATIVE' (Negative 0.9925767779350281)
  $.ResultList[1].Entities[2] and $.ResultList[2].Entities[*] mention Text/BeginOffset/Score/GroupScore: diverge the same way

Cause 6 - comprehend-batch-key-phrases-whole-call-refusals#task#1, key service=comprehend|BatchDetectKeyPhrases|status=200->200:
  $.ResultList[1].KeyPhrases[0].EndOffset: expected 4949, got 5000   <- phrase runs to the end of the 5000-char document
  $.ResultList[1].KeyPhrases[0].Text:      expected the recorded phrase, got the entire repeated-token run of the document
  $.ResultList[1].KeyPhrases[1]:           does not match the recorded following phrase
  $.ResultList[1].KeyPhrases[0].Score:     expected 0.8039007782936096, got 0.8500627875328064
  $.ResultList[0].KeyPhrases[0].Score:     expected 0.9999857544898988, got 0.9993250370025635
  $.ResultList[0].KeyPhrases[1].Score:     expected 0.9999053478240968, got 0.9997495412826538

Cause 7 - comprehend-batch-syntax-whole-call-refusals#task#1, key service=comprehend|BatchDetectSyntax|status=200->200 (~100 keys):
  $.ResultList[1].SyntaxTokens[0].PartOfSpeech.Score:  expected 0.7270651459693909, got 0.9999979734420776
  $.ResultList[1].SyntaxTokens[2].PartOfSpeech.Score:  expected 0.6122575402259827, got 1.0
  $.ResultList[1].SyntaxTokens[10].PartOfSpeech.Score: expected 0.544773519039154,  got 1.0
  $.ResultList[1].SyntaxTokens[6].PartOfSpeech.Tag:    expected 'NOUN', got 'PROPN'
  $.ResultList[1].SyntaxTokens[10].PartOfSpeech.Tag:   expected 'NOUN', got 'PROPN'
  $.ResultList[1].SyntaxTokens[13].PartOfSpeech.Tag:   expected 'NOUN', got 'PROPN'  (and ~20 further tokens: 17, 18, 23, 24, 25, 28, 29, 33, 36, 40, 41, 44, 45, 46, 55, 57, 63, 67, 68, 69, 70)
  $.ResultList[0].SyntaxTokens[0].PartOfSpeech.Score:  expected 0.9574857354164124, got 1.0

Cause 8 - comprehend-detect-suite-single-document#task#7, key service=comprehend|DetectTargetedSentiment|status=200->200 (36 keys):
  $.Entities[2].Mentions[0].BeginOffset: expected 196, got 150
  $.Entities[2].Mentions[0].EndOffset:   expected 218, got 162
  $.Entities[2].Mentions[0].Text / .Type: diverge (and the same for Entities[3] and Entities[4])
  $.Entities[0].Mentions[0].GroupScore:  expected 1.0, got 0.9998584389686584
  $.Entities[0].Mentions[0].MentionSentiment.SentimentScore.Neutral:  expected 0.9999979734420776, got 0.6901867985725403
  $.Entities[0].Mentions[0].MentionSentiment.SentimentScore.Positive: expected 9.999999974752427e-07, got 0.3097713887691498
  $.Entities[0].Mentions[0].Score:       expected 0.9986129999160768, got 0.9581864476203918
  $.Entities[1].Mentions[0].Score:       expected 0.9999549984931946, got 0.7968154549598694
  $.Entities[2].Mentions[0].Score:       expected 0.5750129818916321, got 0.5268687009811401

Signature shared by all eight: the diverging confidence members re-use a small recurring literal set (exactly 1.0, 0.9999899864196777, 0.9999970197677612, a ~0.999x band, a ~0.011 floor) across unrelated documents and shapes, and wherever the heuristic also chooses WHAT is annotated it picks a different substring, a different Tag/Type or an extra group. Those are properties of the emulator's tables and tokenizer, not of the submitted documents.

## Steps to Reproduce
1. git_clone the repo, boot the emulator from that checkout and replay the wire corpus (replay_wire_corpus). emulator_up is true and bootstrap_signal is false; no step is blocked or errored. Replay reports stub_path EMPTY and owned_by EMPTY for all eight steps below.
2. Cause 1 - comprehend-batch-detect-suite#task#1: call BatchDetectDominantLanguage with the fixture's three-document TextList. Confirm HTTP 200 and a correct ResultList/ErrorList envelope, then read $.ResultList[*].Languages[0].Score and confirm all three land in one narrow near-1.0 band, including the document the recording identifies at 0.973.
3. Cause 2 - comprehend-batch-detect-suite#task#3: call BatchDetectKeyPhrases with the same documents and read $.ResultList[*].KeyPhrases[*].Score; confirm every value sits inside 0.9993..0.9998 and that the phrase recorded at 0.9115 is returned as 0.9996.
4. Cause 3 - comprehend-batch-detect-suite#task#4: call BatchDetectSentiment and read $.ResultList[*].SentimentScore; confirm the Sentiment label matches but all four members per document diverge, with the residual mass parked on Neutral (document 0: Mixed 0.532 / Neutral 0.265 against recorded Mixed 0.893 / Neutral 0.0034).
5. Cause 4 - comprehend-batch-detect-suite#task#5: call BatchDetectSyntax and collect the distinct $.ResultList[*].SyntaxTokens[*].PartOfSpeech.Score values; confirm they reduce to {1.0, 0.9999899864196777, 0.9999970197677612} regardless of token.
6. Cause 5 - comprehend-batch-detect-suite#task#6: call BatchDetectTargetedSentiment, slice each returned mention out of the submitted document with its BeginOffset/EndOffset and confirm the substring is not the entity the recording reports ('flight'/OTHER at 4..10 instead of 'staff'/PERSON at 31..36); count the entity groups of document 0 and confirm an extra group carrying the recorded mention; read MentionSentiment and confirm POSITIVE/NEUTRAL mentions come back NEGATIVE.
7. Cause 6 - comprehend-batch-key-phrases-whole-call-refusals#task#1: call BatchDetectKeyPhrases with the fixture's long (5000-char) document and read $.ResultList[1].KeyPhrases[0]; confirm EndOffset equals the document length (5000) and the Text is the whole repeated-token run instead of a bounded noun phrase ending at 4949, and that the recorded following phrase is absent/misaligned.
8. Cause 7 - comprehend-batch-syntax-whole-call-refusals#task#1: call BatchDetectSyntax with the same long document; confirm nearly every PartOfSpeech.Score is exactly 1.0 where the recording ranges 0.54..0.99, and that the tokens the recording tags NOUN come back PROPN.
9. Cause 8 - comprehend-detect-suite-single-document#task#7: call DetectTargetedSentiment with the fixture's single document; confirm Entities[2..4] mentions are at different offsets with different Text/Type, GroupScore is pinned just below 1.0, and the MentionSentiment distribution is flattened (Neutral 0.690 / Positive 0.310 against recorded 0.99999 / 1e-06).
10. After the fix, re-replay all eight steps (comprehend-batch-detect-suite#task#1, #task#3, #task#4, #task#5, #task#6; comprehend-batch-key-phrases-whole-call-refusals#task#1; comprehend-batch-syntax-whole-call-refusals#task#1; comprehend-detect-suite-single-document#task#7). Each must still answer HTTP 200 with an unchanged envelope, and every annotation (Text, Tag/Type, BeginOffset/EndOffset, entity group count) and every confidence member (Score, GroupScore, SentimentScore distribution) must be derived from the submitted document rather than from a per-shape table.
