Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lightsail.relational-database-overlapping-backup-window-rejected
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail.relational-database-overlapping-backup-window-rejected|run#22|AssertionError|assert got == ("InvalidInputException", _OVERLAP_MESSAGE), f"overlapping window answered {got!r}"
Issue-Finder-Service: com.amazonaws.lightsail#Lightsail_20161128
Issue-Trace-Services: com.amazonaws.lightsail#Lightsail_20161128
Issue-Commit: f27ca8fb92b1ee6fe4a775dfb325142b21127faa

# Lightsail UpdateRelationalDatabase: the overlapping backup/maintenance window refusal carries emulator-authored message text instead of AWS's

> _Note: this issue was identified against the code base at commit `f27ca8fb92b1ee6fe4a775dfb325142b21127faa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateRelationalDatabase

## Description
This issue carries 1 net-new root cause.

Cause 1 of 1: UpdateRelationalDatabase refuses a preferredBackupWindow that overlaps the already-applied preferredMaintenanceWindow with the right HTTP status (400) and the right modeled error code (InvalidInputException), but the Error.Message is the emulator's own prose rather than the sentence Lightsail serves for this error class. The message is part of the contract: clients log it, branch on it and surface it to operators.

AWS: Smithy UpdateRelationalDatabase(relationalDatabaseName (required, ResourceName, pattern ^\\w[\\w\\-]*\\w$), preferredBackupWindow, preferredMaintenanceWindow, applyImmediately, ...) -> operations; modeled errors include InvalidInputException (httpError 400), NotFoundException (404), OperationFailureException (400). The model documents UpdateRelationalDatabaseRequest.preferredBackupWindow as "The daily time range during which automated backups are created ... Constraints: Must be in the hh24:mi-hh24:mi format ... Must not conflict with the preferred maintenance window ... Must be at least 30 minutes." Recorded behavior: the conflicting update is refused 400 InvalidInputException whose message is the WHOLLY FIXED text "The preferredBackupWindow and the preferredMaintenanceWindow parameters cannot overlap." — no member values, window strings, database name, id or timestamp are interpolated into it; the only variable part of the response is the request id carried in the response metadata, not in the message. The already-applied windows are left unchanged by the refusal (the emulator does keep them, so only the message diverges).

Emulator: 400 InvalidInputException with message "preferredBackupWindow '<requested backup window>' conflicts with preferredMaintenanceWindow '<stored maintenance window>': the daily backup window and the weekly maintenance window may not overlap" — i.e. emulator-authored prose that additionally interpolates the request's backup window and the stored maintenance window, neither of which AWS states. In the replayed check the emulator answered ('InvalidInputException', "preferredBackupWindow '17:00-17:30' conflicts with preferredMaintenanceWindow 'tue:17:00-tue:17:30': the daily backup window and the weekly maintenance window may not overlap") where AWS answers ('InvalidInputException', 'The preferredBackupWindow and the preferredMaintenanceWindow parameters cannot overlap.').

Why: a client that matches or presents Lightsail's documented sentence for this refusal class does not recognize the refusal; it sees an InvalidInputException it cannot classify, so it cannot tell an overlapping-window rejection from any other bad input to the same call, and operator-facing text and log-based alerting on that sentence never fire. The emulator also leaks the database's stored maintenance window into a message AWS keeps value-free.

Fix: the window-conflict validation message in the UpdateRelationalDatabase handler, services/service-com-amazonaws-lightsail-lightsail-20161128/src/ops/update_relational_database.rs — the refusal must carry the fixed sentence with no interpolated values, keeping the existing 400/InvalidInputException classification and the existing (correct) behavior of leaving the applied windows in place.

Related but not covering this: open issue 20261209T131143Z-lightsail-8-refusals-carry-the-wrong-message-text.md files the same class of defect for eight OTHER operations (EnableAddOn, SetResourceAccessForBucket, DeleteAutoSnapshot, CreateContainerServiceDeployment, CreateDiskSnapshot, UpdateLoadBalancerAttribute, UpdateInstanceMetadataOptions, PutInstancePublicPorts); UpdateRelationalDatabase is not among them, and open issue 20261211T084212Z-lightsail-validation-refusals-carry-emulator-authored-messages-and.md does not carry this check's replay key either.

Traces: lightsail.relational-database-overlapping-backup-window-rejected.

## Evidence
Check lightsail.relational-database-overlapping-backup-window-rejected, assertion at check_lightsail_relational_database_overlapping_backup_window_rejected.py:149:

  assert got == ("InvalidInputException", _OVERLAP_MESSAGE), f"overlapping window answered {got!r}"
  AssertionError: overlapping window answered ('InvalidInputException', "preferredBackupWindow '17:00-17:30' conflicts with preferredMaintenanceWindow 'tue:17:00-tue:17:30': the daily backup window and the weekly maintenance window may not overlap")

Expected (AWS), entirely fixed text:
  code    InvalidInputException  (HTTP 400)
  message "The preferredBackupWindow and the preferredMaintenanceWindow parameters cannot overlap."

Actual (emulator):
  code    InvalidInputException  (HTTP 400 — correct)
  message "preferredBackupWindow '<backup window from the request>' conflicts with preferredMaintenanceWindow '<maintenance window from state>': the daily backup window and the weekly maintenance window may not overlap"

In the actual message, '17:00-17:30' is the value taken from the request and 'tue:17:00-tue:17:30' is the value read from the emulator's stored database record; the surrounding prose is the emulator's own. AWS's message has no variable parts at all, so neither the recorded values nor any substring of them belong in it. Everything else about this refusal matched: the status is 400, the code is the modeled InvalidInputException, and the previously applied windows ('16:00-16:30', 'tue:17:00-tue:17:30') were correctly preserved after the refusal.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a lightsail client at it.
2. CreateRelationalDatabase(relationalDatabaseName=<name>, relationalDatabaseBlueprintId=<default mysql blueprint>, relationalDatabaseBundleId=<cheapest active bundle>, masterDatabaseName='inventory', masterUsername='dbowner', publiclyAccessible=False) and poll GetRelationalDatabase until state == 'available'.
3. UpdateRelationalDatabase(relationalDatabaseName=<name>, preferredBackupWindow='16:00-16:30', preferredMaintenanceWindow='Tue:17:00-Tue:17:30', applyImmediately=True) and wait for the returned operation to be terminal/Succeeded; GetRelationalDatabase then reads back ('16:00-16:30', 'tue:17:00-tue:17:30').
4. UpdateRelationalBackup window that overlaps the maintenance window: UpdateRelationalDatabase(relationalDatabaseName=<name>, preferredBackupWindow='17:00-17:30', applyImmediately=True).
5. Inspect the ClientError: Error.Code is InvalidInputException (correct) but Error.Message is the emulator's interpolated sentence instead of the fixed "The preferredBackupWindow and the preferredMaintenanceWindow parameters cannot overlap."
Equivalently: replay check lightsail.relational-database-overlapping-backup-window-rejected.
