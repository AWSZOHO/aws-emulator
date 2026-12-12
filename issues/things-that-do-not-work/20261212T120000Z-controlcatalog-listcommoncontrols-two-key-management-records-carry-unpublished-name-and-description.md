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

# controlcatalog ListCommonControls: two of the seven key-management common controls are served with a Name and Description the catalog does not publish

> _Filed as the residual of `20261212T024513Z-controlcatalog-listcommoncontrols-serves-reworded-descriptions-and-misassigned-names.md`, which restored the published wording of the other five records of the same set. Only these four keys remain._

## Operation
ListCommonControls

## Description
Cause 1 of 1: for the cryptographic-key-management CommonControlFilter, two of the seven
records in the page — the ones served under
`arn:aws:controlcatalog:::common-control/2yc35ur3imug41z6r0vzz6oap` and
`arn:aws:controlcatalog:::common-control/e3f0gb7mtp8fs0b81vqx882w1` — carry a `Name` and a
`Description` written by this project rather than the text the Control Catalog publishes for
those two identifiers.

AWS: Smithy `ListCommonControls` -> POST /common-controls, http code 200; `CommonControlSummary`
requires `Arn` (`CommonControlArn`, @length 41..2048, @pattern
`^arn:(aws(?:[-a-z]*)?):controlcatalog:::common-control/[0-9a-z]+$`), `Name` ("The name of the
common control"), `Description` ("The description of the common control"), `Domain`, `Objective`,
`CreateTime`, `LastUpdateTime` (`smithy_query` query=shape shape=CommonControlSummary,
model_path `services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json`).
A common control's `Name` and `Description` are catalog-published facts keyed by its `Arn`:
no part of either is derived from the request, from account state or from a clock, so the whole
string is the requirement and the text served under an identifier must be the text the catalog
publishes under THAT identifier. The exact text for these two identifiers is recorded behaviour
only, and is what the recording of fixture `controlcatalog-catalog-list-common-controls` step
`task#41` carries for them.

Emulator: HTTP 200, the right envelope, the right pagination and the right seven ARNs; five of
the seven records now carry the published name and paragraph verbatim ('Key generation',
'Key distribution', 'Key storage', 'Key rotation' and 'Key destruction', under
`c2h49as2hqd6saatmiba3zle8`, `1iqk9nq631bzekw37u2lltruq`, `415gx5sriza6sq2jtmxdkby1u`,
`6t8w2wjlti9bo06g9ouomz7al` and `avq8a325v0wcin32ggdolysoc`). The remaining two records are
served with this project's own wording — 'Key backup and recovery' under
`2yc35ur3imug41z6r0vzz6oap` and 'Certificate lifecycle management' under
`e3f0gb7mtp8fs0b81vqx882w1`, each with a paragraph written in the seed table's voice. Both
members are REQUIRED, and the recording publishes exactly these seven ARNs under this
objective, so neither record can be omitted; the seed table documents these two as the entries
whose published wording this crate does not hold.

What is known about the two, from the replay keys of the predecessor issue: neither record's
published `Name` is 'Key rotation' or 'Key backup and recovery' or 'Certificate lifecycle
management' — those are the names this project has carried on them — and neither paragraph is
the one it carries now. The subject each of the two identifiers publishes is therefore not
established either, which is why the fix is not a re-wording but the recorded text.

Why: ListCommonControls is how a client enumerates the framework-independent control
vocabulary and maps its own controls onto it, keying everything by the common-control ARN. A
client that renders, indexes, hashes or diffs these records against the published catalog gets
a label and a requirement the catalog never published for two known ARNs, and because the
status is 200 and the shape is valid nothing in its error handling or schema validation fires.

Fix: `services/service-com-amazonaws-controlcatalog-controlcatalog/src/state/published_ontology.rs`
— the two entries under the `cryptographic-key-management` objective whose comment says their
published wording is not held (`key-backup-and-recovery` and `certificate-lifecycle-management`),
together with the two identifiers they are recorded against in `PUBLISHED_CATALOG_IDENTIFIERS`.
Replace each with the `Name` and `Description` the recording publishes for the identifier, and
key each record to the identifier the recording keys it to (which of the two identifiers each
record belongs to is not a recorded fact in this checkout, and the pairing may be the other way
round). Nothing in the handler, the envelope, the pagination or the validation path is involved:
this is seed data.

Dependency: the recorded page for `task#41` is needed to close this. The predecessor issue's
replay detail truncates before these two records, and a 2xx wire replay reports the keys as
divergent without disclosing the recorded values, so the text cannot be derived from the
evidence available inside the emulator checkout; it has to be read from the corpus (or from the
published common-control library) and copied in verbatim.

## Evidence
Replay of trace set simparity-wire-aws-v1 after the predecessor fix: fixture
`controlcatalog-catalog-list-common-controls`, step `task#41`, expected_status 200,
actual_status 200. Four keys diverge, each a value_mismatch:

  $.CommonControls[Arn="arn:aws:controlcatalog:::common-control/2yc35ur3imug41z6r0vzz6oap"].Name
  $.CommonControls[Arn="arn:aws:controlcatalog:::common-control/2yc35ur3imug41z6r0vzz6oap"].Description
  $.CommonControls[Arn="arn:aws:controlcatalog:::common-control/e3f0gb7mtp8fs0b81vqx882w1"].Name
  $.CommonControls[Arn="arn:aws:controlcatalog:::common-control/e3f0gb7mtp8fs0b81vqx882w1"].Description

The five keys the predecessor issue filed for the other records of the same page
(`1iqk9nq631bzekw37u2lltruq`.Description, `415gx5sriza6sq2jtmxdkby1u`.Description,
`6t8w2wjlti9bo06g9ouomz7al`.Name and .Description, `avq8a325v0wcin32ggdolysoc`.Description) no
longer diverge. Nothing here is a per-run value: these members carry no host, port, request id,
account id, generated id or clock value.

## Steps to Reproduce
1. Boot the emulator built from this checkout and replay the bound wire corpus. Fixture
   `controlcatalog-catalog-list-common-controls` drives POST /common-controls once per
   CommonControlFilter.
2. Run step `task#41` — the page for the cryptographic-key-management objective
   (`arn:aws:controlcatalog:::objective/bfdbiwlvw3h0qvaeom9s1hrha`). The emulator answers 200
   with a well-formed ListCommonControlsResponse and the expected seven ARNs.
3. Match the returned `$.CommonControls` elements to the recorded response by `Arn` and compare
   `Name` and `Description`. Two elements differ in both members; the other five agree.
4. A fix is confirmed when replaying that step reports no diverging keys under
   `$.CommonControls`.
