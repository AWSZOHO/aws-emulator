Issue-Source: trace-sweep-divergence
Issue-Trace: controlcatalog-catalog-list-common-controls
Issue-Step: task#41
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: controlcatalog-catalog-list-common-controls
Issue-Shape-Id: com.amazonaws.controlcatalog#ControlCatalog
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/2yc35ur3imug41z6r0vzz6oap"].Description
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/2yc35ur3imug41z6r0vzz6oap"].Name
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/e3f0gb7mtp8fs0b81vqx882w1"].Description
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/e3f0gb7mtp8fs0b81vqx882w1"].Name
Issue-Finder-Service: com.amazonaws.controlcatalog#ControlCatalog
Issue-Trace-Services: com.amazonaws.controlcatalog#ControlCatalog
Issue-Commit: 0d61cdd1b44429b76f094151844ed6d742479b8f

# controlcatalog ListCommonControls serves the wrong Name and Description under published common-control ARNs

> _Note: this issue was identified against the code base at commit `0d61cdd1b44429b76f094151844ed6d742479b8f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCommonControls

## Description
This issue carries 1 cause.

Cause 1 of 1: for the cryptographic key-management objective page of ListCommonControls, the emulator returns the right number of elements with the right catalog-assigned ARNs, but the Name and Description it attaches to two of those ARNs belong to a different common control (the text appears shifted by one position and reworded), so each ARN is published with metadata that is not the metadata the catalog records for it. Fixture controlcatalog-catalog-list-common-controls, step task#41.

AWS: Smithy ListCommonControls -> POST /common-controls, HTTP 200, output member `CommonControls` (CommonControlSummaryList) required; paginated {inputToken NextToken, outputToken NextToken, pageSize MaxResults, items CommonControls}; modeled errors AccessDeniedException 403, InternalServerException 500, ThrottlingException 429, ValidationException 400. Smithy CommonControlSummary requires Arn (CommonControlArn, @length 41..2048, @pattern ^arn:(aws(?:[-a-z]*)?):controlcatalog:::common-control/[0-9a-z]+$), Name, Description, Domain (AssociatedDomainSummary), Objective (AssociatedObjectiveSummary), CreateTime and LastUpdateTime. The model states that each summary's Name is "the name of the common control" and Description is "the description of the common control" — i.e. both are properties OF the entity named by Arn, not of its position in the page. The particular strings are recorded behavior only: the catalog publishes them and nothing in them derives from the request or from account state, so there is no variable part a run may fill in differently and any difference in them is a defect. The recorded response pairs arn:aws:controlcatalog:::common-control/e3f0gb7mtp8fs0b81vqx882w1 with Name 'Key recovery' and Description 'Define, document, and implement procedures for recovering cryptographic keys that have been lost or compromised.', and pairs arn:aws:controlcatalog:::common-control/2yc35ur3imug41z6r0vzz6oap with Name 'Key and certificate management and documentation' and Description 'Implement key and certificate management policies and procedures including inventory tracking, protection, handling, generation, distribution, substitution, storage, rotation, destruction, recovery, usage and sharing of cryptographic keys. Outline custodian responsibilities and acknowledgement requirements.'

Emulator: HTTP 200 (status, envelope and pagination all correct), but under Arn .../e3f0gb7mtp8fs0b81vqx882w1 it serves Name 'Certificate lifecycle management' with Description 'Issue, renew, and revoke the certificates that carry public key material, and track their validity so that an expired or revoked certificate is replaced.', and under Arn .../2yc35ur3imug41z6r0vzz6oap it serves Name 'Key backup and recovery' with Description 'Keep protected copies of cryptographic keys so that the data they protect can be recovered, and restrict the recovery of key material to the parties authorized to perform it.'. Both served descriptions are prose the catalog never publishes for any control, and the 'Key backup and recovery' text is a paraphrase of the record that belongs one slot earlier — the hallmark of an off-by-one association between ARN rows and their text, not of a missing row.

Why: a client uses ListCommonControls to enumerate the framework-independent control vocabulary and then keys its own mapping table by common-control ARN, carrying the Name/Description through to compliance reports and to subsequent GetControl / ListControlMappings calls. Because the ARNs are present and the status is 200, nothing in the client's error handling or presence checks fires; it simply records 'Certificate lifecycle management' against the ARN that AWS publishes as 'Key recovery', mislabels every finding attributed to that control, and any human- or rule-driven decision keyed on the control's text (for example selecting key-recovery controls for an audit scope) picks the wrong control while believing it matched exactly.

Fix: the common-control seed/state table behind the ListCommonControls handler and the code that joins an ARN row to its Name/Description — the text served must be read from the row identified by that Arn rather than from an adjacent row, and the stored strings must be the catalog's published strings rather than regenerated prose. The response envelope, the ARNs, Domain/Objective and the timestamps all serialize correctly on this step, so this is state/association, not serialization and not pagination.

Traces: controlcatalog-catalog-list-common-controls#task#41 (verdict mismatch, expected_status 200, actual_status 200, affected_count 1, stub_path empty, owned_by empty).

Relation to open issues: three ListCommonControls issues are open — 'ListCommonControls returns an empty CommonControls list for every objective filter' (20261030T021409Z-...), 'controlcatalog ListCommonControls drops catalog common controls and mints hex-id ARNs' (20261211T225154Z-...) and 'ListCommonControls: the invalid-filter ValidationException message omits AWS's downstream-exception envelope suffix' (20261102T095923Z-..., error path only). The replay reports this cluster as UNOWNED: no open issue carries its replay key. The first two are about elements that are absent (wholly empty pages, or published rows replaced by minted hex-id ARNs); this step's page has the correct catalog ARNs present and only their Name/Description wrong, so closing either of those issues leaves task#41 failing.

## Evidence
Replay cluster (trace set simparity-wire-aws-v1): fixture controlcatalog-catalog-list-common-controls, step task#41, service controlcatalog, operation ListCommonControls, verdict=mismatch, expected_status=200, actual_status=200, affected_count=1, stub_path="", owned_by=[]. Only $.CommonControls[*].Name and $.CommonControls[*].Description diverge; the HTTP status, headers, envelope, element count, ARNs, Domain, Objective, CreateTime and LastUpdateTime all match.

Four diverging keys, all value_mismatch:
  $.CommonControls[Arn="arn:aws:controlcatalog:::common-control/e3f0gb7mtp8fs0b81vqx882w1"].Name
    expected 'Key recovery'
    got      'Certificate lifecycle management'
  $.CommonControls[Arn="arn:aws:controlcatalog:::common-control/e3f0gb7mtp8fs0b81vqx882w1"].Description
    expected 'Define, document, and implement procedures for recovering cryptographic keys that have been lost or compromised.'
    got      'Issue, renew, and revoke the certificates that carry public key material, and track their validity so that an expired or revoked certificate is replaced.'
  $.CommonControls[Arn="arn:aws:controlcatalog:::common-control/2yc35ur3imug41z6r0vzz6oap"].Name
    expected 'Key and certificate management and documentation'
    got      'Key backup and recovery'
  $.CommonControls[Arn="arn:aws:controlcatalog:::common-control/2yc35ur3imug41z6r0vzz6oap"].Description
    expected 'Implement key and certificate management policies and procedures including inventory tracking, protection, handling, generation, distribution, substitution, storage, rotation, destruction, recovery, usage and sharing of cryptographic keys. Outline custodian responsibilities and acknowledgement requirements.'
    got      'Keep protected copies of cryptographic keys so that the data they protect can be recovered, and restrict the recovery of key material to the parties authorized to perform it.'

Fixed vs variable text: for CommonControlSummary.Name/Description there is no variable part at all — they are catalog-published properties of the entity named by Arn and contain nothing taken from the request or from emulator state, so the expected strings above are the requirement verbatim. The Arn itself is the key the comparison joins on and is matched correctly by the emulator.

Model citation: smithy_query query=shape shape=CommonControlSummary (model_path services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json) -> required Arn (CommonControlArn, @length 41..2048, @pattern ^arn:(aws(?:[-a-z]*)?):controlcatalog:::common-control/[0-9a-z]+$) with doc 'The Amazon Resource Name (ARN) that identifies the common control.', required Name 'The name of the common control.', required Description 'The description of the common control.', required Domain, Objective, CreateTime, LastUpdateTime.

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from this checkout.
2. Replay the bound wire corpus (trace set simparity-wire-aws-v1) with replay_wire_corpus(). Fixture controlcatalog-catalog-list-common-controls drives POST /common-controls (controlcatalog ListCommonControls), one step per CommonControlFilter.
3. Run step task#41 — the cryptographic key-management objective filter. The emulator answers HTTP 200 with a well-formed ListCommonControlsResponse.
4. Match the returned $.CommonControls elements by Arn (never by index). For Arn arn:aws:controlcatalog:::common-control/e3f0gb7mtp8fs0b81vqx882w1 the emulator reports Name 'Certificate lifecycle management' / Description 'Issue, renew, and revoke the certificates that carry public key material...' where the recording reports Name 'Key recovery' / Description 'Define, document, and implement procedures for recovering cryptographic keys that have been lost or compromised.'
5. For Arn arn:aws:controlcatalog:::common-control/2yc35ur3imug41z6r0vzz6oap the emulator reports Name 'Key backup and recovery' / Description 'Keep protected copies of cryptographic keys so that the data they protect can be recovered...' where the recording reports Name 'Key and certificate management and documentation' / Description 'Implement key and certificate management policies and procedures including inventory tracking, protection, handling, generation, distribution, substitution, storage, rotation, destruction, recovery, usage and sharing of cryptographic keys. Outline custodian responsibilities and acknowledgement requirements.'
6. Note that the status code, the element count, the ARNs, Domain, Objective and both timestamps all match, so the divergence is only visible by comparing Name/Description per Arn against the recorded response — a status-code or presence check will not reveal it.
