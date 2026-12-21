Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfig.hosted-version-under-never-created-application-rejected
Issue-Shape-Id: com.amazonaws.appconfig#AmazonAppConfig
Issue-Key: appconfig.hosted-version-under-never-created-application-rejected|run#13|AssertionError|assert got == ("ResourceNotFoundException", f"Application with Id {unknown_app} could not be found for account {ctx.account}.", 404), (
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig
Issue-Commit: 54f49f8e542e6b842083836fb740ad055fafcf67

# appconfig CreateHostedConfigurationVersion reports an unknown ApplicationId as a missing Configuration Profile instead of a missing Application

> _Note: this issue was identified against the code base at commit `54f49f8e542e6b842083836fb740ad055fafcf67`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateHostedConfigurationVersion

## Description
Cause 1 of 1: CreateHostedConfigurationVersion with an ApplicationId that was never created (and a real ConfigurationProfileId) is refused with the wrong ResourceNotFoundException message — the emulator blames the configuration profile instead of naming the application that does not exist.

AWS: Smithy: CreateHostedConfigurationVersion POST /applications/{ApplicationId}/configurationprofiles/{ConfigurationProfileId}/hostedconfigurationversions, ApplicationId is a required @httpLabel, modeled error ResourceNotFoundException (client, httpError 404). AppConfig resolves the path hierarchically: the application is looked up first, and when the id in {ApplicationId} names no application in the account the refusal identifies the application. Recorded behavior: HTTP 404, code ResourceNotFoundException, message `Application with Id <ApplicationId> could not be found for account <account>.` Fixed text: `Application with Id ` / ` could not be found for account ` / trailing `.`; variable parts: the ApplicationId copied from the request path and the caller's 12-digit account id taken from the credential scope. The profile id must not appear at all, because the profile is never reached.

Emulator: the same call returns 404 / ResourceNotFoundException but with the message `Configuration Profile with Application Id <ApplicationId> and Configuration Profile Id <ConfigurationProfileId> could not be found for account <account>.` — i.e. it goes straight to the (application, profile) composite lookup, misses, and reports the profile as the missing resource even though the profile id given is a real one that exists under a different application.

Why: a client that parses or matches on the refusal message (or a human reading it) is told the configuration profile is missing when the actual fault is an unknown application id — it will go looking for a profile that does exist, and tooling that distinguishes "create the application" from "create the profile" takes the wrong remediation branch. The status and code are right, so only the diagnosis is wrong, but AppConfig's own hierarchy guarantees the application is validated first.

Fix: in the CreateHostedConfigurationVersion handler's path-resource resolution/validation for the hosted-configuration store: resolve and validate {ApplicationId} against the account's applications BEFORE the (application, profile) composite lookup, and emit the Application-scoped ResourceNotFoundException message when that first lookup misses; only fall through to the Configuration-Profile message when the application exists and the profile does not. No version may be stored by the refused call (the check also asserts the real profile is left with zero hosted versions).

Traces: failing check appconfig.hosted-version-under-never-created-application-rejected.

## Evidence
Check appconfig.hosted-version-under-never-created-application-rejected, assertion at line 408 of check_appconfig_hosted_version_under_never_created_application_rejected.py:

Expected (AWS): ("ResourceNotFoundException", "Application with Id <unknown_app> could not be found for account <account>.", 404)
Actual (emulator): ('ResourceNotFoundException', 'Configuration Profile with Application Id 733186d and Configuration Profile Id algcbw8 could not be found for account 000000000000.', 404)

AssertionError: a hosted version under a never-created application gave ('ResourceNotFoundException', 'Configuration Profile with Application Id 733186d and Configuration Profile Id algcbw8 could not be found for account 000000000000.', 404)

Status (404) and error code (ResourceNotFoundException) match; the message names the wrong missing resource. The ids and account above are one run's values and fill the template, they are not part of it.

## Steps to Reproduce
1. appconfig.CreateApplication(Name=<unique>) -> ApplicationId A.
2. appconfig.CreateConfigurationProfile(ApplicationId=A, Name=<unique>, LocationUri='hosted', Type='AWS.Freeform') -> ConfigurationProfileId P.
3. Pick a well-formed id U matching [a-z0-9]{4,7} that no CreateApplication returned (U != A).
4. appconfig.CreateHostedConfigurationVersion(ApplicationId=U, ConfigurationProfileId=P, Content=b'{"limit": 7}', ContentType='application/json').
5. Observe the refusal: expected 404 ResourceNotFoundException "Application with Id U could not be found for account <account>."; the emulator instead returns "Configuration Profile with Application Id U and Configuration Profile Id P could not be found for account <account>."
6. appconfig.ListHostedConfigurationVersions(ApplicationId=A, ConfigurationProfileId=P) must still be empty.
