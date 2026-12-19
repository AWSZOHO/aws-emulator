// SPDX-License-Identifier: CC0-1.0

//! The ONE construction of an AWS SDK client over the in-process callback into
//! this same emulator, which every call this service makes to another one goes
//! through.
//!
//! The callback ([`smithy_server_runtime::OperationContext::callback`]) is the
//! framework's documented seam for calling another emulated service: it routes in
//! process, so no network client is configured anywhere here and nothing leaves
//! the process. The credentials are the callback's, which sign the hop and never
//! appear in a response.
//!
//! Stated once so the clients this service builds cannot drift apart in what they
//! disable: the transport is in-process, so there is nothing to retry, time out or
//! watch for a stalled stream — and each of those would need a sleep
//! implementation these clients are not given — and the identity is not cached,
//! the credentials being handed over directly.

/// An AWS SDK client of `$sdk` over the in-process callback, addressed at
/// `$endpoint` and signed for `$region`.
///
/// The first form takes a CALLBACK handle, for the code that holds one rather
/// than an operation context (an environment's event notifications, published
/// long after the call that recorded them); the second takes a handler's `ctx`.
macro_rules! callback_client {
    ($sdk:ident, callback = $callback:expr, $endpoint:expr, $region:expr) => {{
        let config = ::$sdk::Config::builder()
            .behavior_version(::$sdk::config::BehaviorVersion::latest())
            .http_client($callback.http_client())
            .credentials_provider($callback.aws_credentials_provider())
            .region(::$sdk::config::Region::new($region.to_string()))
            .endpoint_url($endpoint)
            .retry_config(::$sdk::config::retry::RetryConfig::disabled())
            .timeout_config(::$sdk::config::timeout::TimeoutConfig::disabled())
            .identity_cache(::$sdk::config::IdentityCache::no_cache())
            .stalled_stream_protection(::$sdk::config::StalledStreamProtectionConfig::disabled())
            .build();
        ::$sdk::Client::from_conf(config)
    }};
    ($sdk:ident, $ctx:expr, $endpoint:expr, $region:expr) => {{
        callback_client!($sdk, callback = $ctx.callback(), $endpoint, $region)
    }};
}

// `macro_rules!` is in scope only in the text that follows it, so the macro is
// re-exported for the modules of `state` that build a client with it.
pub(crate) use callback_client;
