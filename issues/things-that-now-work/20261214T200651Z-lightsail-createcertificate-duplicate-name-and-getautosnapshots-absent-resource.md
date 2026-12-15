Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lightsail.certificate-duplicate-name-rejected lightsail.disk-auto-snapshot-add-on-follows-requested-hours
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail.certificate-duplicate-name-rejected|run#12|AssertionError|assert message == f"The resource {name} already exist", f"message was {message!r}"
Issue-Key: lightsail.disk-auto-snapshot-add-on-follows-requested-hours|run#26|AssertionError|assert code == "InvalidInputException" and msg.startswith(head) and msg.endswith(_SDK_TAIL), (
Issue-Finder-Service: com.amazonaws.lightsail#Lightsail_20161128
Issue-Trace-Services: com.amazonaws.lightsail#Lightsail_20161128
Issue-Commit: 6fdca7f354904d380881a21c858b782365035b17

# lightsail: CreateCertificate duplicate-name and GetAutoSnapshots absent-resource refusals carry the wrong error code and emulator-authored message text

> _Note: this issue was identified against the code base at commit `6fdca7f354904d380881a21c858b782365035b17`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCertificate, GetAutoSnapshots

## Description
Two net-new root causes in the lightsail refusal surface, both grounded in failing behavioral checks of this sweep. Neither is carried by an open issue's replay key: the behavioral refusal-text bundle 20261209T131143Z-lightsail-8-refusals-carry-the-wrong-message-text.md covers EnableAddOn, SetResourceAccessForBucket, DeleteAutoSnapshot, CreateContainerServiceDeployment, CreateDiskSnapshot, UpdateLoadBalancerAttribute, UpdateInstanceMetadataOptions and PutInstancePublicPorts but NOT GetAutoSnapshots (it only cites GetAutoSnapshots as the sibling whose wording DeleteAutoSnapshot should borrow), and the wire issue 20261214T175506Z-lightsail-certificate-lifecycle-reports-issued-instead-of-failed.md describes the same CreateCertificate wording from the wire corpus but does not carry this behavioral check's replay key. There are 2 causes and BOTH must be closed before submitting.

Cause 1 of 2: CreateCertificate under a certificateName already in use is refused with the unmodeled code NameExists and the emulator's own sentence.
AWS: Smithy CreateCertificate(certificateName required: CertificateName, domainName required: DomainName, subjectAlternativeNames, tags) models the client errors AccessDeniedException(403), InvalidInputException(400), NotFoundException(404), RegionSetupInProgressException(428), ServiceException(500), UnauthenticatedException(401) — there is no NameExists shape. Recorded behavior: HTTP 400, error code InvalidInputException, message "The resource <certificateName> already exist" — fixed text "The resource " + " already exist" (note the singular "exist"), with <certificateName> taken verbatim from the request.
Emulator: HTTP 400 with error code "NameExists" and the message "Some names are already in use: <certificateName>".
Why: a client that branches on the error code gets a code no AWS SDK maps to the modeled InvalidInputException, so the SDK surfaces it as an unknown/generic error rather than the modeled exception, and any retry or branch keyed on InvalidInputException never fires; a client that logs or matches AWS's duplicate-name sentence does not recognize the refusal at all. The surrounding behavior is otherwise right — the refused request leaves the first certificate's domain untouched and the identical request succeeds after the delete.
Fix: the duplicate-name validation in the CreateCertificate handler of the lightsail crate (services/service-com-amazonaws-lightsail-lightsail-20161128/src/ops/create_certificate.rs) — raise the modeled InvalidInputException with AWS's wording instead of minting a NameExists code and its own prose.
Traces: lightsail.certificate-duplicate-name-rejected.

Cause 2 of 2: GetAutoSnapshots for a resourceName that names no add-on-carrying resource of the account is refused as NotFoundException(404) with emulator-authored text, where AWS refuses it as InvalidInputException(400) with the auto-snapshot family's "Requested resource not found" sentence plus Lightsail's SDK trailer.
AWS: Smithy GetAutoSnapshots(resourceName required: ResourceName, pattern ^\w[\w\-]*\w$) models AccessDeniedException(403), InvalidInputException(400), NotFoundException(404), OperationFailureException(400), RegionSetupInProgressException(428), ServiceException(500), UnauthenticatedException(401), so both candidate codes are modeled and the choice is the service's. Recorded behavior: the auto-snapshot family classifies an absent resource as InvalidInputException with HTTP 400 and the message "Requested resource not found: {<resourceName>} (Service: Lightsail; Status Code: 400; Error Code: InvalidInputException; Request ID: <request id>; Proxy: null)" — everything is fixed text except <resourceName>, taken verbatim from the request, and <request id>, which is per-run; the parenthesised SDK trailer is part of the message Lightsail embeds for this error class.
Emulator: error code "NotFoundException" (HTTP 404) with the message "resourceName '<resourceName>' does not name a resource of this account that carries add-ons" — no trailer, different sentence, and a different error class entirely.
Why: this is a status and code divergence, not only wording. A client that catches InvalidInputException around GetAutoSnapshots — as the rest of the auto-snapshot family teaches it to — sees an unhandled NotFoundException and aborts; a client that parses the trailer for the request id to report finds none. Note this is the same classification defect as cause 3 of 20261209T131143Z (DeleteAutoSnapshot), but on the read side and in a different handler, so closing that issue does not close this one.
Fix: the not-found classification and message in the GetAutoSnapshots handler of the lightsail crate (services/service-com-amazonaws-lightsail-lightsail-20161128/src/ops/get_auto_snapshots.rs) — refuse with the modeled InvalidInputException (400) and the shared "Requested resource not found: {name}" message including the Lightsail SDK trailer, instead of the typed NotFoundException form.
Traces: lightsail.disk-auto-snapshot-add-on-follows-requested-hours (the check's earlier assertions — EnableAddOn operations, the add-on hour moving with each request, the empty autoSnapshots list, Disabled keeping the hour, the forced DeleteDisk, and the GetDisk not-found refusal — all passed; only this final GetAutoSnapshots refusal diverged).

## Evidence
Replay of the behavioral suite simparity-behavioral-aws-v1 against the booted emulator (62/89 passed; the two failures below are the only lightsail failures not already owned by an open issue).

Cause 1 — lightsail.certificate-duplicate-name-rejected [mismatch]:
  check_lightsail_certificate_duplicate_name_rejected.py:85
  assert message == f"The resource {name} already exist"
  AssertionError: message was 'Some names are already in use: sim2real-ls-cert-141a90061887'
  Expected: code 'InvalidInputException', message 'The resource <certificateName> already exist'.
  Actual:   code 'NameExists', message 'Some names are already in use: <certificateName>'.
  Fixed text: 'The resource ' and ' already exist'; the certificate name is the value from the request — the recorded 'sim2real-ls-cert-141a90061887' is one run's generated name, not part of the template. The check's code assertion (InvalidInputException) is reached only after this; the emulator's 'NameExists' also fails it.

Cause 2 — lightsail.disk-auto-snapshot-add-on-follows-requested-hours [mismatch]:
  check_lightsail_disk_auto_snapshot_add_on_follows_requested_hours.py:132
  assert code == "InvalidInputException" and msg.startswith(head) and msg.endswith("; Proxy: null)")
  AssertionError: GetAutoSnapshots on the deleted disk answered ('NotFoundException', "resourceName 'sim2real-behav-ls-hours-48efd4e62158' does not name a resource of this account that carries add-ons")
  Expected: code 'InvalidInputException' (HTTP 400), message starting 'Requested resource not found: {<resourceName>} (Service: Lightsail; Status Code: 400; Error Code: InvalidInputException; Request ID: ' and ending '; Proxy: null)'.
  Actual:   code 'NotFoundException' (HTTP 404), message "resourceName '<resourceName>' does not name a resource of this account that carries add-ons".
  Fixed text: 'Requested resource not found: {', '}' and the whole parenthesised trailer apart from the request id; the resource name is the value from the request and the request id is per-run (the check asserts only the prefix and suffix around it), so neither recorded value is part of the requirement.

## Steps to Reproduce
Boot the emulator from this checkout and point a Lightsail client at it.

Cause 1 (CreateCertificate duplicate name):
1. CreateCertificate(certificateName=<name>, domainName=<name>.example.com, tags=[...]).
2. Poll GetCertificates(certificateName=<name>, includeCertificateDetails=True) until the domain is reported.
3. CreateCertificate again with the SAME certificateName and a different domainName (e.g. alt.<name>.example.com) -> the emulator answers HTTP 400 with Error.Code 'NameExists' and Error.Message 'Some names are already in use: <name>' instead of Error.Code 'InvalidInputException' and Error.Message 'The resource <name> already exist'.
4. Equivalently, replay behavioral check lightsail.certificate-duplicate-name-rejected.

Cause 2 (GetAutoSnapshots on an absent resource):
1. GetRegions(includeAvailabilityZones=True) and pick an available zone.
2. CreateDisk(diskName=<disk>, availabilityZone=<zone>, sizeInGb=8) and wait until state 'available'.
3. EnableAddOn(resourceName=<disk>, addOnRequest={addOnType:'AutoSnapshot', autoSnapshotAddOnRequest:{snapshotTimeOfDay:'HH:00'}}), then DisableAddOn(resourceName=<disk>, addOnType='AutoSnapshot').
4. DeleteDisk(diskName=<disk>, forceDeleteAddOns=True) and wait until GetDisk refuses with NotFoundException.
5. GetAutoSnapshots(resourceName=<disk>) -> the emulator answers Error.Code 'NotFoundException' (HTTP 404) with the message "resourceName '<disk>' does not name a resource of this account that carries add-ons" instead of HTTP 400 / 'InvalidInputException' with 'Requested resource not found: {<disk>} (Service: Lightsail; Status Code: 400; Error Code: InvalidInputException; Request ID: <id>; Proxy: null)'.
6. Equivalently, replay behavioral check lightsail.disk-auto-snapshot-add-on-follows-requested-hours.
