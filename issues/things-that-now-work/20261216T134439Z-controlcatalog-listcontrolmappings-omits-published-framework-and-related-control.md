Issue-Source: trace-sweep-divergence
Issue-Trace: controlcatalog-catalog-list-control-mappings
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: controlcatalog-catalog-list-control-mappings
Issue-Shape-Id: com.amazonaws.controlcatalog#ControlCatalog
Issue-Key: controlcatalog|ListControlMappings|2xx->2xx|$.ControlMappings[*]
Issue-Finder-Service: com.amazonaws.controlcatalog#ControlCatalog
Issue-Trace-Services: com.amazonaws.controlcatalog#ControlCatalog
Issue-Commit: 009bb956f78b297e74d397e5e732e511d12d44bc

# controlcatalog ListControlMappings omits published FRAMEWORK and RELATED_CONTROL mappings for ten control ARNs

> _Note: this issue was identified against the code base at commit `009bb956f78b297e74d397e5e732e511d12d44bc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

> _Resolution: causes 1 to 5 are closed as far as this checkout's recordings reach. The
> published mapping table now records, for each of those five control ARNs, every row this
> repo's recordings quote for it — including the rows the publication places AFTER a row
> nothing can be served in the place of, which is what the truncation was: the control over
> a security-group rule opening a remote administration port (cause 4) has a published set
> of its own instead of the objective cross-walk, and the two framework designators its and
> cause 2's rows name (`CIS-AWS-Benchmark-v1.2`, `ACSC-Essential-Eight-Nov-2022`) are
> published designators. The substituted COMMON_CONTROL rows are gone: a row now names its
> target by the identifier the CATALOG publishes for it (the Cognito control's row names the
> authentication-risk common control the recording names), and a control whose published
> COMMON_CONTROL row names a common control this crate holds no published identifier for
> carries no COMMON_CONTROL row at all, rather than one minted from a slug or one naming the
> common control the catalog publishes a different control against._
>
> _Rows of those five sets that no recording in this checkout quotes stay ABSENT rather than
> minted, and a place the publication gives a row this crate cannot name (a related control
> or a common control the catalog does not publish here) is a place nothing is served in, so
> the rows after it close up and their index is one or more lower than the publication's._
>
> _Causes 6 to 10 are NOT closed, for the reason the earlier bundle
> `issues/things-that-now-work/20261207T221054Z-...` already recorded: each names a control
> ARN the catalog's own control table does not publish, and a mapping set is published per
> control, so serving rows under an ARN `GetControl` reports as nonexistent would report
> relationships for a control the catalog denies. Publishing those five controls needs their
> published records (name, description, behaviour, severity, implementation, designator,
> scope and deployable regions), which no recording quoted anywhere in this checkout carries
> — that gap is
> `issues/things-that-do-not-work/20261206T113223Z-controlcatalog-getcontrol-serves-an-incomplete-control-catalog-unknown.md`.
> Once a control's published record is recorded, its mapping set belongs in
> `services/service-com-amazonaws-controlcatalog-controlcatalog/src/state/published_control_mappings.rs`
> beside the five sets already there._

## Operation
ListControlMappings

## Description
This issue bundles 10 net-new causes with ONE shared fault: for a ListControlMappings request filtered to a single published control ARN, the emulator answers HTTP 200 with a well-formed ControlMappingsResponse whose `ControlMappings` list is not the control's published mapping set. Two symptoms recur, and both come from the same mapping table: (a) the page is TRUNCATED — the published FRAMEWORK, COMMON_CONTROL and RELATED_CONTROL entries past a certain index are simply absent, in several causes leaving the entire page empty; (b) the entries that ARE served are the wrong mappings — a published COMMON_CONTROL entry is replaced by a FRAMEWORK entry (or vice versa), and a served CommonControl.CommonControlArn names a 25-hex-digit identifier that is not a catalog-assigned common-control id. The status, the envelope, the `ControlArn` echo and the union discriminators are all serialized correctly; only the set and contents of the mappings diverge.

AWS: Smithy (services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json) ListControlMappings -> POST /list-control-mappings, output `ControlMappings` REQUIRED list of `ControlMapping`, paginated (inputToken NextToken / outputToken NextToken / pageSize MaxResults / items ControlMappings); input `Filter` -> ControlMappingFilter.ControlArns (length 1..1) "only mappings associated with these controls are returned". `ControlMapping` = ControlArn (required), MappingType (required enum), Mapping (required union of Framework | CommonControl | RelatedControl). `FrameworkMappingDetails` = Name (required, length 3..250, "the name of the compliance framework that the control maps to") + Item (required, length 3..250, "the specific item or requirement within the framework"). `CommonControlMappingDetails.CommonControlArn` required, pattern ^arn:(aws(?:[-a-z]*)?):controlcatalog:::common-control/[0-9a-z]+$. `RelatedControlMappingDetails` carries the related ControlArn plus a RelationType (ALTERNATIVE / COMPLEMENTARY). The model does not enumerate catalog content, so the mapping set published for a given control ARN is recorded behavior only: the recorded 200 response is the requirement, and for a filtered read the response must contain exactly the mappings the catalog publishes for that control, each with the published MappingType and the published framework item / common-control ARN / related-control ARN and RelationType. There is no request-derived or per-run variable part in a mapping, so any missing, extra or substituted entry is a defect.
Emulator: HTTP 200 with a short or empty `ControlMappings` list for the filtered control, and, where entries are served, entries drawn from a different mapping class than the published one, including CommonControl entries whose CommonControlArn is a minted 25-hex-digit id rather than a catalog-assigned common-control id.
Why: ListControlMappings is the only way a client can answer "which framework requirements does this control satisfy, and which common control does it implement". A client building a compliance cross-reference (control -> NIST-SP-800-53-r5 / PCI-DSS / ISO-IEC-27001 / FedRAMP / CRI-Profile items) gets an under-populated or wrong matrix and silently reports requirements as uncovered, or attributes a control to the wrong framework item. A minted common-control ARN does not resolve against ListCommonControls, so joining mappings to the common-control taxonomy yields a dangling reference rather than an error.
Fix: the ListControlMappings mapping table / seed state for these control ARNs (the per-control mapping rows and their MappingType-to-Mapping pairing), plus whatever truncates the per-control mapping set before it reaches the paginated envelope. Not the serializer: the envelope, the union discriminators, the ARN echo and the pagination all serialize correctly.
Traces: the 10 fixture steps named per cause below, all on fixture controlcatalog-catalog-list-control-mappings. ALL TEN must be re-replayed to confirm a fix; the representative step alone exercises one control's mapping row.

Cause 1 of 10: control arn:aws:controlcatalog:::control/1038h7d21e6g8i10g6v3xsssi. AWS (recorded): mapping at index 14 is MappingType RELATED_CONTROL with RelatedControl {ControlArn control/2gs4kuel872d33kk0902oapl7, RelationType ALTERNATIVE}, followed by FRAMEWORK entries NIST-SP-800-53-r5 AC-3, NIST-SP-800-53-r5 AC-12, ISO-IEC-27001:2013-Annex-A A.9.2.3, PCI-DSS-v3.2.1 8.2, PCI-DSS-v4.0 8.2.5 and a COMMON_CONTROL entry for common-control/8vtkbmh266wkjbvuxcy20tfa2, through index 29. Emulator: index 14 is a COMMON_CONTROL entry naming minted common-control/c07785c59b5622421b172680b, and indices 15-29 are absent entirely. Traces: controlcatalog-catalog-list-control-mappings#task#1.

Cause 2 of 10: control arn:aws:controlcatalog:::control/1ks6hwrtiiia8t2djn1iys62x. AWS (recorded): index 5 is COMMON_CONTROL for common-control/1d01qjgc798y7qvapb22amb3a, and indices 12-41 carry the control's RELATED_CONTROL (ALTERNATIVE to control/6a9yf7cegptk35qdpp1a67h8y) and FRAMEWORK entries (CCCS-Medium-Cloud-Control-May-2019 SC-7(3), ACSC-ISM-02-Mar-2023 ISM-1181, CRI-Profile-v2.2 PR.AA-01.02, FedRAMP-r5 SC-7 (3), ACSC-Essential-Eight-Nov-2022 ACSC-EE-ML3-5.4, ...). Emulator: index 5 names minted common-control/6d065603c6217bcc002df2d31, and indices 12-41 are absent — 30 published mappings dropped. Traces: controlcatalog-catalog-list-control-mappings#task#2.

Cause 3 of 10: control arn:aws:controlcatalog:::control/27lgd3oknluio5kzcl324kr0d. AWS (recorded): index 1 is COMMON_CONTROL for common-control/be13otgkbmy60qc52qmdvq7ko; index 3 is RELATED_CONTROL {control/ywt2dac1mdoeffk216hldg2q, COMPLEMENTARY}; index 5 is FRAMEWORK CRI-Profile-v2.2 PR.PS-04.02. Emulator: index 1 is FRAMEWORK ISO-IEC-27001:2022-Annex-A 8.9, index 3 is FRAMEWORK CRI-Profile-v2.2 PR.PS-04.02, and index 5 is an extra COMMON_CONTROL entry for common-control/ez1ccu4xkxrmlekcvjqo3jk59 — the published COMMON_CONTROL and RELATED_CONTROL entries are displaced by framework rows. Traces: controlcatalog-catalog-list-control-mappings#task#3.

Cause 4 of 10: control arn:aws:controlcatalog:::control/39o509cq5imkyls30q7qc6ynd. AWS (recorded): index 0 is FRAMEWORK FedRAMP-r5 'SC-7 (5)'; index 2 FRAMEWORK CIS-AWS-Benchmark-v1.2 '4.2'; index 4 FRAMEWORK FedRAMP-r4 'SC-7 (5)'; index 9 FRAMEWORK CIS-v7.1 '12.4'; index 10 RELATED_CONTROL {control/5z82gribzptw1rdfcau8z9z7w, COMPLEMENTARY}; 33 indices in total. Emulator: index 0 is a COMMON_CONTROL entry naming minted common-control/a9507747aa66ba72738f37bda, and the remaining indices carry different framework items (FedRAMP-r4 SC-7, NIST-CSF-v1.1 PR.AC-5, ISO-IEC-27001:2022-Annex-A 8.20, ...) in place of the published ones. Traces: controlcatalog-catalog-list-control-mappings#task#4.

Cause 5 of 10: control arn:aws:controlcatalog:::control/45du52gha9l59sznumimptmcj. AWS (recorded): indices 8-12 are RELATED_CONTROL {control/bmnq0zblbrnn2ee921xh24pn2, ALTERNATIVE} and FRAMEWORK FedRAMP-r4 SI-12, NIST-SP-800-53-r5 SI-12, FedRAMP-r5 SI-12, PCI-DSS-v4.0 3.2.1. Emulator: the page stops before index 8 — all five are absent. Traces: controlcatalog-catalog-list-control-mappings#task#5.

Cause 6 of 10: control arn:aws:controlcatalog:::control/55i15zi1ernedla1x1ymgz3gb. AWS (recorded): six mappings — FRAMEWORK CRI-Profile-v2.2 PR.IR-03.01 and PR.IR-04.02, ACSC-ISM-02-Mar-2023 ISM-1579, ISO-IEC-27001:2013-Annex-A A.12.1.3, RELATED_CONTROL {control/keijcuz1a7n70grfn62tb2jj, ALTERNATIVE} and COMMON_CONTROL common-control/dchokxd0zjgz3nmih9mal12jw. Emulator: the filtered page is EMPTY — all six absent. Traces: controlcatalog-catalog-list-control-mappings#task#6.

Cause 7 of 10: control arn:aws:controlcatalog:::control/5w9ie29h0nydz0kiqjaw8f5wg. AWS (recorded): 16 mappings — COMMON_CONTROL common-control/30mf4xxk2johagsi97ynxz8ae and common-control/ez1ccu4xkxrmlekcvjqo3jk59, FRAMEWORK CMMC-Level2 CM.L2-3.4.2, SSAE-18-SOC-2-Oct-2023 A1.1, NIST-SP-800-171-r2 3.4.2, CCCS-Medium-Cloud-Control-May-2019 CM-6, NIST-CSF-v1.1 PR.IP-3, FedRAMP-r5 CM-6, and nine more. Emulator: the filtered page is EMPTY. Traces: controlcatalog-catalog-list-control-mappings#task#7.

Cause 8 of 10: control arn:aws:controlcatalog:::control/6m6ffltyr8ddio6ocdabw8xak. AWS (recorded): 18 mappings — FRAMEWORK AWS-WAF-v10 REL09-BP01, NIST-SP-800-53-r5 CP-10(2) and CP-9, FedRAMP-r5 CP-9, FedRAMP-r4 CP-9, CRI-Profile-v2.2 RC.RP-01.01, COMMON_CONTROL common-control/5nzyjix1vm9734750ghlfxew7 and common-control/69j1wukdrzz7wubby8863bwed, and ten more. Emulator: the filtered page is EMPTY (the same empty answer is served for the second step of this cluster). Traces: controlcatalog-catalog-list-control-mappings#task#8 (also task#10).

Cause 9 of 10: control arn:aws:controlcatalog:::control/7e2vbhsghm8rh3nveq0kft19u. AWS (recorded): 11 mappings — FRAMEWORK CRI-Profile-v2.2 PR.IR-04.02 and PR.IR-03.01, ACSC-ISM-02-Mar-2023 ISM-1580, NIST-SP-800-53-r5 SI-13(5), AWS-WAF-v10 REL13-BP05, RELATED_CONTROL {control/dluqcbql2n5lgummqhdfjdntg, ALTERNATIVE} and {control/22yu4cabtvco34emorco1lgiu, COMPLEMENTARY}, COMMON_CONTROL common-control/dchokxd0zjgz3nmih9mal12jw, and three more. Emulator: the filtered page is EMPTY. Traces: controlcatalog-catalog-list-control-mappings#task#9.

Cause 10 of 10: control arn:aws:controlcatalog:::control/8s5b7drmv03d0viy7kzxzzy0y. AWS (recorded): 24 mappings — FRAMEWORK FedRAMP-r5 CM-8, CIS-v8.0 1.1, CIS-v7.1 1.5, NIST-SP-800-171-r2 3.4.1, PCI-DSS-v4.0 12.5.1, ACSC-ISM-02-Mar-2023 ISM-0336, PCI-DSS-v3.2.1 12.5.1, COMMON_CONTROL common-control/gr180qll01cux9k41amnf002, and sixteen more. Emulator: the filtered page is EMPTY (same for the second step of this cluster). Traces: controlcatalog-catalog-list-control-mappings#task#11 (also task#14).

Relation to open issues: every previously filed controlcatalog ListControlMappings issue is RESOLVED (e.g. 20261125T195946Z "serves a synthesized mapping set for ten published controls", 20261129T210722Z "substitutes and truncates published mappings for nine control ARNs", 20261207T221054Z "returns an empty mapping set for filtered controls"). A resolved issue never covers a failure, and the replay reports all ten clusters above as UNOWNED with no stub, so these control ARNs are not covered by anything currently open and must be fixed and re-replayed on their own steps.

## Evidence
All 10 clusters: verdict=mismatch, expected_status 200, actual_status 200, stub_path empty, owned_by empty, service controlcatalog, operation ListControlMappings, fixture controlcatalog-catalog-list-control-mappings.

1. task#1 (divergence_key keys $.ControlMappings[14]..[29]): $.ControlMappings[14]: expected {'ControlArn': 'arn:aws:controlcatalog:::control/1038h7d21e6g8i10g6v3xsssi', 'Mapping': {'RelatedControl': {'ControlArn': 'arn:aws:controlcatalog:::control/2gs4kuel872d33kk0902oapl7', 'RelationType': 'ALTERNATIVE'}}, 'MappingType': 'RELATED_CONTROL'}, got {'MappingType': 'COMMON_CONTROL', 'Mapping': {'CommonControl': {'CommonControlArn': 'arn:aws:controlcatalog:::common-control/c07785c59b5622421b172680b'}}}; $.ControlMappings[15..29]: expected FRAMEWORK NIST-SP-800-53-r5 AC-3 / AC-12, ISO-IEC-27001:2013-Annex-A A.9.2.3, PCI-DSS-v3.2.1 8.2, PCI-DSS-v4.0 8.2.5, COMMON_CONTROL 8vtkbmh266wkjbvuxcy20tfa2 ..., got None.
2. task#2 (keys $.ControlMappings[5],[12]..[41]): [5] expected COMMON_CONTROL common-control/1d01qjgc798y7qvapb22amb3a, got COMMON_CONTROL common-control/6d065603c6217bcc002df2d31; [12] expected RELATED_CONTROL ALTERNATIVE control/6a9yf7cegptk35qdpp1a67h8y, got None; [13]-[41] expected FRAMEWORK CCCS-Medium-Cloud-Control-May-2019 SC-7(3), ACSC-ISM-02-Mar-2023 ISM-1181, CRI-Profile-v2.2 PR.AA-01.02, FedRAMP-r5 'SC-7 (3)', ACSC-Essential-Eight-Nov-2022 ACSC-EE-ML3-5.4 ..., got None.
3. task#3 (keys [1],[3],[5]): [1] expected COMMON_CONTROL be13otgkbmy60qc52qmdvq7ko, got FRAMEWORK ISO-IEC-27001:2022-Annex-A 8.9; [3] expected RELATED_CONTROL COMPLEMENTARY control/ywt2dac1mdoeffk216hldg2q, got FRAMEWORK CRI-Profile-v2.2 PR.PS-04.02; [5] expected FRAMEWORK CRI-Profile-v2.2 PR.PS-04.02, got extra COMMON_CONTROL ez1ccu4xkxrmlekcvjqo3jk59.
4. task#4 (33 keys): [0] expected FRAMEWORK FedRAMP-r5 'SC-7 (5)', got COMMON_CONTROL a9507747aa66ba72738f37bda; [2] expected CIS-AWS-Benchmark-v1.2 '4.2', got FedRAMP-r4 'SC-7'; [4] expected FedRAMP-r4 'SC-7 (5)', got NIST-CSF-v1.1 'PR.AC-5'; [9] expected CIS-v7.1 '12.4', got ISO-IEC-27001:2022-Annex-A '8.20'; [10] expected RELATED_CONTROL COMPLEMENTARY control/5z82gribzptw1rdfcau8z9z7w, got a different entry.
5. task#5 (keys [8]-[12]): all five expected entries got None (RELATED_CONTROL ALTERNATIVE control/bmnq0zblbrnn2ee921xh24pn2; FRAMEWORK FedRAMP-r4 SI-12; NIST-SP-800-53-r5 SI-12; FedRAMP-r5 SI-12; PCI-DSS-v4.0 3.2.1).
6. task#6 (keys [0]-[5]): all six expected entries got None.
7. task#7 (keys [0]-[15]): all 16 expected entries got None.
8. task#8 (keys [0]-[17], affected also task#10): all 18 expected entries got None.
9. task#9 (keys [0]-[10]): all 11 expected entries got None.
10. task#11 (keys [0]-[23], affected also task#14): all 24 expected entries got None.

Model citation: smithy_query query=operation operation=ListControlMappings and query=shape shape=ControlMapping,Mapping,FrameworkMappingDetails,CommonControlMappingDetails,ControlMappingFilter on services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json -> POST /list-control-mappings, output ControlMappings required list, paginated; ControlMapping.ControlArn/MappingType/Mapping all required; Mapping is a union Framework|CommonControl|RelatedControl; CommonControlMappingDetails.CommonControlArn pattern ^arn:(aws(?:[-a-z]*)?):controlcatalog:::common-control/[0-9a-z]+$; ControlMappingFilter.ControlArns length 1..1, "only mappings associated with these controls are returned". Catalog content is not modeled, so the recorded 200 responses supply the published mapping sets (recorded behavior only).

## Steps to Reproduce
1. Clone the repository, boot the emulator built from this checkout, then replay the bound wire corpus (trace set simparity-wire-aws-v1) with replay_wire_corpus().
2. Fixture controlcatalog-catalog-list-control-mappings drives POST /list-control-mappings (controlcatalog ListControlMappings), one step per published control ARN filter. Every step answers HTTP 200 with a well-formed envelope, so the divergence is only visible by comparing the `ControlMappings` list element-by-element — never by status.
3. Representative: run step task#1 (filter ControlArns=[arn:aws:controlcatalog:::control/1038h7d21e6g8i10g6v3xsssi]) and compare the returned ControlMappings with the recorded response. Entry 14 comes back as a COMMON_CONTROL naming a 25-hex-digit common-control id instead of the published RELATED_CONTROL (ALTERNATIVE to control/2gs4kuel872d33kk0902oapl7), and entries 15 through 29 are missing entirely.
4. Repeat for steps task#2, task#3, task#4, task#5, task#6, task#7, task#8, task#9 and task#11 of the same fixture, each filtered to the control ARN named in the matching cause above.
5. Note the two failure modes are not independent fixes: task#6, task#7, task#8, task#9 and task#11 return an EMPTY ControlMappings page for a valid single-ARN filter, while task#1, task#2, task#3 and task#4 return entries of the wrong mapping class (including minted common-control ARNs) ahead of the truncation point.
6. Re-replay all ten steps (plus the cluster members task#10 and task#14) to confirm a fix; replaying only the representative leaves nine causes unexercised.
