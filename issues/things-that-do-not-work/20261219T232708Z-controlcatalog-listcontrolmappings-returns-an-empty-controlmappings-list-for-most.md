Issue-Source: trace-sweep-divergence
Issue-Trace: controlcatalog-catalog-list-control-mappings
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: controlcatalog-catalog-list-control-mappings
Issue-Shape-Id: com.amazonaws.controlcatalog#ControlCatalog
Issue-Key: controlcatalog|ListControlMappings|2xx->2xx|$.ControlMappings[*]
Issue-Finder-Service: com.amazonaws.controlcatalog#ControlCatalog
Issue-Trace-Services: com.amazonaws.controlcatalog#ControlCatalog
Issue-Commit: ac620ca9e3cd0994dce4c2df9898107d85231d05

# ListControlMappings returns an empty ControlMappings list for most controls

> _Note: this issue was identified against the code base at commit `ac620ca9e3cd0994dce4c2df9898107d85231d05`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListControlMappings

## Description
This issue bundles 10 net-new causes that share ONE fault: for a ListControlMappings read filtered to a single control ARN, the emulator answers HTTP 200 with a well-formed envelope whose required `ControlMappings` list is EMPTY (every recorded mapping row compares as `got None`), where AWS returns the control's published mapping set. The status code, the content type and the `NextToken` handling are all correct; only the rows are absent. Ten different control ARNs are affected, and the number of rows AWS returns for them ranges from 4 to 39, so this is not a pagination/`MaxResults` truncation but a state/seed gap: the emulator holds no mapping rows at all for these controls.

AWS: Smithy (services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json) ListControlMappings -> POST /list-control-mappings, HTTP 200, output `ControlMappings` is a REQUIRED list of `ControlMapping`; paginated (inputToken/outputToken NextToken, pageSize MaxResults range 1..1000, items ControlMappings); input `Filter` is a `ControlMappingFilter` whose `ControlArns` (length 1..1) narrows the result to one control. `ControlMapping` = ControlArn (required, pattern ^arn:(aws(?:[-a-z]*)?):(controlcatalog|controltower):[a-zA-Z0-9-]*::control/[0-9a-zA-Z_\-]+$), MappingType (required, enum FRAMEWORK | COMMON_CONTROL | RELATED_CONTROL) and Mapping (required). The catalog's contents are not enumerated in the model, so the recorded 200 response is the requirement (recorded behavior only): a read filtered to a control must return exactly that control's published mappings, across all three MappingType values.
Emulator: HTTP 200 with an empty ControlMappings list for each of the ten controls below.
Why: a client enumerating a control's compliance-framework coverage, its related controls, or the common controls it implements sees zero mappings and concludes the control maps to nothing. Any mapping-driven feature (framework-coverage reports, control-to-common-control joins, alternative/complementary control suggestions) silently produces an empty result instead of failing, so the client cannot distinguish "no mappings" from "catalog not loaded".
Fix: the control-mapping seed/state table for ControlCatalog (the rows these ten control ARNs own), not the ListControlMappings handler's serializer or filter — the envelope, the 200 status and the single-ARN filter narrowing are all correct, and the handler already returns a well-formed empty list.
Traces: the 10 fixture steps named per cause below, all on fixture controlcatalog-catalog-list-control-mappings. ALL TEN must be re-replayed to confirm a fix; replaying only the representative leaves nine controls unexercised.

Cause 1 of 10: control arn:aws:controlcatalog:::control/55i15zi1ernedla1x1ymgz3gb. AWS (recorded): 6 mappings — FRAMEWORK CRI-Profile-v2.2 PR.IR-03.01, FRAMEWORK CRI-Profile-v2.2 PR.IR-04.02, FRAMEWORK ACSC-ISM-02-Mar-2023 ISM-1579, FRAMEWORK ISO-IEC-27001:2013-Annex-A A.12.1.3, RELATED_CONTROL control/keijcuz1a7n70grfn62tb2jj RelationType ALTERNATIVE, COMMON_CONTROL common-control/dchokxd0zjgz3nmih9mal12jw. Emulator: empty list (indices 0-5 all None). Traces: controlcatalog-catalog-list-control-mappings#task#6.

Cause 2 of 10: control arn:aws:controlcatalog:::control/5w9ie29h0nydz0kiqjaw8f5wg. AWS (recorded): 16 mappings, mixing COMMON_CONTROL rows (common-control/30mf4xxk2johagsi97ynxz8ae, common-control/ez1ccu4xkxrmlekcvjqo3jk59) with FRAMEWORK rows (CMMC-Level2 CM.L2-3.4.2, SSAE-18-SOC-2-Oct-2023 A1.1, NIST-SP-800-171-r2 3.4.2, CCCS-Medium-Cloud-Control-May-2019 CM-6, NIST-CSF-v1.1 PR.IP-3, FedRAMP-r5 CM-6, ...). Emulator: empty list (indices 0-15 all None). Traces: controlcatalog-catalog-list-control-mappings#task#7.

Cause 3 of 10: control arn:aws:controlcatalog:::control/6m6ffltyr8ddio6ocdabw8xak. AWS (recorded): 18 mappings — FRAMEWORK AWS-WAF-v10 REL09-BP01, NIST-SP-800-53-r5 CP-10(2) and CP-9, FedRAMP-r5 CP-9, FedRAMP-r4 CP-9, CRI-Profile-v2.2 RC.RP-01.01, plus COMMON_CONTROL common-control/5nzyjix1vm9734750ghlfxew7 and common-control/69j1wukdrzz7wubby8863bwed. Emulator: empty list (indices 0-17 all None). Traces: controlcatalog-catalog-list-control-mappings#task#8.

Cause 4 of 10: control arn:aws:controlcatalog:::control/7e2vbhsghm8rh3nveq0kft19u. AWS (recorded): 11 mappings — FRAMEWORK CRI-Profile-v2.2 PR.IR-04.02 and PR.IR-03.01, ACSC-ISM-02-Mar-2023 ISM-1580, NIST-SP-800-53-r5 SI-13(5), AWS-WAF-v10 REL13-BP05, RELATED_CONTROL control/dluqcbql2n5lgummqhdfjdntg ALTERNATIVE and control/22yu4cabtvco34emorco1lgiu COMPLEMENTARY, COMMON_CONTROL common-control/dchokxd0zjgz3nmih9mal12jw. Emulator: empty list (indices 0-10 all None). Traces: controlcatalog-catalog-list-control-mappings#task#9.

Cause 5 of 10: control arn:aws:controlcatalog:::control/8s5b7drmv03d0viy7kzxzzy0y. AWS (recorded): 25 mappings — FRAMEWORK FedRAMP-r5 CM-8, CIS-v8.0 1.1, CIS-v7.1 1.5, NIST-SP-800-171-r2 3.4.1, PCI-DSS-v4.0 12.5.1, PCI-DSS-v3.2.1 12.5.1, ACSC-ISM-02-Mar-2023 ISM-0336, plus COMMON_CONTROL common-control/gr180qll01cux9k41amnf002 and further rows. Emulator: empty list (indices 0-24 all None). Traces: controlcatalog-catalog-list-control-mappings#task#11.

Cause 6 of 10: control arn:aws:controlcatalog:::control/9ie52b5sd3nrjl5lu7j0bxrwm — the largest affected set. AWS (recorded): 39 mappings — FRAMEWORK SSAE-18-SOC-2-Oct-2023 CC6.1, CIS-v8.0 4.1, NIST-CSF-v1.1 PR.DS-2, CCCS-Medium-Cloud-Control-May-2019 SC-12, NIST-SP-800-53-r5 SC-17, CMMC-Level2 SC.L2-3.13.11, FedRAMP-r4 SC-8 (1), FedRAMP-r5 SC-12, and 31 more. Emulator: empty list (indices 0-38 all None). Traces: controlcatalog-catalog-list-control-mappings#task#12.

Cause 7 of 10: control arn:aws:controlcatalog:::control/a9mpmzqyklwdbinywnq7eyq7j. AWS (recorded): 26 mappings — FRAMEWORK ACSC-Essential-Eight-Nov-2022 ACSC-EE-ML1-8.1 / ML2-8.3 / ML3-8.1, PCI-DSS-v3.2.1 9.5.1, FedRAMP-r4 CP-9 (5), CCCS-Medium-Cloud-Control-May-2019 SI-12, RELATED_CONTROL control/aoi5jz1831bcn8vt9kt40x2fi COMPLEMENTARY, COMMON_CONTROL common-control/5nzyjix1vm9734750ghlfxew7. Emulator: empty list (indices 0-25 all None). Traces: controlcatalog-catalog-list-control-mappings#task#13.

Cause 8 of 10: control arn:aws:controlcatalog:::control/azjkoa34w6evavp2e88hk9tds. AWS (recorded): 24 mappings — FRAMEWORK ACSC-ISM-02-Mar-2023 ISM-0457, CIS-v7.1 14.8, CIS-v8.0 3.11, CCCS-Medium-Cloud-Control-May-2019 SC-28(1) and SC-13, SSAE-18-SOC-2-Oct-2023 CC6.1 and CC6.7, FedRAMP-r5 SC-28 (1), and further rows. Emulator: empty list (indices 0-23 all None). Traces: controlcatalog-catalog-list-control-mappings#task#14.

Cause 9 of 10: control arn:aws:controlcatalog:::control/bkgka7c3b9hdcd9p20oz9r3gl. AWS (recorded): 21 mappings — FRAMEWORK CIS-v8.0 3.11, CIS-v7.1 14.8, ISO-IEC-27001:2013-Annex-A A.18.1.3, FedRAMP-r5 SC-28 (1), FedRAMP-r4 SC-28 (1), PCI-DSS-v4.0.1 2.2.1, ACSC-ISM-02-Mar-2023 ISM-1059, RELATED_CONTROL control/do2podvuuqioqdro24fny7tbf ALTERNATIVE. Emulator: empty list (indices 0-20 all None). Traces: controlcatalog-catalog-list-control-mappings#task#15.

Cause 10 of 10: control arn:aws:controlcatalog:::control/dr2xzx1mnwnsbf8cjujdjawzl. AWS (recorded): 9 mappings — RELATED_CONTROL control/5fxf0o3gudiek51oibapykn0l ALTERNATIVE, COMMON_CONTROL common-control/drgogah6y58ptiley7w9f0muo and common-control/1d01qjgc798y7qvapb22amb3a, FRAMEWORK PCI-DSS-v4.0 2.2.1, PCI-DSS-v4.0.1 2.2.1, CRI-Profile-v2.2 PR.PS-01.01, PR.IR-01.01 and DE.CM-01.03. Emulator: empty list (indices 0-8 all None). Traces: controlcatalog-catalog-list-control-mappings#task#18.

Relation to open issues: several controlcatalog issues are open (ListCommonControls empty page, GetControl incomplete catalog, ListControls paraphrased rows, control records' CreateTime/DeployableRegions), but NONE of them is a ListControlMappings issue and none carries the replay keys task#6/#7/#8/#9/#11/#12/#13/#14/#15/#18, which the replay reports as UNOWNED. Closing any of those does not close these ten.

## Evidence
All 10 clusters: verdict=mismatch, expected_status 200, actual_status 200, stub_path empty, owned_by empty, service controlcatalog, operation ListControlMappings, fixture controlcatalog-catalog-list-control-mappings.

1. task#6 (6 keys, affected_count 1): $.ControlMappings[0]: missing (expected {'ControlArn': 'arn:aws:controlcatalog:::control/55i15zi1ernedla1x1ymgz3gb', 'Mapping': {'Framework': {'Item': 'PR.IR-03.01', 'Name': 'CRI-Profile-v2.2'}}, 'MappingType': 'FRAMEWORK'}, got None); [1] RELATED_CONTROL control/keijcuz1a7n70grfn62tb2jj ALTERNATIVE got None; [2] CRI-Profile-v2.2 PR.IR-04.02 got None; [3] ACSC-ISM-02-Mar-2023 ISM-1579 got None; [4] ISO-IEC-27001:2013-Annex-A A.12.1.3 got None; [5] COMMON_CONTROL common-control/dchokxd0zjgz3nmih9mal12jw got None.
2. task#7 (16 keys, affected_count 2 — also task#17): $.ControlMappings[0..15] all missing for control/5w9ie29h0nydz0kiqjaw8f5wg, e.g. [0] COMMON_CONTROL common-control/30mf4xxk2johagsi97ynxz8ae got None, [1] FRAMEWORK CMMC-Level2 CM.L2-3.4.2 got None.
3. task#8 (18 keys, affected_count 2 — also task#10): $.ControlMappings[0..17] all missing for control/6m6ffltyr8ddio6ocdabw8xak, e.g. [0] FRAMEWORK AWS-WAF-v10 REL09-BP01 got None, [3] COMMON_CONTROL common-control/5nzyjix1vm9734750ghlfxew7 got None.
4. task#9 (11 keys): $.ControlMappings[0..10] all missing for control/7e2vbhsghm8rh3nveq0kft19u, e.g. [5] RELATED_CONTROL control/dluqcbql2n5lgummqhdfjdntg ALTERNATIVE got None.
5. task#11 (25 keys): $.ControlMappings[0..24] all missing for control/8s5b7drmv03d0viy7kzxzzy0y, e.g. [7] COMMON_CONTROL common-control/gr180qll01cux9k41amnf002 got None.
6. task#12 (39 keys): $.ControlMappings[0..38] all missing for control/9ie52b5sd3nrjl5lu7j0bxrwm.
7. task#13 (26 keys): $.ControlMappings[0..25] all missing for control/a9mpmzqyklwdbinywnq7eyq7j.
8. task#14 (24 keys): $.ControlMappings[0..23] all missing for control/azjkoa34w6evavp2e88hk9tds.
9. task#15 (21 keys): $.ControlMappings[0..20] all missing for control/bkgka7c3b9hdcd9p20oz9r3gl.
10. task#18 (9 keys): $.ControlMappings[0..8] all missing for control/dr2xzx1mnwnsbf8cjujdjawzl.

No key in any of the ten clusters reports an `extra` row, i.e. the emulator returned nothing rather than returning wrong rows — the divergence is the absence of the whole list.

Model citation: smithy_query query=operation operation=ListControlMappings and query=shape shape=ControlMapping,MappingType,ControlMappingFilter on services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json -> POST /list-control-mappings, HTTP 200, output ControlMappings REQUIRED list, paginated (MaxResults 1..1000); ControlMapping.ControlArn/MappingType/Mapping all required; MappingType enum = FRAMEWORK, COMMON_CONTROL, RELATED_CONTROL. Catalog contents are recorded behavior only.

## Steps to Reproduce
1. Clone the repository, boot the emulator built from this checkout, then replay the bound wire corpus (trace set simparity-wire-aws-v1) with replay_wire_corpus().
2. Fixture controlcatalog-catalog-list-control-mappings drives POST /list-control-mappings (controlcatalog ListControlMappings) once per step, each step filtering on one control ARN via Filter.ControlArns.
3. Representative: run step task#6 (Filter.ControlArns = [arn:aws:controlcatalog:::control/55i15zi1ernedla1x1ymgz3gb]). The response is HTTP 200 but ControlMappings is empty; AWS returns 6 rows for that control (4 FRAMEWORK, 1 RELATED_CONTROL, 1 COMMON_CONTROL).
4. Repeat for task#7, task#8, task#9, task#11, task#12, task#13, task#14, task#15 and task#18 — each filters on a different control ARN and each returns an empty list where AWS returns between 9 and 39 rows.
5. Confirm this is not pagination: the requests do not cap MaxResults below the recorded row count, and no NextToken is returned, so the emulator is reporting the control as having no mappings at all.
6. Re-replay ALL TEN steps to confirm a fix; replaying only task#6 leaves nine controls unexercised.
