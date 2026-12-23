// SPDX-License-Identifier: CC0-1.0

//! What the GALLERY's data plane rests on: the `docker login` credentials this registry has
//! issued, and the bearer tokens its token endpoint has minted against them.
//!
//! # The credential a client logs in with
//!
//! `GetAuthorizationToken` mints a token that decodes to `user:password` "for public registry
//! authentication using `docker login`" (`AuthorizationData$authorizationToken`), and a client
//! presents that pair as HTTP Basic authorization to the registry's TOKEN endpoint
//! (`crate::service::registry_v2`), which is where a registry client exchanges it for the
//! bearer token the registry API itself takes. So the credential has to be one this registry
//! can still RECOGNISE when that exchange arrives, which is why every issue is recorded here,
//! and an exchange presenting anything else is refused.
//!
//! # The bearer token the registry API takes
//!
//! The Docker Registry v2 API of a public registry is reached with a BEARER token: a client
//! that has none is answered `401` with the `Www-Authenticate: Bearer realm=…,service=…`
//! challenge that says where to fetch one, fetches it, and presents it on every later request.
//! A public registry issues such a token to ANYONE — that is what makes a public repository
//! anonymously pullable — so a token minted for a client that presented no credential at all
//! is a token this registry honours for READS; only a token minted against a login credential
//! above authorizes a WRITE ([`GalleryToken::may_push`]).
//!
//! What is recorded for either is NOT the secret: it is the content digest of it
//! ([`super::content_digest`], the digest this registry addresses content by), under which the
//! record is keyed. A presented value is digested and looked up, so this registry can tell its
//! own credential from any other value without holding the secret it handed out.
//!
//! Both tables are bounded ([`MAX_GALLERY_CREDENTIALS`], [`MAX_GALLERY_TOKENS`]) and every
//! issue first drops what the clock has already expired: each is valid for a published window,
//! so an expired record authenticates nothing whether or not anybody looks at it.

use super::*;

/// How many issued `docker login` credentials this registry remembers at once.
///
/// See [`MAX_REPOSITORIES`] for why a generated emulator needs an entry cap at all: one
/// `GetAuthorizationToken` call adds one record, and a client may call it as often as it
/// likes. Expired records are dropped before a new one is taken, so a client is bounded by how
/// many tokens it takes inside ONE token lifetime rather than by how many it has ever taken;
/// past the cap the oldest issue is forgotten, which costs that token its data-plane access
/// and nothing else. The number is this emulator's own bound, not a published AWS quota.
pub const MAX_GALLERY_CREDENTIALS: usize = 1_000;

/// How many bearer tokens the token endpoint remembers at once.
///
/// The same bound for the same reason, over the other secret this plane issues: anyone may ask
/// for an anonymous token, so the table is capped and the oldest issue is forgotten past the
/// cap.
pub const MAX_GALLERY_TOKENS: usize = 1_000;

/// How long a bearer token the token endpoint mints stays valid.
///
/// The window the token endpoint REPORTS for it (`expires_in`, in seconds), and the window
/// this registry honours it for. A registry bearer token is short-lived by design — a client
/// re-fetches one from the realm the challenge names whenever the registry answers `401` — so
/// this is the span this emulator issues them for rather than a published AWS duration.
pub const GALLERY_TOKEN_LIFETIME: ::std::time::Duration = ::std::time::Duration::from_secs(300);

/// One `docker login` credential this registry issued: when it was issued, when it stops being
/// honoured, and the principal it was issued to.
///
/// The password itself is not here — the record is KEYED by its content digest (see the module
/// docs) — so nothing that reads this state reads the secret the caller was handed.
#[derive(Debug, Clone)]
pub struct GalleryCredential {
    /// When `GetAuthorizationToken` issued it.
    pub issued_at: SystemTime,
    /// When it stops being honoured: `issued_at` plus the published token lifetime.
    pub expires_at: SystemTime,
    /// The principal the token was issued to, as `sts:GetCallerIdentity` spells one.
    pub principal_arn: String,
}

/// One bearer token the token endpoint minted: when it stops being honoured, the principal it
/// speaks for, and whether it authorizes a write.
///
/// Keyed by the token's own content digest, exactly as a login credential is.
#[derive(Debug, Clone)]
pub struct GalleryToken {
    /// When it was minted.
    pub issued_at: SystemTime,
    /// When it stops being honoured.
    pub expires_at: SystemTime,
    /// The principal it speaks for, and `None` for one minted for a client that presented no
    /// credential this registry recognised — the anonymous pull a public registry serves.
    pub principal_arn: Option<String>,
    /// Whether the client that fetched it PRESENTED a `docker login` credential, whether or not
    /// this registry had issued its password.
    ///
    /// It is what separates the two refusals a push can meet: a client that presented a login
    /// this registry does not honour has authenticated as far as this plane is concerned and is
    /// DENIED, while one that presented nothing is challenged to authenticate instead.
    pub presented_a_login: bool,
}

impl GalleryCredential {
    /// Whether the window this credential was issued for has closed as of `now`.
    pub fn has_expired(&self, now: SystemTime) -> bool {
        self.expires_at <= now
    }
}

impl GalleryToken {
    /// Whether the window this token was minted for has closed as of `now`.
    pub fn has_expired(&self, now: SystemTime) -> bool {
        self.expires_at <= now
    }

    /// Whether this token authorizes a WRITE to the registry API.
    ///
    /// A public registry serves a pull to anyone, so a token minted for a client that
    /// presented no credential reads; a push is a change to a repository of this account, so
    /// it takes a token minted against a `docker login` credential this registry issued.
    pub fn may_push(&self) -> bool {
        self.principal_arn.is_some()
    }}

/// The key one secret is recorded under: its content digest, the same `sha256:<hex>` form this
/// registry addresses every other piece of content it is handed by.
///
/// Keying by the digest is what lets a presented value be resolved without this registry
/// holding the secret it issued.
pub fn gallery_secret_key(secret: &str) -> String {
    content_digest(secret.as_bytes())
}

impl ComAmazonawsEcrpublicSpencerfrontendserviceState {
    /// Record that this registry issued the `docker login` password `password` to
    /// `principal_arn` at `issued_at`, honoured until `expires_at`.
    ///
    /// Expired records are dropped first, and the oldest issue is forgotten when the table is
    /// still at [`MAX_GALLERY_CREDENTIALS`] afterwards, so the registry remembers the most
    /// recent issues rather than refusing to remember a new one.
    pub fn record_gallery_credential(
        &mut self,
        password: &str,
        issued_at: SystemTime,
        expires_at: SystemTime,
        principal_arn: &str,
    ) {
        self.reclaim_expired_gallery_credentials(issued_at);
        while self.gallery_credentials.len() >= MAX_GALLERY_CREDENTIALS {
            let Some(oldest) = self
                .gallery_credentials
                .iter()
                .min_by_key(|(_key, held)| held.issued_at)
                .map(|(key, _held)| key.clone())
            else {
                break;
            };
            self.gallery_credentials.remove(&oldest);
        }
        self.gallery_credentials.insert(
            gallery_secret_key(password),
            GalleryCredential {
                issued_at,
                expires_at,
                principal_arn: principal_arn.to_string(),
            },
        );
    }

    /// Drop every issued credential whose window has closed as of `now`.
    ///
    /// Expiry is the clock's, not a caller's: a record past its window honours nothing whether
    /// or not anything has looked at it, so dropping it changes nothing a later caller can
    /// observe.
    pub fn reclaim_expired_gallery_credentials(&mut self, now: SystemTime) {
        self.gallery_credentials
            .retain(|_key, held| !held.has_expired(now));
    }

    /// The record of the `docker login` password `password`, when this registry issued it and
    /// still honours it at `now`.
    ///
    /// A password this registry never issued, and one whose window has closed, both answer
    /// `None`: the token endpoint refuses either the same way, so a client learns nothing from
    /// the difference.
    pub fn honoured_gallery_credential(
        &self,
        password: &str,
        now: SystemTime,
    ) -> Option<&GalleryCredential> {
        self.gallery_credentials
            .get(&gallery_secret_key(password))
            .filter(|held| !held.has_expired(now))
    }

    /// Record that the token endpoint minted the bearer token `token` at `issued_at`, honoured
    /// until `expires_at`, for `principal_arn` — `None` for the anonymous token a public
    /// registry mints for a client that presented no credential.
    ///
    /// Bounded exactly as a login credential's record is ([`MAX_GALLERY_TOKENS`]).
    pub fn record_gallery_token(
        &mut self,
        token: &str,
        issued_at: SystemTime,
        expires_at: SystemTime,
        principal_arn: Option<&str>,
        presented_a_login: bool,
    ) {
        self.reclaim_expired_gallery_tokens(issued_at);
        while self.gallery_tokens.len() >= MAX_GALLERY_TOKENS {
            let Some(oldest) = self
                .gallery_tokens
                .iter()
                .min_by_key(|(_key, held)| held.issued_at)
                .map(|(key, _held)| key.clone())
            else {
                break;
            };
            self.gallery_tokens.remove(&oldest);
        }
        self.gallery_tokens.insert(
            gallery_secret_key(token),
            GalleryToken {
                issued_at,
                expires_at,
                principal_arn: principal_arn.map(ToString::to_string),
                presented_a_login,
            },
        );
    }

    /// Drop every minted token whose window has closed as of `now`.
    pub fn reclaim_expired_gallery_tokens(&mut self, now: SystemTime) {
        self.gallery_tokens
            .retain(|_key, held| !held.has_expired(now));
    }

    /// The record of the bearer token `token`, when this registry minted it and still honours
    /// it at `now`.
    pub fn honoured_gallery_token(&self, token: &str, now: SystemTime) -> Option<&GalleryToken> {
        self.gallery_tokens
            .get(&gallery_secret_key(token))
            .filter(|held| !held.has_expired(now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// A credential is honoured exactly inside the window it was issued for, and only for the
    /// secret it was issued as.
    ///
    /// The rows differ along what the rule generalises over: the instant the lookup is made
    /// at (the issue, inside the window, the instant it closes, after it), and the secret
    /// presented (the one issued, another one, and the empty value).
    #[test]
    fn a_credential_is_honoured_inside_its_window_and_for_its_own_secret() {
        let issued_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let expires_at = issued_at + Duration::from_secs(600);
        let mut store = ComAmazonawsEcrpublicSpencerfrontendserviceState::default();
        store.record_gallery_credential("the-password", issued_at, expires_at, "arn:principal");

        let instants = [
            ("the instant it was issued", issued_at, true),
            ("inside the window", issued_at + Duration::from_secs(1), true),
            ("one second before it closes", expires_at - Duration::from_secs(1), true),
            ("the instant it closes", expires_at, false),
            ("after it closed", expires_at + Duration::from_secs(1), false),
        ];
        for (case, now, honoured) in instants {
            assert_eq!(
                store.honoured_gallery_credential("the-password", now).is_some(),
                honoured,
                "case {case:?}: expected honoured = {honoured}"
            );
        }
        for (case, presented) in [("another secret", "not-the-password"), ("the empty value", "")] {
            assert!(
                store
                    .honoured_gallery_credential(presented, issued_at)
                    .is_none(),
                "case {case:?}: expected a secret this registry never issued to be refused"
            );
        }

        // An expired record is dropped by the clock, not by a reader.
        store.reclaim_expired_gallery_credentials(expires_at);
        assert!(
            store.gallery_credentials.is_empty(),
            "expected the closed window's record to be reclaimed, got {:?}",
            store.gallery_credentials
        );
    }

    /// A bearer token is honoured inside its window, and only a token minted against a login
    /// credential authorizes a write.
    #[test]
    fn a_token_reads_for_anyone_and_writes_only_for_a_logged_in_principal() {
        let issued_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let expires_at = issued_at + GALLERY_TOKEN_LIFETIME;
        let mut store = ComAmazonawsEcrpublicSpencerfrontendserviceState::default();
        store.record_gallery_token("anonymous-token", issued_at, expires_at, None, false);
        store.record_gallery_token("push-token", issued_at, expires_at, Some("arn:principal"), true);

        let rows = [
            ("the anonymous token", "anonymous-token", true, false),
            ("a token minted against a credential", "push-token", true, true),
            ("a token this registry never minted", "forged", false, false),
        ];
        for (case, presented, honoured, may_push) in rows {
            let held = store.honoured_gallery_token(presented, issued_at);
            assert_eq!(
                held.is_some(),
                honoured,
                "case {case:?}: expected honoured = {honoured}"
            );
            assert_eq!(
                held.is_some_and(GalleryToken::may_push),
                may_push,
                "case {case:?}: expected may_push = {may_push}"
            );
        }
        assert!(
            store
                .honoured_gallery_token("anonymous-token", expires_at)
                .is_none(),
            "expected a token past its window to be honoured no longer"
        );
    }
}
