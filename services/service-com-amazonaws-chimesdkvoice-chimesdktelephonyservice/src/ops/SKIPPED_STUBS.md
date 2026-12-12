# Skipped operation stubs

The scaffold op-stub generator declined to emit a stub for the operations
below. Every remaining decline class is one the generator cannot TYPE: a
Unit/absent input, a `@streaming` member (event-stream union or streaming
blob), a member whose target is a shape kind that has no Rust type, or a
malformed model. A stub that does not compile would break the tenant build,
so each is left modeled-but-unwired — hand-author it in `ops/<op>.rs`, using
a rendered sibling as the pattern.

Note the difference from a SCAFFOLDED operation. Both answer HTTP 501, but a
scaffolded op has a compile-checked typed skeleton and is in the service's
`operations(...)` allow-list; an op listed here has neither, and is answered
by the framework's unroutable-operation path instead.

An output that is a SCALAR, list or map is declined: only a structure or a
union can be declared as `{Op}Output`. A `@required` union member and a
`@required`-member reference cycle are NOT decline reasons — a scaffolded
handler returns an error, so it never has to construct a value.

`GetGlobalSettings` is the one operation of this service still declined: its input is
`smithy.api#Unit`, which the generator does not emit yet, so it has no handler file and
no entry in the service's `operations(...)` allow-list.

`GetPhoneNumberSettings` and `ListAvailableVoiceConnectorRegions` were declined for the
same reason and have since been hand-authored in
`src/ops/get_phone_number_settings.rs` and
`src/ops/list_available_voice_connector_regions.rs`, which puts them in that allow-list
(`build.rs` derives it from each ops file's `//! @op <Name>` header).

// SKIPPED: GetGlobalSettings — unsupported shape construct: operation 'GetGlobalSettings' has a Unit/absent input, which the generator does not emit yet
// Declined when this service was scaffolded, now implemented:
// SKIPPED: GetPhoneNumberSettings — unsupported shape construct: operation 'GetPhoneNumberSettings' has a Unit/absent input, which the generator does not emit yet
// SKIPPED: ListAvailableVoiceConnectorRegions — unsupported shape construct: operation 'ListAvailableVoiceConnectorRegions' has a Unit/absent input, which the generator does not emit yet
