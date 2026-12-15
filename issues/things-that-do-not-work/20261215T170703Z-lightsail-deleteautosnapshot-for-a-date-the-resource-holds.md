Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lightsail.delete-auto-snapshot-for-date-without-one-rejected
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail.delete-auto-snapshot-for-date-without-one-rejected|run#21|AssertionError|assert code == "InvalidInputException", f"deleting a missing snapshot was refused with {code!r}"
Issue-Finder-Service: com.amazonaws.lightsail#Lightsail_20161128
Issue-Trace-Services: com.amazonaws.lightsail#Lightsail_20161128
Issue-Commit: 43d2cf5559defd781b5a7f24ee4a531b370f88a9

# lightsail DeleteAutoSnapshot for a date the resource holds no automatic snapshot of is refused as NotFoundException instead of InvalidInputException with AWS's "The autoSnapshot is not available for <resourceName> in <date>." message

> _Note: this issue was identified against the code base at commit `43d2cf5559defd781b5a7f24ee4a531b370f88a9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteAutoSnapshot

## Description
Cause 1 of 1: DeleteAutoSnapshot naming an EXISTING resource for a date that resource holds no automatic snapshot of is misclassified.

Context: the sibling branch of this same operation — DeleteAutoSnapshot naming a resourceName that does not exist at all — now answers InvalidInputException correctly in this build (the check's first assertion passes). The remaining divergence is the second branch: the resource exists, the AutoSnapshot add-on is Enabled, GetAutoSnapshots lists no automatic snapshots, and a delete is requested for a date before the resource existed.

AWS: Smithy DeleteAutoSnapshot(resourceName @required @pattern ^\w[\w\-]*\w$, date @required @pattern ^[0-9]{4}-[0-9]{2}-[0-9]{2}$) models AccessDeniedException(403), InvalidInputException(400), NotFoundException(404), OperationFailureException(400), RegionSetupInProgressException(428), ServiceException(500), UnauthenticatedException(401). Recorded behavior: the auto-snapshot family reports "there is no such automatic snapshot" as InvalidInputException with HTTP 400, and the message for this class is "The autoSnapshot is not available for <resourceName> in <date>. (Service: Lightsail; Status Code: 400; Error Code: InvalidInputException; Request ID: <request id>; Proxy: null)". Fixed text: "The autoSnapshot is not available for ", " in ", ". ", and the whole parenthesised SDK trailer "(Service: Lightsail; Status Code: 400; Error Code: InvalidInputException; Request ID: " ... "; Proxy: null)" that Lightsail embeds in this error class's message. Variable parts: <resourceName> and <date> are taken verbatim from the request, and <request id> is per-call. The recording also shows the refusal is inert — GetAutoSnapshots still reports resourceName=<the resource> with an empty autoSnapshots list, and the add-on still reads [("AutoSnapshot", "Enabled")].

Emulator: refuses with error code NotFoundException (the check reads 'NotFoundException' where it requires 'InvalidInputException'), so the 404-class error is raised where AWS raises the 400-class InvalidInputException, and the message therefore cannot carry AWS's "The autoSnapshot is not available for ... in ...." text or its trailer either.

Why: this is an error-CODE divergence, not only wording. A client written against Lightsail — where the entire auto-snapshot family teaches that a missing automatic snapshot is InvalidInputException — catches InvalidInputException around DeleteAutoSnapshot and lets other codes escape; against the emulator it sees an unhandled NotFoundException and aborts a cleanup/retention loop instead of treating "no snapshot for that date" as a benign no-op. A client that parses the message's trailer for the request id to log also gets nothing.

Fix: the refusal classification and message of the DeleteAutoSnapshot handler — services/service-com-amazonaws-lightsail-lightsail-20161128/src/ops/delete_auto_snapshot.rs. The "no automatic snapshot for this date" branch must raise the modeled InvalidInputException (HTTP 400) with the message template above, with resourceName and date substituted from the request, while leaving the resource's auto-snapshot listing and its AutoSnapshot add-on status untouched (which the emulator already does).

Related open issue, which does NOT cover this: 20261209T131143Z-lightsail-8-refusals-carry-the-wrong-message-text.md, cause 3, is keyed on the earlier assertion of this same check (the ABSENT-resourceName branch, run#12) and that branch now answers InvalidInputException. The branch filed here is a distinct, still-failing assertion (line 106 of the check) that the open issue's replay key does not carry.

Traces: lightsail.delete-auto-snapshot-for-date-without-one-rejected.

## Evidence
Check lightsail.delete-auto-snapshot-for-date-without-one-rejected, assertion at check_lightsail_delete_auto_snapshot_for_date_without_one_rejected.py line 106:

  assert code == "InvalidInputException", f"deleting a missing snapshot was refused with {code!r}"
  AssertionError: deleting a missing snapshot was refused with 'NotFoundException'

Expected (AWS): error code InvalidInputException, HTTP 400, message starting "The autoSnapshot is not available for <disk> in <YYYY-MM-DD>. (Service: Lightsail; Status Code: 400; Error Code: InvalidInputException; Request ID: " and ending "; Proxy: null)" — where <disk> is the request's resourceName and <YYYY-MM-DD> is the request's date; everything else is fixed text.
Actual (emulator): error code NotFoundException.

The same check's earlier assertion for an absent resourceName (expected InvalidInputException with "Requested resource not found: {<name>} (Service: Lightsail; Status Code: 400; Error Code: InvalidInputException; Request ID: <id>; Proxy: null)") PASSES in this build, so only the "resource exists, no snapshot for that date" branch is wrong.

The post-refusal state assertions were never reached because the code assertion failed first.

## Steps to Reproduce
Boot the emulator from this checkout and point a lightsail client at it.
1. GetRegions(includeAvailabilityZones=True) and pick an available zone.
2. CreateDisk(diskName=<disk>, availabilityZone=<zone>, sizeInGb=8); poll GetDisk until disk.state == "available".
3. EnableAddOn(resourceName=<disk>, addOnRequest={"addOnType": "AutoSnapshot"}); poll GetDisk until addOns == [("AutoSnapshot", "Enabled")].
4. Confirm GetAutoSnapshots(resourceName=<disk>) returns resourceType "Disk" and an empty autoSnapshots list.
5. DeleteAutoSnapshot(resourceName=<disk>, date=<yesterday, YYYY-MM-DD>) — a date before the disk existed, so no automatic snapshot can carry it.
6. Inspect the refusal: Error.Code is NotFoundException; AWS answers InvalidInputException with HTTP 400 and the message "The autoSnapshot is not available for <disk> in <date>. (Service: Lightsail; Status Code: 400; Error Code: InvalidInputException; Request ID: <id>; Proxy: null)".
7. Afterwards GetAutoSnapshots must still list no automatic snapshots and the add-on must still read Enabled.
Replay: lightsail.delete-auto-snapshot-for-date-without-one-rejected.
