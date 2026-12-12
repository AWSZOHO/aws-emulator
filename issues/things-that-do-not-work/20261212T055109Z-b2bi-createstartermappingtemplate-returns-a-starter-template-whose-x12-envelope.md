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
Issue-Commit: 2e2f07189e36116d0a84992055b1953b838ec150

# CreateStarterMappingTemplate returns a starter template whose X12 envelope values diverge from the recorded template

> _Note: this issue was identified against the code base at commit `2e2f07189e36116d0a84992055b1953b838ec150`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStarterMappingTemplate

## Description
One cause, reported by the wire corpus on two steps of one fixture (the cluster's members are b2bi-mapping-template-and-test-mapping#task#1 and #task#2, both CreateStarterMappingTemplate, both answered 200 with a mappingTemplate whose text is not the recorded one).

Cause 1 of 1: the starter mapping template the operation answers with carries the WRONG values in the X12 envelope (the ISA interchange header and the GS functional-group header). The response status, the response member and the template's structure are right; its envelope content is not, so the returned `mappingTemplate` string is not the template AWS returns for the same request.

AWS: recorded behavior only — the Smithy model constrains the template's content in no way (CreateStarterMappingTemplate: input `mappingType` (required, enum), `templateDetails` (required), `outputSampleLocation` (S3Location); output `mappingTemplate` (required String); errors AccessDeniedException 403, InternalServerException 500, ResourceNotFoundException 404, ValidationException 400; `smithy_query(query="operation", operation="CreateStarterMappingTemplate")` on services/service-com-amazonaws-b2bi-b2bi/smithy-model/com-amazonaws-b2bi-b2bi.json). The recorded 200 for an X12 850 / VERSION_4010 purchase-order template carries, inside the single `interchanges[0]` object, CONCRETE values at every envelope element position — not placeholders:
  ISA_01_AuthorizationQualifier "00", ISA_02_AuthorizationInformation ten SPACES, ISA_03_SecurityQualifier "00", ISA_04_SecurityInformation ten SPACES, ISA_05_SenderQualifier "ZZ", ISA_06_SenderId a sender id padded to the element's fixed width of 15 (recorded as "04000" followed by ten spaces), ISA_07_ReceiverQualifier "ZZ", ISA_08_ReceiverId likewise padded to 15 ("58401" + ten spaces), ISA_09_Date a six-digit YYMMDD, ISA_10_Time a four-digit HHMM, ISA_11_StandardsId "U", ISA_12_Version the five-digit form of the requested version ("00401" for VERSION_4010), ISA_13_InterchangeControlNumber a nine-digit interchange control number (recorded "000015712"), ISA_14_AcknowledgmentRequested "0", ISA_15_TestIndicator "P";
  and inside `functional_groups[0]`: GS_01_FunctionalIdentifierCode "PO" (the functional group of the requested transaction set), GS_02_ApplicationSenderCode and GS_03_ApplicationReceiverCode concrete application codes, GS_04_Date an eight-digit CCYYMMDD, GS_05_Time HHMM, GS_06_GroupControlNumber a SIX-digit group control number (recorded "000001"), GS_07_ResponsibleAgencyCode "X", GS_08_Version the requested version/release/industry code ("004010");
  then `transactions[0]` with ST_01_TransactionSetIdentifierCode "850", ST_02_TransactionSetControlNumber "000001" and the transaction's `segments` list, every element of every BODY segment the bare token "PLACEHOLDER" (BEG_01..BEG_12, CUR_01..CUR_09, and so on down the transaction set's table).
  Which parts are fixed text and which are values: "00", the ten-space authorization/security information, "ZZ", "U", "0", "P", "X" and the bare "PLACEHOLDER" are FIXED text of the template; the version codes in ISA_12/GS_08 and the functional identifier code in GS_01 and the transaction set code in ST_01 are derived from the request's `templateDetails`; the trading-party ids (ISA_06/ISA_08, GS_02/GS_03), the envelope date/time pairs (ISA_09/ISA_10, GS_04/GS_05) and the control numbers (ISA_13, GS_06, ST_02) are the envelope values AWS writes into a generated template, at the WIDTHS shown (ISA_06/ISA_08 padded to 15 characters, ISA_13 nine digits, GS_06 six digits, ST_02 six digits). The recorded date is a fixed 2009-01-22/0519 and not the clock of the run, so it is template content rather than a per-run value.

Emulator: the replay reports `$.mappingTemplate: value_mismatch` on both steps — status 200 == 200, the member present, only the string's content wrong. In the checkout the envelope is not taken from a recorded envelope at all: services/service-com-amazonaws-b2bi-b2bi/src/ops/create_starter_mapping_template.rs builds the ISA header in `isa_elements`/`isa_element_value` (lines 967-1020), which fixes ONLY positions 1, 3, 11, 12, 13, 14, 15 and leaves every other element the bare `PLACEHOLDER` constant (line 265) — so ISA_02, ISA_04, ISA_05, ISA_06, ISA_07, ISA_08, ISA_09 and ISA_10 come back as "PLACEHOLDER" where the recording carries the ten-space information elements, "ZZ", the width-padded trading-party ids and the envelope date/time — and it writes ISA_13 as "000000001" (FIRST_INTERCHANGE_CONTROL_NUMBER, line 1045) where the recording carries a nine-digit control number of its own. The GS header (`gs_elements`/`gs_element_value`, lines 1064-1100) fixes only GS_01, GS_06, GS_07, GS_08, leaving GS_02, GS_03, GS_04 and GS_05 "PLACEHOLDER", and writes GS_06 as the single digit "1" (FIRST_GROUP_CONTROL_NUMBER, line 1048) where the recording carries the six-digit "000001". The template's keys (ISA_06_SenderId, GS_08_Version, body elements keyed BEG_01 style), its 2-space / space-around-colon layout (`render_json`, line 1251) and its body segment table for 850 (BODY_SEGMENTS, line 711: BEG, CUR with nine elements, REF, PER, DTM, N1..N4, the PO1 detail loop, PID, CTT) already agree with the recording, which localizes the divergence to the envelope VALUES. Hypothesis: the handler was written to treat every envelope element it cannot derive as caller-supplied, whereas AWS emits a complete example envelope and reserves "PLACEHOLDER" for the transaction body; the same handler's sample path (`fill_from_sample`, lines 1420-1454) overwrites envelope elements from an `outputSampleLocation` sample, so if this fixture names a sample the same envelope elements are what came out wrong.

Why: the whole point of the operation is to hand the caller a template they can edit and feed straight into TestMapping / CreateTransformer. A client that generates a template and maps or renders it gets an X12 envelope whose sender/receiver qualifiers and ids, interchange date/time and control numbers are the literal word "PLACEHOLDER" — not an X12 envelope at all: ISA_05/ISA_07 must be two-character qualifiers, ISA_06/ISA_08 fixed-width 15, ISA_09 six digits, ISA_13 nine digits and GS_06 six digits, so the emulator's template cannot be converted to a valid interchange without the caller discovering and repairing every one of those positions. Control-number widths differ too (ISA_13 "000000001" vs nine-digit recorded value, GS_06 "1" vs "000001"), so a client that pads or parses control numbers by the template's own width reads a different width against the emulator. Any test that compares the generated template with the one real AWS returns fails on content while the call looks successful.

Fix: the envelope-value derivation of the CreateStarterMappingTemplate handler — `isa_element_value` and `gs_element_value` in services/service-com-amazonaws-b2bi-b2bi/src/ops/create_starter_mapping_template.rs, plus the control-number constants they read — must produce the recorded envelope: every ISA and GS element given a value of the recorded form and width (the fixed codes as fixed text, the trading-party ids padded to the element's width, the date/time pair in the recorded YYMMDD/HHMM and CCYYMMDD/HHMM forms, ISA_13 nine digits and GS_06 six digits) rather than the bare placeholder, with the transaction BODY left as it is (bare "PLACEHOLDER" per element). Keys, ordering, layout and the body segment table are already right and must not change; the XSLT rendering shares the same document tree, so it is fixed by the same change.

Related: the open behavioral issue "CreateStarterMappingTemplate with outputSampleLocation drops the sample's transaction-body values instead of surfacing them as 'PLACEHOLDER: <value>'" (20261212T003035Z-b2bi-createstartermappingtemplate-...-r2) concerns the transaction BODY on the sample path and carries no wire replay key; it does not cover this fixture step, and the body of the template this step records is bare "PLACEHOLDER" throughout.

Traces: b2bi-mapping-template-and-test-mapping#task#1 (representative) and b2bi-mapping-template-and-test-mapping#task#2.

## Evidence
Replay cluster (trace set simparity-wire-aws-v1): service=b2bi | CreateStarterMappingTemplate | status=200->200 | keys=$.mappingTemplate, verdict mismatch, affected_count 2 (b2bi-mapping-template-and-test-mapping#task#1, b2bi-mapping-template-and-test-mapping#task#2). stub_path empty, owned_by empty.

Detail reported: "$.mappingTemplate: value_mismatch".

Expected (recorded AWS, JSON template, 2-space indent, space on both sides of the colon):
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
        "segments" : [ { "BEG_01" : "PLACEHOLDER", ... "BEG_12" : "PLACEHOLDER" }, { "CUR_01" : "PLACEHOLDER", ... } , ... ] } ] } ] } ] }
(the recorded body is the bare token "PLACEHOLDER" at every element position)

Actual (emulator): HTTP 200 with a `mappingTemplate` of the same keys, ordering and layout, but the envelope elements the handler does not derive carry the bare token instead of the recorded values, and the control numbers have different widths. Per the handler in the checkout (services/service-com-amazonaws-b2bi-b2bi/src/ops/create_starter_mapping_template.rs):
  ISA_02, ISA_04, ISA_05, ISA_06, ISA_07, ISA_08, ISA_09, ISA_10 -> "PLACEHOLDER"  (isa_element_value, lines 1000-1020: only positions 1,3,11,12,13,14,15 get a value)
  ISA_13_InterchangeControlNumber -> "000000001"                 (FIRST_INTERCHANGE_CONTROL_NUMBER, line 1045) vs recorded nine-digit "000015712"
  GS_02, GS_03, GS_04, GS_05 -> "PLACEHOLDER"                    (gs_element_value, lines 1088-1100)
  GS_06_GroupControlNumber -> "1"                                (FIRST_GROUP_CONTROL_NUMBER, line 1048) vs recorded six-digit "000001"
Matching already: $.mappingTemplate is present and non-empty, the element key naming (test_parsing::ISA_ELEMENTS / GS_ELEMENTS, ISA_11_StandardsId pre-4020), the document layout (render_json -> state::documents::to_document_text) and the 850 body table (BEG, CUR_01..CUR_09, REF, PER, DTM, N1..N4, PO1 detail loop, PID, CTT).

No status or error code diverges: expected_status 200, actual_status 200; the only diverging response member is the template text.

Per-run values excluded deliberately: none of the diverging values is per-run — the recorded envelope date/time is a fixed 2009-01-22 0519, not the clock of the replay, and no request id or generated identifier is part of the comparison.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a b2bi client at it (awsJson1_0, POST /createmappingstarttemplate).
2. Call CreateStarterMappingTemplate with mappingType="JSONATA" and templateDetails={"x12": {"transactionSet": "X12_850", "version": "VERSION_4010"}} exactly as fixture b2bi-mapping-template-and-test-mapping step task#1 records it (step task#2 is the same cluster's second call).
3. json.loads the returned `mappingTemplate` and read interchanges[0]: observe ISA_02/ISA_04 "PLACEHOLDER" (recorded: ten spaces), ISA_05/ISA_07 "PLACEHOLDER" (recorded: "ZZ"), ISA_06/ISA_08 "PLACEHOLDER" (recorded: a trading-party id padded to 15 characters), ISA_09/ISA_10 "PLACEHOLDER" (recorded: YYMMDD / HHMM), ISA_13 "000000001" (recorded: a nine-digit control number).
4. Read interchanges[0].functional_groups[0]: observe GS_02/GS_03/GS_04/GS_05 "PLACEHOLDER" and GS_06 "1" where the recording carries concrete application codes, CCYYMMDD / HHMM and the six-digit "000001".
5. Compare the whole returned string against the recorded template: the transaction body (BEG_01..BEG_12, CUR_01..CUR_09, ...) already matches as the bare "PLACEHOLDER", so the diff is the envelope values alone.
6. Replay to confirm: replay_wire_corpus() and check fixture b2bi-mapping-template-and-test-mapping, steps task#1 and task#2 (both must pass; the cluster key is service=b2bi|CreateStarterMappingTemplate|status=200->200|keys=$.mappingTemplate).
