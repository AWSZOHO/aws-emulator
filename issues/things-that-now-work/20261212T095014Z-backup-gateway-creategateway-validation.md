Issue-Severity: LOW
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: f3e44793c7d0d1e29ca17a074d712bd3afad3e00

# The crate README's two-request create recipe asks for an activation key in us-west-2 but creates the gateway with no region, so following it as written is refused with the ActivationKeyNotFound the README's own next paragraph describes

_Filed: 2026-12-12T09:50:14Z_
_Operation: CreateGateway | Class: validation_

> _Note: this issue was identified against the code base at commit `f3e44793c7d0d1e29ca17a074d712bd3afad3e00`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`README.md` documents the only way to obtain an `ActivationKey` for this emulator: an unsigned activation handshake, then a `CreateGateway` that redeems it. The handshake command it gives asks for a key in `us-west-2` (`activationRegion=us-west-2`); the create command directly under it is an `aws backup-gateway create-gateway` invocation with NO `--region`, so it is signed for whatever region the reader's CLI is configured with (and, with authentication off, no credential scope at all, which the store falls back to `DEFAULT_REGION` = `us-east-1` for).

A redemption is region-scoped: `CreateGateway` reads the region off the signed request and only accepts a pending activation issued for that same region. So the two commands as printed only work if the reader's ambient region happens to be `us-west-2`; in every other case step 2 answers HTTP 400 `ValidationException` / `ErrorCode` `ActivationKeyNotFound` — which is precisely the refusal the README's own closing paragraph, two lines below the snippet, says is reserved for "a key … issued for another region".

The crate's own test harness pairs the two halves correctly (it issues the key for the very region it then signs the create for), so the README snippet is the odd one out: it should carry `--region us-west-2` on the create (or ask the handshake for the reader's own region).

## Evidence

The two commands the README prescribes — `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/README.md:118-127`:
```
this emulator serves that handshake ... So the way to create a gateway is two requests:

```sh
# 1. the handshake: an unsigned GET of the endpoint root, answered with the key
key=$(curl -sk "https://localhost:9297/?activationRegion=us-west-2&gatewayType=BACKUP_VM&no_redirect")

# 2. the create, which redeems that activation
aws backup-gateway create-gateway --activation-key "$key" \
    --gateway-display-name my-gateway --gateway-type BACKUP_VM
```
```
and the rule the same file states immediately afterwards — `README.md:129-131`:
```
A key nothing issued, one a create already redeemed, or one issued for another region is
refused with HTTP 400 `ValidationException` / `ErrorCode` `ActivationKeyNotFound`, which is
what AWS answers a key it has no activation record for.
```

The code that makes step 2 region-scoped — `src/ops/create_gateway.rs:179` and `:197-209`:
```
        let region = crate::state::request_region(ctx.parts());
...
        if !store.activation_key_is_redeemable(&input.activation_key, &region) {
...
            return Err(CreateGatewayErrorModeled::ValidationException(ValidationException {
                error_code: Some(crate::state::ACTIVATION_KEY_NOT_FOUND.to_string()),
```
with the predicate it calls — `src/state.rs:2180-2184`:
```
    pub fn activation_key_is_redeemable(&self, key: &str, region: &str) -> bool {
        self.pending_activations
            .get(key)
            .is_some_and(|pending| pending.region == arn_region(region))
    }
```
the region the create is judged by — `src/state.rs:3982-3986`:
```
    pub fn request_region(parts: &::http::request::Parts) -> String {
        ::emulator_server::sigv4_credential_scope(&parts.headers)
            .map(|scope| arn_region(&scope.region))
            .unwrap_or_else(|| DEFAULT_REGION.to_string())
    }
```
(`DEFAULT_REGION` is `us-east-1`, `src/state.rs:786`), and the store's statement of the rule — `src/state.rs:1155-1160`:
```
    /// The region the handshake asked for the key in, normalised through [`arn_region`].
    ///
    /// An activation key is issued for ONE region — which is what the handshake's
    /// `activationRegion` names — so a create addressed to another region's endpoint
    /// presents a key that region's service never issued.
```

That the crate's own harness keeps the two halves in step, unlike the README — `tests/all/gateway_lifecycle.rs:40-42` and `:62-72`:
```
/// The region the requests below are signed for. Deliberately NOT the emulator's
/// `us-east-1` fallback: a minted ARN has to carry the region the caller addressed.
pub(crate) const REGION: &str = "us-west-2";
...
pub(crate) async fn issued_activation_key(router: &MultiServiceRouter) -> String {
    issued_activation_key_for(router, REGION).await
}
...
    let reply = activation_handshake(router, &format!("activationRegion={region}")).await;
```
and the signed region every create is then dispatched with — `tests/all/gateway_lifecycle.rs:105-112` (`Credential=.../{region}/backup-gateway/aws4_request`).

## Steps to Reproduce

1. Open `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/README.md:118-127` and read the two commands it says are "the way to create a gateway".
2. Note step 1 asks the handshake for `activationRegion=us-west-2`, and step 2 (`aws backup-gateway create-gateway …`) names no `--region`, so it is signed for the caller's configured region.
3. Follow `src/ops/create_gateway.rs:179` -> `crate::state::request_region` (`src/state.rs:3982-3986`): the create is judged by the region of its own SigV4 credential scope, falling back to `DEFAULT_REGION` (`us-east-1`, `src/state.rs:786`) when unsigned.
4. Follow `src/ops/create_gateway.rs:197` -> `activation_key_is_redeemable` (`src/state.rs:2180-2184`): the pending activation is only redeemable when `pending.region` equals that region.
5. Conclude that running the README's two commands with any default region other than `us-west-2` answers 400 `ValidationException` / `ActivationKeyNotFound` — the refusal `README.md:129-131` itself documents for "a key … issued for another region".
6. Compare `tests/all/gateway_lifecycle.rs:40-42, 62-72, 105-112`, where the handshake region and the create's signing region are the same constant, and fix the README snippet the same way (add `--region us-west-2` to step 2, or ask the handshake for the reader's own region).
