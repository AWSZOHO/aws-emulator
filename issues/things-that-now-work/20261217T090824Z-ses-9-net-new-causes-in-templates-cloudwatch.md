Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ses.template-with-an-unclosed-handlebars-block-rejected ses.update-template-uncompilable-handlebars-rejected ses.template-without-a-body-part-rejected ses.update-template-unknown-partial-stored-then-render-rejected ses.get-template-omits-parts-the-template-does-not-set ses.cloudwatch-destination-default-value-past-255-characters-rejected ses.cloudwatch-dimension-name-period-or-colon-rejected ses.cloudwatch-link-tag-dimension-without-click-event-rejected ses.receipt-filter-name-over-64-characters-rejected ses.receipt-filter-name-outside-its-grammar-rejected
Issue-Shape-Id: com.amazonaws.ses#SimpleEmailService
Issue-Key: ses.template-with-an-unclosed-handlebars-block-rejected|_refusal_of#9|AssertionError|raise AssertionError(f"expected a refusal, got a normal answer {out!r}")
Issue-Key: ses.update-template-uncompilable-handlebars-rejected|_refusal#7|AssertionError|raise AssertionError(f"UpdateTemplate was expected to be refused but answered {answer!r}")
Issue-Key: ses.template-without-a-body-part-rejected|_code_and_message#9|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: ses.update-template-unknown-partial-stored-then-render-rejected|run#16|AssertionError|assert got == expected, f"rendering an unknown partial: expected {expected!r}, got {got!r}"
Issue-Key: ses.get-template-omits-parts-the-template-does-not-set|run#9|AssertionError|assert first == {"TemplateName": name, "SubjectPart": subject, "TextPart": text_body}, (
Issue-Key: ses.cloudwatch-destination-default-value-past-255-characters-rejected|_refusal#10|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: ses.cloudwatch-dimension-name-period-or-colon-rejected|run#5|AssertionError|assert got == (
Issue-Key: ses.cloudwatch-link-tag-dimension-without-click-event-rejected|_refusal#6|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: ses|CreateReceiptFilter|InvalidParameterValue
Issue-Key: ses.receipt-filter-name-outside-its-grammar-rejected|run#8|AssertionError|assert got == ("InvalidParameterValue", f"Not a valid filterName: {name}"), (
Issue-Finder-Service: com.amazonaws.ses#SimpleEmailService
Issue-Trace-Services: com.amazonaws.ses#SimpleEmailService
Issue-Commit: e33768e7f8137b1a53394767b796b5d654444831

# ses: 9 net-new causes in templates, CloudWatch event destinations and receipt filters — Handlebars is never compiled, body-less templates and illegal CloudWatch dimensions accepted, a legal filter name refused, and four refusals emulator-worded

> _Note: this issue was identified against the code base at commit `e33768e7f8137b1a53394767b796b5d654444831`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTemplate

## Description
Nine independent root causes in the SES (v1) template, configuration-set event-destination and receipt-filter surfaces, found by replaying the behavioral suite. Each cause below must be closed before this issue is submitted.

Cause 1 of 9: CreateTemplate and UpdateTemplate never compile the Handlebars body, so an unclosed block is stored instead of refused.
AWS: Smithy: CreateTemplate declares InvalidTemplateException (awsQueryError code `InvalidTemplate`, HTTP 400); UpdateTemplate declares it too. Recorded behavior: a part holding an `{{#if …}}` block that is never closed is refused with Code `InvalidTemplate` and the fixed message `Handlebars compilation failed for input Template Content` (no variable part), nothing is stored (GetTemplate then answers `TemplateDoesNotExist` / `Template <name> does not exist.`), and an existing template is left exactly as it was by a refused UpdateTemplate; the same block closed is accepted and renders.
Emulator: both calls answer HTTP 200 and store the uncompilable part.
Why: a client's broken template passes validation and only misbehaves at send time; the emulator cannot be used to test template-compilation handling at all.
Fix: the CreateTemplate/UpdateTemplate handlers' template validation — compile each part and raise InvalidTemplateException with SES's sentence.
Traces: ses.template-with-an-unclosed-handlebars-block-rejected, ses.update-template-uncompilable-handlebars-rejected.

Cause 2 of 9: CreateTemplate accepts a template with a subject and no body part.
AWS: Smithy: the Template structure is documented as "the content of the email, composed of a subject line and either an HTML part or a text-only part" — SubjectPart, TextPart and HtmlPart are each optional in the model, so the rule is enforced at runtime. Recorded behavior: a template carrying only TemplateName and SubjectPart is refused with Code `InvalidParameterValue` and the fixed message `Template must specify at least one of the parts.`, nothing is stored (GetTemplate answers `TemplateDoesNotExist` / `Template <name> does not exist.`), and adding a TextPart makes the identical create succeed.
Emulator: answers HTTP 200 and stores the body-less template.
Why: a client stores a template that can never produce a message body, and discovers it only when a send renders empty.
Fix: the CreateTemplate handler's validation of the Template structure.
Traces: ses.template-without-a-body-part-rejected.

Cause 3 of 9: TestRenderTemplate answers the wrong error class and sentence for a template naming an unknown partial.
AWS: Smithy: TestRenderTemplate declares InvalidRenderingParameterException, MissingRenderingAttributeException and TemplateDoesNotExistException, and InvalidTemplateException is documented as "the template that you specified could not be rendered. This issue may occur when a template refers to a partial that does not exist." Recorded behavior: a stored part containing `{{> <partial>}}` for a partial no template defines renders as Code `InvalidTemplate` with `Invalid template: Unknown partial <<partial>>` — fixed text `Invalid template: Unknown partial <` and `>`, with the partial's name from the stored template as the variable part. (The update that stores the partial reference is itself accepted, and removing it renders again.)
Emulator: answers Code `InvalidRenderingParameter` with `The template could not be rendered with the replacement values provided.` — the wrong error class, and a sentence that blames the caller's replacement values rather than naming the missing partial.
Why: a caller cannot tell a missing partial from bad render data, and cannot learn which partial is missing.
Fix: TestRenderTemplate's render path — report an unresolved partial as InvalidTemplateException naming it.
Traces: ses.update-template-unknown-partial-stored-then-render-rejected.

Cause 4 of 9: a template part's CRLF line endings are rewritten to LF, so GetTemplate does not read back what was stored.
AWS: recorded behavior only: CreateTemplate stores each part byte-for-byte and GetTemplate returns exactly the parts the template holds — a TextPart sent with `\r\n` line endings reads back with `\r\n`.
Emulator: a TextPart sent as `Hello {{who}},\r\nyour order {{order}} ships today.` reads back as `Hello {{who}},\nyour order {{order}} ships today.`; the CR is dropped.
Why: a client that round-trips a template (read, edit, write) silently loses the CRLF line endings MIME bodies are built from, and any comparison of the stored template against its source fails.
Fix: the template state / GetTemplate serializer — store and return the part bodies verbatim, with no line-ending normalization.
Traces: ses.get-template-omits-parts-the-template-does-not-set.

Cause 5 of 9: CreateConfigurationSetEventDestination does not enforce the CloudWatch DefaultDimensionValue length bound.
AWS: Smithy: CloudWatchDimensionConfiguration.DefaultDimensionValue is required and its documentation states the default value must meet the dimension's requirements. Recorded behavior: a default value of exactly 255 characters is stored whole, and 256 characters is refused with Code `InvalidParameterValue` and message `Default value <value> for dimension <name> exceeds the maximum length <255>.` — fixed text `Default value <`, `> for dimension <`, `> exceeds the maximum length <`, `>.`, with the rejected value, the dimension name from the request and the bound 255 as the variable parts; the refused destination is not added.
Emulator: answers HTTP 200 for the 256-character value and adds the destination.
Why: an event destination that real SES refuses is created, and CloudWatch publishing with an over-long default dimension value diverges at runtime.
Fix: the CreateConfigurationSetEventDestination handler's CloudWatch-destination validation.
Traces: ses.cloudwatch-destination-default-value-past-255-characters-rejected.

Cause 6 of 9: the CloudWatch DimensionName grammar check uses the wrong error class and sentence, and accepts a character SES refuses.
AWS: Smithy: CloudWatchDimensionConfiguration.DimensionName is required and documented as "Contain only ASCII letters (a-z, A-Z), numbers (0-9), underscores (_), dashes (-), or colons (:)" and "Contain 256 characters or fewer". Recorded behavior is narrower than that prose: both a period and a colon are refused, with Code `InvalidParameterValue` and message `Invalid dimension name <<name>>: only alphanumeric ASCII characters, "_", and "-" are allowed.` — fixed text `Invalid dimension name <`, `>: only alphanumeric ASCII characters, "_", and "-" are allowed.`, with the rejected dimension name from the request as the variable part; nothing is stored, while a name of letters, digits, `_` and `-` is accepted and reads back as sent.
Emulator: refuses the period with Code `InvalidCloudWatchDestination` and its own sentence `Invalid DimensionName "order.campaign": DimensionName must contain only ASCII letters (a-z, A-Z), numbers (0-9), underscores (_), dashes (-), or colons (:), and 256 characters or fewer` — wrong error class, wrong sentence, and a grammar that would accept the colon SES refuses.
Why: a client branching on `InvalidParameterValue` sees an unexpected class; a colon-bearing dimension name is accepted here and refused by AWS.
Fix: the CreateConfigurationSetEventDestination handler's dimension-name validation (grammar and refusal).
Traces: ses.cloudwatch-dimension-name-period-or-colon-rejected.

Cause 7 of 9: a linkTag CloudWatch dimension is accepted without the click event type.
AWS: Smithy: CreateConfigurationSetEventDestination declares InvalidCloudWatchDestinationException (awsQueryError `InvalidCloudWatchDestination`, HTTP 400), and DimensionValueSource documents `linkTag` as "put a custom tag on any link included in your email". Recorded behavior: a destination whose dimension takes its value from a link tag but whose MatchingEventTypes omit `click` is refused with Code `InvalidCloudWatchDestination` and the fixed message `Click event type must be specified for a link tag dimension` (no variable part) and is not stored; adding `click` makes the identical create succeed.
Emulator: answers HTTP 200 and stores the destination.
Why: a destination SES refuses is created, so a client never learns its link-tag dimension can never be populated.
Fix: the CreateConfigurationSetEventDestination handler's CloudWatch-destination validation (cross-check DimensionValueSource against MatchingEventTypes).
Traces: ses.cloudwatch-link-tag-dimension-without-click-event-rejected.

Cause 8 of 9: CreateReceiptFilter refuses a legal 64-character filter name that contains a period.
AWS: Smithy: ReceiptFilter.Name documents "Contain only ASCII letters (a-z, A-Z), numbers (0-9), underscores (_), or dashes (-)", "Start and end with a letter or number" and "Contain 64 characters or fewer". Recorded behavior is wider than that prose: a name containing a period is accepted and listed by ListReceiptFilters (the console walkthrough lists the period among allowed characters), including at the full 64 characters.
Emulator: refuses such a name with `InvalidParameterValue` / `Filter name must contain only ASCII letters, numbers, underscores or dashes, start and end with a letter or number, and contain 64 characters or fewer, got "…"`, so the create fails outright and the check errors before it can even test the over-length name.
Why: a filter name AWS accepts cannot be created against the emulator at all — a valid request is refused.
Fix: the CreateReceiptFilter handler's name grammar.
Traces: ses.receipt-filter-name-over-64-characters-rejected.

Cause 9 of 9: the receipt-filter name refusal carries an emulator-authored sentence.
AWS: recorded behavior: every refused filter name — one character past 64, a leading dash, a trailing underscore, or one containing a space — is refused with Code `InvalidParameterValue` and message `Not a valid filterName: <name>` — fixed text `Not a valid filterName: ` plus the rejected Name from the request; nothing is stored and the accepted names stay listed.
Emulator: answers the right code but its own sentence, `Filter name must contain only ASCII letters, numbers, underscores or dashes, start and end with a letter or number, and contain 64 characters or fewer, got "<name>"`.
Why: a client or test matching SES's refusal text sees a message SES never writes; this is a separate defect from cause 8 (which is the grammar itself) and must be closed separately.
Fix: the CreateReceiptFilter handler's refusal message.
Traces: ses.receipt-filter-name-outside-its-grammar-rejected, ses.receipt-filter-name-over-64-characters-rejected.

## Evidence
Replayed against the emulator (suite service heading `### ses`):

Cause 1 — CreateTemplate with TextPart '{{#if vip}}gold member' and UpdateTemplate with SubjectPart 'Order {{#if order}}{{order}}' both answered 'a normal answer {… "HTTPStatusCode": 200 …}'; expected ('InvalidTemplate', 'Handlebars compilation failed for input Template Content').

Cause 2 — CreateTemplate(Template={TemplateName, SubjectPart:'Hello'}) answered 200; expected ('InvalidParameterValue', 'Template must specify at least one of the parts.').

Cause 3 — TestRenderTemplate on a template whose TextPart is 'Hi {{guest}} {{> <partial>}}': got ('InvalidRenderingParameter', 'The template could not be rendered with the replacement values provided.'); expected ('InvalidTemplate', 'Invalid template: Unknown partial <<partial>>').

Cause 4 — GetTemplate read back TextPart 'Hello {{who}},\nyour order {{order}} ships today.' for a part created as 'Hello {{who}},\r\nyour order {{order}} ships today.'.

Cause 5 — CreateConfigurationSetEventDestination with DefaultDimensionValue of 256 characters answered 200 ('expected a refusal, but the call succeeded: {… "HTTPStatusCode": 200 …}'); expected ('InvalidParameterValue', 'Default value <…> for dimension <tenant> exceeds the maximum length <255>.'). The 255-character value is stored whole.

Cause 6 — DimensionName 'order.campaign': got ('InvalidCloudWatchDestination', 'Invalid DimensionName "order.campaign": DimensionName must contain only ASCII letters (a-z, A-Z), numbers (0-9), underscores (_), dashes (-), or colons (:), and 256 characters or fewer'); expected ('InvalidParameterValue', 'Invalid dimension name <order.campaign>: only alphanumeric ASCII characters, "_", and "-" are allowed.'). The colon form ('order:campaign') is refused by AWS too but passes the emulator's grammar.

Cause 7 — CreateConfigurationSetEventDestination with DimensionValueSource 'linkTag' and MatchingEventTypes ['send','open'] answered 200; expected ('InvalidCloudWatchDestination', 'Click event type must be specified for a link tag dimension').

Cause 8 — CreateReceiptFilter(Name='sim2real-ipflend0d829a944af.aaaa…' — 64 characters including a period) raised ClientError (InvalidParameterValue) 'Filter name must contain only ASCII letters, numbers, underscores or dashes, start and end with a letter or number, and contain 64 characters or fewer, got "…"'; AWS accepts and lists it.

Cause 9 — a 65-character name: got ('InvalidParameterValue', 'Filter name must contain only ASCII letters, numbers, underscores or dashes, …, got "…"'); expected ('InvalidParameterValue', 'Not a valid filterName: <name>'). Same for a leading dash, a trailing underscore and a space.

## Steps to Reproduce
Replay the listed behavioral checks against the emulator (suite simparity-behavioral-aws-v1, service ses):
1. ses.template-with-an-unclosed-handlebars-block-rejected / ses.update-template-uncompilable-handlebars-rejected — CreateTemplate with TextPart '{{#if vip}}gold member'; UpdateTemplate with SubjectPart 'Order {{#if order}}{{order}}'.
2. ses.template-without-a-body-part-rejected — CreateTemplate(Template={TemplateName:<n>, SubjectPart:'Hello'}).
3. ses.update-template-unknown-partial-stored-then-render-rejected — UpdateTemplate storing TextPart 'Hi {{guest}} {{> nopart…}}', then TestRenderTemplate.
4. ses.get-template-omits-parts-the-template-does-not-set — CreateTemplate with a TextPart containing '\r\n', then GetTemplate and compare byte-for-byte.
5. ses.cloudwatch-destination-default-value-past-255-characters-rejected — CreateConfigurationSetEventDestination with a 255- then a 256-character DefaultDimensionValue.
6. ses.cloudwatch-dimension-name-period-or-colon-rejected — the same call with DimensionName 'order.campaign' and 'order:campaign'.
7. ses.cloudwatch-link-tag-dimension-without-click-event-rejected — the same call with DimensionValueSource 'linkTag' and MatchingEventTypes ['send','open'], then with 'click' added.
8. ses.receipt-filter-name-over-64-characters-rejected — CreateReceiptFilter with a 64-character name containing a period, then the same name plus one character.
9. ses.receipt-filter-name-outside-its-grammar-rejected — CreateReceiptFilter with a 65-character name, a leading dash, a trailing underscore and a name containing a space.
