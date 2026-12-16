Issue-Source: trace-sweep-divergence
Issue-Trace: b2bi-mapping-template-and-test-mapping
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: b2bi-mapping-template-and-test-mapping
Issue-Shape-Id: com.amazonaws.b2bi#B2BI
Issue-Key: b2bi|CreateStarterMappingTemplate|2xx->2xx|$.mappingTemplate
Issue-Finder-Service: com.amazonaws.b2bi#B2BI
Issue-Trace-Services: com.amazonaws.b2bi#B2BI
Issue-Commit: 3d1cd3f5593ad4a7793d7a5816f46d716c9ead7f

# CreateStarterMappingTemplate returns a mappingTemplate document that diverges from AWS's recorded starter template

> _Note: this issue was identified against the code base at commit `3d1cd3f5593ad4a7793d7a5816f46d716c9ead7f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStarterMappingTemplate

## Description
Cause 1 of 1: the `mappingTemplate` string CreateStarterMappingTemplate answers with is not the document AWS answers with for the same request. The HTTP status and the response shape are right (200, one required `mappingTemplate` member), so the whole divergence is the TEXT of the generated template.

AWS: Smithy: CreateStarterMappingTemplate (awsJson RPC, POST /createmappingstarttemplate, success 200) takes `mappingType` (MappingType = JSONATA|XSLT, required), `templateDetails` (union TemplateDetails -> X12Details{transactionSet: X12TransactionSet, version: X12Version}, required) and the optional `outputSampleLocation`, and answers `CreateStarterMappingTemplateResponse$mappingTemplate` (String, required). The model constrains nothing about the template's CONTENT, so the requirement here is recorded behavior only: for an X12 purchase order the recorded response carries a pretty-printed JSON document whose layout is two-space indentation, a space on BOTH sides of each member's colon and an array opened on the line of its member, and whose tree is one interchange holding one functional group holding one transaction holding the transaction set's `segments`. Its fixed text is the member naming and the worked-example envelope: `ISA_01_AuthorizationQualifier` "00", `ISA_02_AuthorizationInformation` and `ISA_04_SecurityInformation` blank at their ten-character width, `ISA_03_SecurityQualifier` "00", `ISA_05_SenderQualifier`/`ISA_07_ReceiverQualifier` "ZZ", `ISA_06_SenderId`/`ISA_08_ReceiverId` the example party ids padded to fifteen characters, `ISA_09_Date`/`ISA_10_Time` the example stamp, `ISA_11_StandardsId` "U" below release 4020, `ISA_12_Version` the five-digit form of the release, `ISA_13_InterchangeControlNumber` nine digits, `ISA_14_AcknowledgmentRequested` "0", `ISA_15_TestIndicator` "P", no ISA16 and no envelope trailer; then `functional_groups[0]` with `GS_01_FunctionalIdentifierCode` .. `GS_08_Version` (the six-digit version/release code the requested `version` determines), `transactions[0]` with `ST_01_TransactionSetIdentifierCode` = the three-digit transaction set code the request names and `ST_02_TransactionSetControlNumber`, and `segments` — one object per segment of THAT transaction set's X12 table, every element position keyed `<SEGMENT>_<position>` and carrying the bare token `PLACEHOLDER`, the transaction set's detail table grouped into one `<SEGMENT>-8000_loop` entry and its summary segments beside that loop. The variable parts are taken from the request (transaction set code, version/release code, and which segments and element positions that transaction set's table defines); the envelope values are the operation's own fixed worked example and do not move with the clock.

Emulator: the replayed response is HTTP 200 with the same member, but the replay reports `$.mappingTemplate: value_mismatch` — the generated text is not the recorded one. The envelope and the opening of the body that the recording shows (the fifteen ISA data elements above, `GS_01`..`GS_08`, `ST_01`/`ST_02`, then `BEG_01`..`BEG_12` and `CUR_01`..`CUR_09`, all body positions bare `PLACEHOLDER`) is exactly what services/service-com-amazonaws-b2bi-b2bi/src/ops/create_starter_mapping_template.rs builds and what src/documents.rs::to_document_text lays out, so the diverging material is in the REMAINDER of the generated document — the part of the transaction set's table the generator does not read off a recording. Hypothesis: the segment table and element counts are hand-transcribed from the ASC X12 segment directory (`BODY_SEGMENTS` for "850" is CUR/REF(4)/PER(9)/DTM(6)/N1(6)/N2(2)/N3(2)/N4(7)/PO1(25)/PID(9)/CTT(7), with `CUR_ELEMENTS` = 9 the one count taken from the recording) and the detail table is grouped by `DETAIL_LOOPS`/`SUMMARY_SEGMENTS` from src/ops/test_parsing.rs, so a segment AWS's own X12 schema places in that table but this list omits (or an element count or loop grouping this list gets from the directory rather than from AWS) makes the two documents differ past the point the recording was transcribed from.

Why: a client calls this operation to get the skeleton it writes its JSONata/XSLT mapping against, then uses that mapping with TestMapping/CreateTransformer. A template whose segment list, element positions or loop grouping differs from AWS's is answered with 200 and looks valid, so the mapping a client authors against the emulator addresses paths the real document does not have (and omits ones it does): the mapping evaluates to a document that fails or silently drops fields only against real AWS, which is the failure mode an emulator exists to prevent.

Fix: the starter-template document GENERATOR in the CreateStarterMappingTemplate handler — the transaction-set segment table and element counts it builds the transaction's `segments` from, and the detail-loop/summary grouping it shares with this service's X12 reader. Not the serializer: the JSON layout the recording shows (`" : "` separator, two-space indent, array on its opening line) is already what is written, and not the envelope, whose every recorded element value matches.

Traces: fixture b2bi-mapping-template-and-test-mapping, steps task#1 and task#2 (both CreateStarterMappingTemplate calls of that fixture diverge on `$.mappingTemplate` alone; the fixture's TestMapping steps pass). Related but NOT the same defect: open issue 20261109T123922Z-b2bi-cloudformation-aws-b2bi-profile-transformer-capability-partnership.md, which is about CloudFormation resource-type registration and does not cover this operation.

## Evidence
Replay of trace set simparity-wire-aws-v1, fixture `b2bi-mapping-template-and-test-mapping`, step `task#1` (cluster also covers `task#2`), operation CreateStarterMappingTemplate, verdict `mismatch`, divergence_key `service=b2bi|CreateStarterMappingTemplate|status=200->200|keys=$.mappingTemplate`.

Expected status 200, actual status 200 — the status and the response shape agree.
Diverging key: `$.mappingTemplate` (value_mismatch), the operation's only output member.

Expected value, as recorded (prefix, from the replay detail):
{
  "interchanges" : [ {
    "ISA_01_AuthorizationQualifier" : "00",
    "ISA_02_AuthorizationInformation" : "          ",
    "ISA_03_SecurityQualifier" : "00",
    "ISA_04_SecurityInformation" : "          ",
    "ISA_05_SenderQualifier" : "ZZ",
    "ISA_06_SenderId" : "04000          ",
    "ISA_07_ReceiverQualifier" : "ZZ",
    "ISA_08_ReceiverId" : "58401          ",
    "ISA_09_Date" : "090122",
    "ISA_10_Time" : "0519",
    "ISA_11_StandardsId" : "U",
    "ISA_12_Version" : "00401",
    "ISA_13_InterchangeControlNumber" : "000015712",
    "ISA_14_AcknowledgmentRequested" : "0",
    "ISA_15_TestIndicator" : "P",
    "functional_groups" : [ {
      "GS_01_FunctionalIdentifierCode" : "PO",
      "GS_02_ApplicationSenderCode" : "11111",
      "GS_03_ApplicationReceiverCode" : "22222",
      "GS_04_Date" : "20090122",
      "GS_05_Time" : "0519",
      "GS_06_GroupControlNumber" : "000001",
      "GS_07_ResponsibleAgencyCode" : "X",
      "GS_08_Version" : "004010",
      "transactions" : [ {
        "ST_01_TransactionSetIdentifierCode" : "850",
        "ST_02_TransactionSetControlNumber" : "000001",
        "segments" : [ { "BEG_01" .. "BEG_12" : "PLACEHOLDER" }, { "CUR_01" .. "CUR_09" : "PLACEHOLDER" }, ... ]
(the party ids, control numbers, date and time above are this operation's fixed worked example, not per-run values; the transaction set code, the version/release code and the segment/element positions are what the request determines)

Actual value: the emulator's own generated document for the same request, which differs from that recorded text (the replay reports the member as a whole mismatched). The recorded prefix through `BEG_01`..`BEG_12` and `CUR_01`..`CUR_09` is reproduced by the current generator, so the diverging material is the rest of the requested transaction set's `segments` — the segments it carries, their element counts, or how its detail table is grouped.

## Steps to Reproduce
1. git_clone() and boot the emulator built from the checkout.
2. Replay the wire corpus: replay_wire_corpus() (trace set simparity-wire-aws-v1).
3. Fixture `b2bi-mapping-template-and-test-mapping`, steps `task#1` and `task#2`: each POSTs CreateStarterMappingTemplate to the b2bi endpoint with a `templateDetails.x12` naming an X12 purchase-order transaction set and an X12 version, and a `mappingType`.
4. Compare the response's `mappingTemplate` with the recorded one byte for byte. Both steps answer 200 with the member present, and both report `$.mappingTemplate: value_mismatch`: the generated template document is not the one AWS recorded for that transaction set and version.
5. Equivalently, by hand: call CreateStarterMappingTemplate with mappingType JSONATA and templateDetails.x12 = {transactionSet: X12_850, version: VERSION_4010} and diff the returned document against AWS's starter template for the same pair — the envelope, GS/ST header and the first body segments agree, the transaction's remaining `segments` do not.
