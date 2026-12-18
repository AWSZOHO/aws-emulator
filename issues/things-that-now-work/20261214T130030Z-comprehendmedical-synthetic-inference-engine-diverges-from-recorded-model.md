Issue-Source: trace-sweep-divergence
Issue-Trace: comprehendmedical-detect-phi-note
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: comprehendmedical-detect-phi-note comprehendmedical-infer-icd10cm-conditions comprehendmedical-infer-rxnorm-medications comprehendmedical-infer-snomedct-concepts
Issue-Shape-Id: com.amazonaws.comprehendmedical#ComprehendMedical_20181030
Issue-Key: comprehendmedical|DetectPHI|2xx->2xx|$.Entities[*].Score
Issue-Key: comprehendmedical|InferICD10CM|2xx->2xx|$.Entities[*]
Issue-Key: comprehendmedical|InferICD10CM|2xx->2xx|$.Entities[*].Attributes[*].RelationshipScore
Issue-Key: comprehendmedical|InferICD10CM|2xx->2xx|$.Entities[*].Attributes[*].Score
Issue-Key: comprehendmedical|InferICD10CM|2xx->2xx|$.Entities[*].ICD10CMConcepts[*].Code
Issue-Key: comprehendmedical|InferICD10CM|2xx->2xx|$.Entities[*].ICD10CMConcepts[*].Description
Issue-Key: comprehendmedical|InferICD10CM|2xx->2xx|$.Entities[*].ICD10CMConcepts[*].Score
Issue-Key: comprehendmedical|InferICD10CM|2xx->2xx|$.Entities[*].Score
Issue-Key: comprehendmedical|InferICD10CM|2xx->2xx|$.Entities[*].Traits[*].Score
Issue-Key: comprehendmedical|InferICD10CM|2xx->2xx|$.ModelVersion
Issue-Key: comprehendmedical|InferRxNorm|2xx->2xx|$.Entities[*]
Issue-Key: comprehendmedical|InferRxNorm|2xx->2xx|$.ModelVersion
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*]
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Attributes[*]
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Attributes[*].RelationshipScore
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Attributes[*].SNOMEDCTConcepts
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Attributes[*].SNOMEDCTConcepts[*]
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Attributes[*].SNOMEDCTConcepts[*].Code
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Attributes[*].SNOMEDCTConcepts[*].Description
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Attributes[*].SNOMEDCTConcepts[*].Score
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Attributes[*].Score
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Category
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].EndOffset
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].SNOMEDCTConcepts[*]
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].SNOMEDCTConcepts[*].Code
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].SNOMEDCTConcepts[*].Description
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].SNOMEDCTConcepts[*].Score
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Score
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Text
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Traits[*]
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Traits[*].Score
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Type
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.ModelVersion
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.SNOMEDCTDetails.VersionDate
Issue-Finder-Service: com.amazonaws.comprehendmedical#ComprehendMedical_20181030
Issue-Trace-Services: com.amazonaws.comprehendmedical#ComprehendMedical_20181030
Issue-Commit: 5920ae4cbb3eebdf8a593ad42395f6de6accf684

# ComprehendMedical synthetic inference engine diverges from recorded model output on all four text-inference operations (4 causes)

> _Note: this issue was identified against the code base at commit `5920ae4cbb3eebdf8a593ad42395f6de6accf684`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DetectPHI

## Description
The four synchronous text-inference operations of this service are now implemented (they answer HTTP 200, not the 501 the open issue `20261022T000000Z-stub-text-inference-service-com-amazonaws-comprehendmedical-comprehendmedical-20181030.md` describes — that issue does NOT cover these, it describes the pre-implementation 501 state), but the rule/lexicon engine behind them produces a response body that differs from the recorded service response in every operation: confidence scores, ontology concept codes and descriptions, entity ids, the set of entities reported, and ModelVersion. The status line and the response SHAPE are right; the CONTENT is not. Four causes, one per operation.

Cause 1 of 4 — DetectPHI: every Entity.Score is a different number from the recorded one.
  AWS: Smithy: DetectPHI.Entities (required, EntityList) with Entity$Score, documented as "the level of confidence that Amazon Comprehend Medical has in the accuracy of the detection"; DetectPHI.ModelVersion is required. The recorded response is HTTP 200 and reports per-entity scores that sit in the high-0.99 band for the clear identifier classes it found (e.g. 0.99975…, 0.99995…, 0.99999…, 0.98161…, 0.99726…, 0.96761… across Entities[0..5]). Recorded behavior only for the exact numeric rule — the model documents the member's meaning, not its value.
  Emulator: answers 200 with the same six entities at the same offsets, but a different score for every one of them (0.936, 0.98136, 0.9756, 0.9576, 0.9756, 0.98688…) — the values the local weighted-confidence pass computes, which land in a visibly coarser, quantised band (repeats such as 0.9756 appearing for two different entities) than the recorded ones.
  Why: a client that thresholds on Score (the documented purpose of the member: suppress low-confidence PHI, or route high-confidence PHI to redaction) gets a different set of entities past its threshold than it gets from AWS, and the score it logs for audit does not match what the service would have reported.
  Fix: the confidence computation of the DetectPHI handler (the shared span/term confidence weights it borrows from the ICD-10-CM pass), not its matching — the spans themselves agree.
  Traces: comprehendmedical-detect-phi-note#task#1.

Cause 2 of 4 — InferICD10CM: scores, trait/relationship scores, the tail of each ICD10CMConcepts list and ModelVersion all diverge, and one whole entity is extra/absent.
  AWS: Smithy: InferICD10CM.Entities (required, ICD10CMEntityList); ICD10CMEntity$Score, ICD10CMAttribute$Score and $RelationshipScore, ICD10CMTrait$Score are confidence members; ICD10CMConcept$Code is "the ICD-10-CM code that identifies the concept" and $Description "the long description of the ICD-10-CM code", with the concept list documented as ranked by Score; InferICD10CM.ModelVersion is modelled. The recording is HTTP 200 and returns, for each entity, up to five ICD-10-CM concepts in descending Score with a steep fall-off (e.g. 0.69605, 0.29023, 0.26375, 0.24453, 0.23811) and codes drawn from the full ICD-10-CM hypertensive-disease family (I13.0 "Hypertensive heart and chronic kidney disease with heart failure and stage 1 through stage 4 chronic kidney disease, or unspecified chronic kidney disease", I12.0 "Hypertensive chronic kidney disease with stage 5 chronic kidney disease or end stage renal disease").
  Emulator: answers 200 but with its own confidence numbers (entity Score 0.972 vs 0.87754, trait Score 0.96 vs 0.85305, RelationshipScore 0.95 vs 0.67958), a much flatter concept ranking (0.7776, 0.59815, 0.58619, 0.57446, 0.56297), different codes/descriptions at positions 3 and 4 of a concept list (I11.9 "Hypertensive heart disease without heart failure" and I15.9 where the recording has I13.0 and I12.0), a different count of Entities ($.Entities[2] diverges as present/absent), and ModelVersion "1.1.0" where the recording carries another version.
  Why: a client that reads the top-ranked code, or walks the ranked concept list to pick a billable code, gets a code AWS did not return for that text; ranking by Score no longer selects the same concept because the fall-off is flattened; and a client pinning ModelVersion for reproducibility records a version the recorded service never reported.
  Fix: the InferICD10CM handler's concept catalogue and scoring (its lexicon's concept lists are too short/too general for the hypertensive family) plus the ModelVersion constant.
  Traces: comprehendmedical-infer-icd10cm-conditions#task#1.

Cause 3 of 4 — InferRxNorm: the medication entity is reported with ingredient-level RxNorm concepts only, with restarted entity ids, and a diverging ModelVersion.
  AWS: Smithy: InferRxNorm.Entities (required, RxNormEntityList); RxNormConcept$Code is "RxCUI… the concept identifier" and $Description "the description of the RxNorm concept"; RxNormEntity$Id is "the numeric identifier for the entity… unique within the document" and RxNormAttribute$Id shares that numbering; InferRxNorm.ModelVersion is modelled. The recording is HTTP 200 and returns the medication mention with FIVE RxNorm concepts at dose-form granularity, ranked with a steep fall-off — 861007 "metformin hydrochloride 500 mg oral tablet" (0.34304), 860975 "24 hr metformin hydrochloride 500 mg extended release oral tablet" (0.02701), 6809 "metformin" (0.01818), 1807917 (0.00725), 861819 (0.00599) — with Id values continuing the document-wide counter (entity Id 13, attributes 14/15/16) and entity Score 0.82160, attribute Scores 0.86174, RelationshipScores 0.88139/0.86722/0.86722.
  Emulator: answers 200 with the same text span, category, type and offsets, but a wholly different entity object: Id restarted at 1 (attributes 2/3/4) instead of continuing the document counter, Score 0.84 instead of 0.82160, attribute Scores 0.966/0.9/0.936 and RelationshipScores 0.95/0.79/0.71 instead of the recorded ones, and an RxNormConcepts list built from the hand-written ingredient table at `services/service-com-amazonaws-comprehendmedical-comprehendmedical-20181030/src/ops/infer_rx_norm.rs:193` (`metformin` -> only RxCUI 6809) rather than the dose-form concepts the recording ranks first. $.Entities[1] and $.ModelVersion diverge as well (the handler hard-codes "1.1.0" at infer_rx_norm.rs:129).
  Why: RxCUI is the join key a client uses against a formulary or an interaction database. Returning the ingredient RxCUI where AWS returns the dose-form RxCUI, and ranking them differently, makes that lookup resolve to a different drug product; restarting Id at 1 breaks the documented document-wide uniqueness a client relies on to stitch attributes to entities across the several inference calls it makes on one note.
  Fix: the InferRxNorm handler's RxNorm lexicon and concept-ranking (dose-form concepts are absent from `MEDICATIONS`), its entity-id allocation (it must continue the document-wide counter rather than restart at FIRST_ID), and the MODEL_VERSION constant.
  Traces: comprehendmedical-infer-rxnorm-medications#task#1.

Cause 4 of 4 — InferSNOMEDCT: SNOMED CT concept codes, descriptions and scores diverge, the concept lists are short, entities are missing, and SNOMEDCTDetails.VersionDate and ModelVersion are wrong.
  AWS: Smithy: InferSNOMEDCT.Entities (required, SNOMEDCTEntityList) plus SNOMEDCTDetails (Edition/Language/VersionDate) and Characters; SNOMEDCTConcept$Code is "the SNOMED CT concept code" and $Description its fully specified name; the concept list is ranked by Score. The recording is HTTP 200 and returns, per mention and per attribute, five ranked SNOMED CT concepts with a steep fall-off (0.66679, 0.04262, 0.01842, 0.01678, 0.01469) whose codes name the qualifier/attribute concepts the mention actually refines — 258199000 "Type 3 (qualifier value)", 410657003 "Type (attribute)", 405751000 "Diabetes type (observable entity)", 422014003 "Disorder due to type 2 diabetes mellitus (disorder)" — together with a SNOMEDCTDetails.VersionDate naming the SNOMED CT release the answer came from.
  Emulator: answers 200 but returns a different concept at nearly every rank (237599002 "Insulin treated type 2 diabetes mellitus (disorder)" and 422034002 "Diabetic retinopathy associated with type 2 diabetes mellitus (disorder)" where the recording has the qualifier/attribute concepts), a flattened ranking (0.624, 0.10697, 0.0832, 0.06807) with the fifth concept absent entirely ($.Entities[0].Attributes[0].SNOMEDCTConcepts[4] missing), different entity/trait/relationship scores (0.95 vs 0.67958, 0.936 vs 0.71724), empty SNOMEDCTConcepts on some attributes ($.Entities[2].Attributes[0].SNOMEDCTConcepts), a different entity 3 altogether (Category, Type, Text, EndOffset and all three Attributes diverge), Entities[4] and Entities[5] absent, and a diverging $.SNOMEDCTDetails.VersionDate and $.ModelVersion ("1.1.0").
  Why: SNOMED CT codes are the terminology a client posts into an EHR or a quality measure. Substituting a disorder concept for a qualifier concept, dropping concepts off the end of the ranked list, returning an empty concept list for an attribute, and omitting entities entirely all make the emulator report a clinically different reading of the same note; a client that records SNOMEDCTDetails.VersionDate to state which release it coded against records a release the service did not use.
  Fix: the InferSNOMEDCT handler's SNOMED CT catalogue, its per-attribute concept linking (attributes must be linked, not left with an empty list), its entity recall (entities 3..5 of the recorded note are not produced), its concept scoring, and the SNOMEDCTDetails/MODEL_VERSION constants.
  Traces: comprehendmedical-infer-snomedct-concepts#task#1.

Common root: all four handlers share one in-process rule/lexicon pass (`crate::ops::infer_icd10_cm`'s tokenizer, span, lexicon-match and confidence-weight helpers, re-used by detect_phi.rs, infer_rx_norm.rs and infer_snomedct.rs), so a single confidence model and a single set of hand-written catalogues produce all four bodies — which is why the same three classes of divergence (quantised scores, short/over-general concept lists, hard-coded "1.1.0") recur in each of them.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator: 32 steps, 26 passed, 6 mismatched, clustered into 4 divergences, score 81.2%. All four are verdict=mismatch with expected_status 200 and actual_status 200 — the divergence is entirely in the response body.

Cause 1 — fixture comprehendmedical-detect-phi-note, step task#1, DetectPHI:
  $.Entities[0].Score: expected 0.999757707118988, got 0.9359999895095825
  $.Entities[1].Score: expected 0.999953031539917, got 0.9813600182533264
  $.Entities[2].Score: expected 0.999990701675415, got 0.975600004196167
  $.Entities[3].Score: expected 0.981614887714386, got 0.9575999975204468
  $.Entities[4].Score: expected 0.9972621202468872, got 0.975600004196167
  $.Entities[5].Score: expected 0.9676140546798706, got 0.9868896007537842

Cause 2 — fixture comprehendmedical-infer-icd10cm-conditions, step task#1, InferICD10CM:
  $.Entities[0].Score: expected 0.877546489238739, got 0.972000002861023
  $.Entities[0].Traits[0].Score: expected 0.8530592322349548, got 0.9599999189376831
  $.Entities[0].Attributes[0].Score: expected 0.7172441482543945, got 0.9359999895095825
  $.Entities[0].Attributes[0].RelationshipScore: expected 0.6795811653137207, got 0.949999988079071
  $.Entities[0].ICD10CMConcepts[0..4].Score: expected 0.6960551738739014 / 0.2902306020259857 / 0.26375195384025574 / 0.2445349246263504 / 0.2381153106689453, got 0.7775999903678894 / 0.5981538891792297 / 0.5861908197402954 / 0.5744670033454895 / 0.56297767162323
  $.Entities[1].ICD10CMConcepts[3].Code: expected 'I13.0', got 'I11.9'
  $.Entities[1].ICD10CMConcepts[3].Description: expected 'Hypertensive heart and chronic kidney disease with heart failure and stage 1 through stage 4 chronic kidney disease, or unspecified chronic kidney disease', got 'Hypertensive heart disease without heart failure'
  $.Entities[1].ICD10CMConcepts[4].Code: expected 'I12.0', got 'I15.9'
  divergence_key also lists $.Entities[2] and $.ModelVersion

Cause 3 — fixture comprehendmedical-infer-rxnorm-medications, step task#1, InferRxNorm:
  $.Entities[0] diverges as a whole object. Expected: Id 13, Score 0.821601390838623, Attributes Id 14/15/16 with Score 0.8617406487464905 and RelationshipScore 0.8813977241516113 / 0.8672217726707458 / 0.8672217726707458, RxNormConcepts [861007 'metformin hydrochloride 500 mg oral tablet' 0.3430459499359131, 860975 '24 hr metformin hydrochloride 500 mg extended release oral tablet' 0.027012230828404427, 6809 'metformin' 0.01818265020847321, 1807917 'osmotic 24 hr metformin hydrochloride 500 mg extended release oral tablet' 0.007255574688315392, 861819 'metformin hydrochloride 500 mg / sitagliptin 50 mg oral tablet' 0.005996042862534523]. Got: Id 1, Score 0.8399999737739563, Attributes Id 2/3/4 with Score 0.9660000205039978 / 0.8999999761581421 / 0.9359999895095825 and RelationshipScore 0.949999988079071 / 0.7899999618530273 / 0.7099999785423279. Same BeginOffset/EndOffset 188/197, same Text 'metformin', same Category MEDICATION / Type GENERIC_NAME.
  divergence_key also lists $.Entities[1] and $.ModelVersion
  Source corroboration: services/service-com-amazonaws-comprehendmedical-comprehendmedical-20181030/src/ops/infer_rx_norm.rs:193 maps 'metformin' to the single ingredient concept ("6809", "metformin"); infer_rx_norm.rs:129 hard-codes MODEL_VERSION = "1.1.0"; infer_rx_norm.rs:1245 emits it.

Cause 4 — fixture comprehendmedical-infer-snomedct-concepts, step task#1, InferSNOMEDCT:
  $.Entities[0].Attributes[0].SNOMEDCTConcepts[0..3].Score: expected 0.666792631149292 / 0.04262993857264519 / 0.018421370536088943 / 0.016781525686383247, got 0.6240000128746033 / 0.10697143524885178 / 0.08320000022649765 / 0.06807272881269455
  $.Entities[0].Attributes[0].SNOMEDCTConcepts[2].Code: expected '258199000', got '237599002'
  $.Entities[0].Attributes[0].SNOMEDCTConcepts[2].Description: expected 'Type 3 (qualifier value)', got 'Insulin treated type 2 diabetes mellitus (disorder)'
  $.Entities[0].Attributes[0].SNOMEDCTConcepts[3].Code: expected '410657003', got '422034002'
  $.Entities[0].Attributes[0].SNOMEDCTConcepts[3].Description: expected 'Type (attribute)', got 'Diabetic retinopathy associated with type 2 diabetes mellitus (disorder)'
  $.Entities[0].Attributes[0].SNOMEDCTConcepts[4]: missing (expected Code '405751000', Description 'Diabetes type (observable entity)', Score 0.014690077863633633; got None)
  $.Entities[0].SNOMEDCTConcepts[2].Code: expected '422014003' ('Disorder due to type 2 diabetes mellitus (disorder)'), got '237599002' ('Insulin treated type 2 diabetes mellitus (disorder)')
  divergence_key also lists $.Entities[2].Attributes[0].SNOMEDCTConcepts and $.Entities[2].Attributes[1].SNOMEDCTConcepts (emulator returns no concepts), $.Entities[3].Category / .Type / .Text / .EndOffset / all three Attributes, $.Entities[4], $.Entities[5], $.ModelVersion and $.SNOMEDCTDetails.VersionDate

Smithy citations used: DetectPHI (Text @length 1..20000 required; Entities required EntityList; ModelVersion required), InferICD10CM / InferRxNorm / InferSNOMEDCT (Text @length 1..10000 required; Entities required; ModelVersion modelled; InferSNOMEDCT additionally SNOMEDCTDetails and Characters), model services/service-com-amazonaws-comprehendmedical-comprehendmedical-20181030/smithy-model/com-amazonaws-comprehendmedical-comprehendmedical-20181030.json. The numeric score and concept-ranking rules are recorded behavior only.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it; point an AWS SDK/CLI `comprehendmedical` client at the data listener.
2. Replay the corpus: `replay_wire_corpus()` on trace set simparity-wire-aws-v1. 4 divergences come back, all service=comprehendmedical, all verdict=mismatch, all 200 -> 200.
3. Cause 1: replay fixture `comprehendmedical-detect-phi-note` step `task#1` (DetectPHI on the recorded clinical note). The emulator returns the six recorded entities at the recorded offsets but a different Score on every one.
4. Cause 2: replay fixture `comprehendmedical-infer-icd10cm-conditions` step `task#1` (InferICD10CM on the recorded conditions note). Compare $.Entities[*].Score, $.Entities[*].ICD10CMConcepts[*].{Code,Description,Score}, the Entities count and $.ModelVersion against the recording.
5. Cause 3: replay fixture `comprehendmedical-infer-rxnorm-medications` step `task#1` (InferRxNorm on the recorded medication note). The 'metformin' entity comes back with Id 1 instead of 13 and with ingredient-only RxNormConcepts instead of the recorded dose-form concepts; $.ModelVersion differs.
6. Cause 4: replay fixture `comprehendmedical-infer-snomedct-concepts` step `task#1` (InferSNOMEDCT on the recorded note). Concept codes/descriptions differ at ranks 2 and 3, rank 4 is absent, two attributes come back with no SNOMEDCTConcepts at all, entities 3..5 differ or are absent, and $.SNOMEDCTDetails.VersionDate and $.ModelVersion differ.
7. After a fix, re-replay all four fixtures (the representative plus the three in trace_ids) — every cause has its own fixture and none is covered by another.

## Resolution

What the rule behind this report asks for is served; what it asks for beyond a rule is
recorded here as declined, so a later reader does not read this file as "the four fixtures
match".

Fixed — a condition's ranked candidate list is the codes of that condition's OWN published
ICD-10-CM block. Two blocks were carried only in part
(`src/ops/infer_icd10_cm.rs`): the hypertensive-disease block held neither of the
combination codes for hypertension stated together with heart and kidney involvement, and
the chronic-kidney-disease block held two of its nine codes — so the candidates below the
ones the data held were filled out of ANOTHER condition's block by the ontology search, and
a mention of chronic kidney disease was ranked to diabetes and hypertension codes. Both
blocks now carry every published code of their own family, and every list reports the five
candidates a response bounds it at from the mention's own block. Pinned by
`tests/all/icd10_cm_inference.rs`'s
`a_condition_is_linked_to_the_codes_of_its_own_block`, a table over five condition families
from four chapters.

Declined, with the reason each cannot be derived:

* Every `Score` and `RelationshipScore` of the four operations (causes 1-4) — the per-span
  floats of a trained model. Each confidence is read off the evidence that placed the span,
  how fully its written form is spelled out, the tokens between an attribute and its
  mention, and how well a candidate's own description names the form; no modelled or
  documented rule fixes any of these floats.
* The MEMBERSHIP and the ORDER of a candidate list past the concepts this crate's data
  links, and the length of a list below the five a recording carries (causes 3-4) — the
  content of the NLM RxNorm and SNOMED CT US Edition releases. Writing the recorded product
  or qualifier concepts of the one ingredient and the one qualifier a recording names would
  be a table entry fitted to that recorded input.
* The entities a recording carries for a note these clinical vocabularies do not name
  (causes 2 and 4) — the recall of AWS's trained entity model. The replay withholds the
  recorded values, so which written form of the recorded note is missing cannot be read off
  anything but that recording.
* `$.ModelVersion` of `InferRxNorm` and `$.SNOMEDCTDetails.VersionDate` (causes 3-4) —
  AWS's internal model release and ontology revision strings, which the replay withholds and
  no model doc determines. The modelled form is reported (`n.n.n`, a date, `Edition` "US",
  `Language` "en"), and the constant the other three passes report MATCHES the recording
  there.
* The `Id` numbering of `InferRxNorm` (cause 3) — `Entity$Id`/`Attribute$Id` is modelled as
  "a monotonically increasing id unique within this response rather than a global unique
  identifier", which 1..n over the spans the response reports satisfies. The report offers
  AWS's wider numbering as a hypothesis about a detection pass this response does not carry.

