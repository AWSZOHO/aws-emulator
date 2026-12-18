Issue-Source: trace-sweep-divergence
Issue-Trace: controlcatalog-catalog-list-common-controls
Issue-Step: task#26
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: controlcatalog-catalog-list-common-controls
Issue-Shape-Id: com.amazonaws.controlcatalog#ControlCatalog
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/4gywlbmv92f1ni0q3bs9xhmfp"].Description
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/4gywlbmv92f1ni0q3bs9xhmfp"].Name
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/70b0wfs9xvqey2um7ev7ipm5i"].Description
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/70b0wfs9xvqey2um7ev7ipm5i"].Name
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/c7bwq3g3wz18ex8m2xqgr77lj"].Description
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/c7bwq3g3wz18ex8m2xqgr77lj"].Name
Issue-Finder-Service: com.amazonaws.controlcatalog#ControlCatalog
Issue-Trace-Services: com.amazonaws.controlcatalog#ControlCatalog
Issue-Commit: 9a4e78cc339feac134a7f627c9aefa41d79ac81d

# ListCommonControls mislabels identity-and-access common controls with adjacent rows' metadata

> _Note: this issue was identified against the code base at commit `9a4e78cc339feac134a7f627c9aefa41d79ac81d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCommonControls

## Description
This issue carries 1 cause.

Cause 1 of 1: on the identity-and-access-management page of ListCommonControls, the emulator returns HTTP 200 with the right number of elements and the right catalog-assigned common-control ARNs, but the Name and Description it publishes under three of those ARNs are not the metadata the catalog records for them — each ARN carries text belonging to a different common control, reworded. Fixture controlcatalog-catalog-list-common-controls, step task#26.

AWS: Smithy ListCommonControls -> POST /common-controls, HTTP 200; output member `CommonControls` (CommonControlSummaryList) @required, plus NextToken (PaginationToken, @length max 1024); paginated {inputToken NextToken, outputToken NextToken, pageSize MaxResults, items CommonControls}; modeled errors AccessDeniedException 403, InternalServerException 500, ThrottlingException 429, ValidationException 400. Smithy CommonControlSummary requires Arn (CommonControlArn, @length 41..2048, @pattern ^arn:(aws(?:[-a-z]*)?):controlcatalog:::common-control/[0-9a-z]+$, doc 'The Amazon Resource Name (ARN) that identifies the common control.'), Name ('The name of the common control.'), Description ('The description of the common control.'), Domain, Objective, CreateTime and LastUpdateTime. The model therefore makes Name and Description properties OF the entity identified by Arn, never of a row's position in the page. The particular strings are recorded behavior only: the catalog publishes them, and nothing in them derives from the request or from account state, so there is no variable part a run may legitimately fill in differently and any difference in them is a defect. The recorded response pairs arn:aws:controlcatalog:::common-control/c7bwq3g3wz18ex8m2xqgr77lj with Name 'Temporary and just-in-time (JIT) access provisioning', arn:aws:controlcatalog:::common-control/4gywlbmv92f1ni0q3bs9xhmfp with Name 'Role-based access control (RBAC)', and arn:aws:controlcatalog:::common-control/70b0wfs9xvqey2um7ev7ipm5i with Name 'Identity federation and single sign-on', each with its matching published Description (quoted verbatim under Evidence).

Emulator: HTTP 200 — status, envelope, element count, ARNs, Domain, Objective and both timestamps all correct — but under Arn .../c7bwq3g3wz18ex8m2xqgr77lj it serves Name 'Approved temporary access', under .../4gywlbmv92f1ni0q3bs9xhmfp it serves Name 'Credential rotation' with Description 'Replace long-lived credentials on a defined schedule.', and under .../70b0wfs9xvqey2um7ev7ipm5i it serves Name 'Dormant identity removal' with Description 'Disable or remove identities that have not been used within a defined period.'. 'Credential rotation' and 'Dormant identity removal' are controls of the same objective but different ARNs, and none of the served descriptions is prose the catalog publishes for the ARN it is attached to — the hallmark of a wrong ARN-to-text association in the seeded catalog, not of a missing or extra row.

Why: a client uses ListCommonControls to enumerate the framework-independent control vocabulary and then keys its own mapping table by common-control ARN, carrying Name/Description into compliance reports and into subsequent GetControl / ListControlMappings calls. Because the ARNs are present and the status is 200, no presence check or error handler fires; the client silently records 'Credential rotation' against the ARN AWS publishes as 'Role-based access control (RBAC)', mislabels every finding attributed to that control, and any human- or rule-driven selection keyed on the control's text (for example scoping an audit to RBAC or to JIT access controls) picks the wrong control while believing it matched exactly.

Fix: the common-control seed/state table behind the ListCommonControls handler and the code that joins an ARN row to its Name/Description — the text served must be read from the row identified by that Arn, and the stored strings must be the catalog's published strings rather than regenerated prose. The response envelope, the ARNs, Domain/Objective and the timestamps all serialize correctly on this step, so this is state/association, not serialization and not pagination.

Relation to open issues: three ListCommonControls issues are open — 'ListCommonControls returns an empty CommonControls list for every objective filter' (20261030T021409Z-...), 'ListCommonControls: the invalid-filter ValidationException message omits AWS's downstream-exception envelope suffix' (20261102T095923Z-..., error path only) and 'controlcatalog ListCommonControls serves the wrong Name and Description under published common-control ARNs' (20261213T175057Z-..., whose replay key is step task#41, the cryptographic key-management page). The replay reports THIS cluster (task#26) as UNOWNED: no open issue carries its replay key, and the task#41 issue's fix and its re-replay cover only the key-management page, so closing it leaves task#26 failing on the identity-and-access page.

Traces: controlcatalog-catalog-list-common-controls#task#26 (verdict mismatch, expected_status 200, actual_status 200, affected_count 1, stub_path empty, owned_by empty).

## Evidence
Replay cluster (trace set simparity-wire-aws-v1): fixture controlcatalog-catalog-list-common-controls, step task#26, service controlcatalog, operation ListCommonControls, verdict=mismatch, expected_status=200, actual_status=200, affected_count=1, stub_path="", owned_by=[]. Only $.CommonControls[*].Name and $.CommonControls[*].Description diverge; HTTP status, headers, envelope, element count, ARNs, Domain, Objective, CreateTime and LastUpdateTime all match.

Six diverging keys, all value_mismatch, joined on Arn:
  $.CommonControls[Arn="arn:aws:controlcatalog:::common-control/c7bwq3g3wz18ex8m2xqgr77lj"].Name
    expected 'Temporary and just-in-time (JIT) access provisioning'
    got      'Approved temporary access'
  $.CommonControls[Arn="arn:aws:controlcatalog:::common-control/c7bwq3g3wz18ex8m2xqgr77lj"].Description
    expected 'Grant temporary, minimally necessary access to resources only when explicitly requested and approved for each use. Automate the access request and approval process based on defined rules and policies where possible. Log all requests for access and user activity while in use.'
    got      "Grant access to a resource for the duration of an approved request only, and withdraw it when that request's period ends."
  $.CommonControls[Arn="arn:aws:controlcatalog:::common-control/4gywlbmv92f1ni0q3bs9xhmfp"].Name
    expected 'Role-based access control (RBAC)'
    got      'Credential rotation'
  $.CommonControls[Arn="arn:aws:controlcatalog:::common-control/4gywlbmv92f1ni0q3bs9xhmfp"].Description
    expected "Restrict access to sensitive information and resources based on an individual's role within the organization."
    got      'Replace long-lived credentials on a defined schedule.'
  $.CommonControls[Arn="arn:aws:controlcatalog:::common-control/70b0wfs9xvqey2um7ev7ipm5i"].Name
    expected 'Identity federation and single sign-on'
    got      'Dormant identity removal'
  $.CommonControls[Arn="arn:aws:controlcatalog:::common-control/70b0wfs9xvqey2um7ev7ipm5i"].Description
    expected 'Enable users to access multiple applications and resources using a single set of login credentials using identify federation or single sign-on solutions.'
    got      'Disable or remove identities that have not been used within a defined period.'

Fixed vs variable text: for CommonControlSummary.Name/Description there is no variable part — they are catalog-published properties of the entity named by Arn and contain nothing taken from the request or from emulator state, so the expected strings above are the requirement verbatim (including AWS's own 'identify federation' typo in the last one). The Arn is the key the comparison joins on and the emulator matches it correctly; no timestamp, request id or other per-run value is involved in this divergence.

Model citation: smithy_query query=operation operation=ListCommonControls and query=shape shape=CommonControlSummary (model_path services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json) -> POST /common-controls, code 200, output CommonControls required; CommonControlSummary requires Arn (CommonControlArn, @length 41..2048, @pattern ^arn:(aws(?:[-a-z]*)?):controlcatalog:::common-control/[0-9a-z]+$), Name 'The name of the common control.', Description 'The description of the common control.', Domain, Objective, CreateTime, LastUpdateTime.

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from this checkout.
2. Replay the bound wire corpus (trace set simparity-wire-aws-v1) with replay_wire_corpus(). Fixture controlcatalog-catalog-list-common-controls drives POST /common-controls (controlcatalog ListCommonControls), one step per CommonControlFilter.
3. Run step task#26 — the identity-and-access-management objective filter. The emulator answers HTTP 200 with a well-formed ListCommonControlsResponse.
4. Match the returned $.CommonControls elements by Arn (never by index). For Arn arn:aws:controlcatalog:::common-control/c7bwq3g3wz18ex8m2xqgr77lj the emulator reports Name 'Approved temporary access' where the recording reports 'Temporary and just-in-time (JIT) access provisioning', with a correspondingly reworded Description.
5. For Arn arn:aws:controlcatalog:::common-control/4gywlbmv92f1ni0q3bs9xhmfp the emulator reports Name 'Credential rotation' / Description 'Replace long-lived credentials on a defined schedule.' where the recording reports 'Role-based access control (RBAC)' / "Restrict access to sensitive information and resources based on an individual's role within the organization."
6. For Arn arn:aws:controlcatalog:::common-control/70b0wfs9xvqey2um7ev7ipm5i the emulator reports Name 'Dormant identity removal' / Description 'Disable or remove identities that have not been used within a defined period.' where the recording reports 'Identity federation and single sign-on' / 'Enable users to access multiple applications and resources using a single set of login credentials using identify federation or single sign-on solutions.'
7. Note that the status code, element count, ARNs, Domain, Objective and both timestamps all match, so the divergence is only visible by comparing Name/Description per Arn against the recorded response — a status-code or presence check will not reveal it. Re-replay step task#26 (not only task#41) to confirm a fix.
