Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: account.standalone-account-belongs-to-no-organization
Issue-Shape-Id: com.amazonaws.account#Account
Issue-Key: account.standalone-account-belongs-to-no-organization|_refusal#3|AssertionError|raise AssertionError(f"expected {NOT_IN_USE[0]}, but the call SUCCEEDED and returned {result!r}")
Issue-Finder-Service: com.amazonaws.account#Account
Issue-Trace-Services: com.amazonaws.account#Account
Issue-Commit: 3ff71696453674324afc293969f992a45d3bb552

# Organizations reads answer 200 for a pre-seeded organization on a store where no organization was ever created, instead of 404 AWSOrganizationsNotInUseException

> _Note: this issue was identified against the code base at commit `3ff71696453674324afc293969f992a45d3bb552`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeOrganization

## Description
One cause.

NOTE: the open issue 20261214T184332Z-account-organizations-describeorganization-answers-200-with-an-organization-on.md describes the same emulator behavior reached from a different check (account.start-primary-email-update-self-target-denied, where it only aborts a precondition guard). That issue does not carry the replay key of the check filed here, so this one is filed separately and should be closed together with it; the check below is the direct, asserting evidence of the divergence rather than a precondition casualty.

Cause 1 of 1: the emulator's organizations state is pre-seeded with an organization for the served account, so Organizations reads that must refuse on a standalone account answer successfully instead. Failing check id: account.standalone-account-belongs-to-no-organization.

AWS:      Organizations DescribeOrganization takes no input (input_shape Unit) and returns the organization the caller belongs to. Smithy (com-amazonaws-organizations-awsorganizationsv20161128) models its errors as AccessDeniedException (403), AWSOrganizationsNotInUseException (httpError 404, client), ConcurrentModificationException (409), ServiceException (500), TooManyRequestsException (429). AWSOrganizationsNotInUseException is the modeled answer for an account that belongs to no organization, and AWS words it as entirely fixed text with no request- or state-derived parts: "Your account is not a member of an organization." (HTTP 404, Error.Code AWSOrganizationsNotInUseException). The same error is modeled on the other organization-scoped reads this check exercises — ListRoots (404), ListAccounts (404), DescribeAccount (404, alongside AccountNotFoundException) — so on a standalone account all four refuse identically. An account becomes a member of an organization only via CreateOrganization or by accepting an invitation; neither this check nor anything preceding it performs either.

Emulator: organizations.DescribeOrganization returns HTTP 200 with a fully populated Organization body on a store in which no organization was ever created. The replay output shows the body the check received: an Organization with Id/Arn, FeatureSet "ALL", MasterAccountArn/MasterAccountId/MasterAccountEmail pointing at the served account, and AvailablePolicyTypes [SERVICE_CONTROL_POLICY ENABLED]. (The specific id, arn, account number and email in that body are per-environment seed values, not requirements; the divergence is that a body is returned at all.) The check asserts the refusal, so it fails with: AssertionError: expected AWSOrganizationsNotInUseException, but the call SUCCEEDED and returned {'Organization': {...}}. Because the success is raised at the first probe, the sibling probes ListRoots, ListAccounts and DescribeAccount(own account id) were never reached and are unverified; they read the same pre-seeded state and are expected to diverge the same way.

Why:      organization membership is a branch point, not a cosmetic field. Clients, SDK/CLI helpers and IaC tooling use the AWSOrganizationsNotInUseException refusal as the canonical "this account is standalone" probe before choosing between an account-local path and an organization-wide one (enabling a service org-wide vs. for one account, resolving a management account, listing member accounts, applying SCPs). Against this emulator that probe always answers "member", so a client takes the organization-wide path for an account that has no organization and every dependent call then reads invented state. It also makes the standalone-state refusal class untestable: nothing can reach the behavior that is only observable in an account belonging to no organization.

Fix:      the organizations DescribeOrganization handler and the organization state it reads (and, consistently, the ListRoots / ListAccounts / DescribeAccount handlers that read the same state). The organization store must start EMPTY instead of pre-seeded, and each of those reads must refuse with HTTP 404 / Error.Code AWSOrganizationsNotInUseException / Error.Message "Your account is not a member of an organization." while the served account is in no organization, returning bodies only after CreateOrganization (or an accepted invitation) has put it in one. The positive control the check also exercises must keep answering in both states: ListHandshakesForAccount is not organization-scoped and must return a Handshakes list rather than refusing.

Traces:   account.standalone-account-belongs-to-no-organization.

## Evidence
Expected (real AWS, caller in no organization):
  organizations.DescribeOrganization -> HTTP 404
    Error.Code    = "AWSOrganizationsNotInUseException"
    Error.Message = "Your account is not a member of an organization."   (all fixed text; no variable parts from request or state)
  organizations.ListRoots / ListAccounts / DescribeAccount(<own account id>) -> same 404 / same code / same message
  organizations.ListHandshakesForAccount -> HTTP 200 with a Handshakes list (positive control; not organization-scoped)

Actual (emulator, fresh state, no CreateOrganization and no accepted invitation):
  organizations.DescribeOrganization -> HTTP 200 with an Organization body

Replay output for check account.standalone-account-belongs-to-no-organization:
  File "check_account_standalone_account_belongs_to_no_organization.py", line 25, in run
    "DescribeOrganization": _refusal(orgs.describe_organization),
  File "check_account_standalone_account_belongs_to_no_organization.py", line 49, in _refusal
    raise AssertionError(f"expected {NOT_IN_USE[0]}, but the call SUCCEEDED and returned {result!r}")
  AssertionError: expected AWSOrganizationsNotInUseException, but the call SUCCEEDED and returned {'Organization': {'Id': 'o-8sh3tqaaaa', 'Arn': 'arn:aws:organizations::002000734305:organization/o-8sh3tqaaaa', 'FeatureSet': 'ALL', 'MasterAccountArn': 'arn:aws:organizations::002000734305:account/o-8sh3tqaaaa/002000734305', 'MasterAccountId': '002000734305', 'MasterAccountEmail': '002000734305@example.com', 'AvailablePolicyTypes': [{'Type': 'SERVICE_CONTROL_POLICY', 'Status': 'ENABLED'}]}}

(The org id, arn, account id and email above are this environment's seed values and are not part of any requirement; the requirement is that no Organization body exists until an organization is created.)

_refusal() returns (Error.Code, Error.Message) when the call raises ClientError and raises AssertionError only on a SUCCESS, so the emulator demonstrably answered 2xx. The assertion fires on the first probe, so ListRoots, ListAccounts, DescribeAccount and the ListHandshakesForAccount positive control were not reached by this run.

## Steps to Reproduce
1. Boot the emulator from clean state. Perform NO organizations.CreateOrganization and accept no invitation.
2. Call organizations.DescribeOrganization with the emulator's ambient credentials (no input members).
   Observed: HTTP 200 with a populated Organization body.
   Expected: HTTP 404, Error.Code "AWSOrganizationsNotInUseException", Error.Message "Your account is not a member of an organization."
3. Also call organizations.ListRoots, organizations.ListAccounts and organizations.DescribeAccount(AccountId=<account id from account.GetAccountInformation>): each must refuse with the same 404 / code / message while the account belongs to no organization.
4. Call organizations.ListHandshakesForAccount: it must still answer HTTP 200 with a Handshakes list (it is not organization-scoped), proving the refusals above are the standalone state and not a blanket endpoint refusal.
5. Equivalently, replay the behavioral check account.standalone-account-belongs-to-no-organization; it fails on step 2 with "expected AWSOrganizationsNotInUseException, but the call SUCCEEDED".
6. After the fix, these reads must keep refusing until CreateOrganization succeeds, and only then return their bodies.
