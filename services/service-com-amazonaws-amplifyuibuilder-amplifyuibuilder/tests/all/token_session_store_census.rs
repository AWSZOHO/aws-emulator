// SPDX-License-Identifier: CC0-1.0

//! WHICH writing paths reach the ONE token-session store of this service, and what this
//! store's prose may attribute to them.
//!
//! The RULE under test: the session store has more than one WRITING PATH — a refresh
//! replaces the session it addresses, an exchange starts one — and both reach it through
//! the same seams and the same record, so a doc over anything those paths SHARE which
//! attributes it to a path names EVERY path that reaches it. A census naming one path tells
//! its reader the other does not reach the store at all, which is how the two sides of one
//! crate come to disagree about whom a bound refuses or whose value a member records; the
//! statement is the one place an editor of a shared seam looks to see who depends on it.
//!
//! Both halves are DERIVED from `src/state.rs` rather than written out here:
//!
//! * the writing PATHS, off the public store methods whose bodies call the one write over
//!   the session map, and the word each path is named by, off those methods' own names;
//! * the SHARED items, off every documented item of the file whose name names the session
//!   store or the session record, minus the items whose own name names ONE path — those are
//!   that path's own and may speak of it alone.
//!
//! So a path the store gains, a seam added beside the ones it has, and a member added to the
//! session record are held without a row being written for them, and the reading itself is
//! checked against sources that DO state a short census, so a pass means the censuses are
//! complete rather than that nothing was read.
//!
//! The last case closes the loop on the wire: both writing paths are driven over HTTP and the
//! session each wrote is read back from the shared engine, so the client the record carries
//! is the one the request named — for an exchange as much as for a refresh — and a session is
//! named by that client on both paths. The bound's own wire half belongs to
//! `token_refusal_draws_no_secret.rs` and `emulator_store_bound_refusals.rs`, which drive both
//! token operations against it; each suite in this crate carries its own request harness, so
//! this one does too.
//!
//! The doc-block scanner is the one [`super::sibling_census_completeness`] owns, so this file
//! holds no second copy of it. [`super::client_token_release_carve_out`] applies this kind of
//! rule to the idempotency-token maps, and reads the store's own source the same way.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_amplifyuibuilder_amplifyuibuilder::state::{
    service_state, ProviderTokenKey, ProviderTokenSession,
};
use service_com_amazonaws_amplifyuibuilder_amplifyuibuilder::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The store under test, pinned at COMPILE time rather than read from disk when the test
/// runs, so the suite checks the source it was built from and touches no filesystem.
const STATE_SOURCE: &str = include_str!("../../src/state.rs");

/// The path the assertions name, so a failure says which file to edit.
const STATE_PATH: &str = "src/state.rs";

/// The ONE write over the session map, as a caller of it spells it: a public store method
/// whose body calls this is a writing path of the store.
const SESSION_WRITE: &str = "put_provider_token_session(";

/// The record both writing paths write through that seam. Its members are written on every
/// path, so each member's doc is a doc over something the paths share.
const SESSION_RECORD: &str = "pub struct ProviderTokenSession {";

/// What marks an item's NAME as belonging to the token-session family, compared against the
/// name lowercased and without its underscores so `PROVIDER_TOKEN_SESSION_QUOTA` and
/// `ProviderTokenSession` read alike: the store's map, and the record it holds.
const FAMILY_MARKERS: [&str; 2] = ["providertoken", "tokensession"];

/// The fewest characters a prose word and a path's word must share for the word to name that
/// path, so a short word that merely opens the same letters names none.
const STEM_CHARS: usize = 6;

/// The nouns a path's word stands in front of when it names the SECRET a session is named by
/// rather than the operation: both paths carry a refresh token, so "a refresh token" in a
/// sentence attributes nothing to the refreshing path.
const SECRET_NOUNS: [&str; 2] = ["token", "tokens"];

/// Every line of a file that is CODE: a comment or doc line is dropped, so prose that NAMES a
/// seam is never read as code that calls it.
fn code_lines(source: &str) -> impl Iterator<Item = &str> {
    source
        .lines()
        .map(str::trim_start)
        .filter(|line| !line.starts_with("//"))
}

/// A name as [`FAMILY_MARKERS`] are compared against it.
fn normalised(name: &str) -> String {
    name.to_lowercase().replace('_', "")
}

/// The name of the item a signature line opens: the identifier that follows the visibility
/// and the kind keyword, which is also the field name of a struct member.
fn item_name(signature: &str) -> String {
    let mut rest = signature.trim_start();
    for visibility in ["pub(crate) ", "pub(super) ", "pub "] {
        if let Some(stripped) = rest.strip_prefix(visibility) {
            rest = stripped;
            break;
        }
    }
    for keyword in [
        "async fn ",
        "fn ",
        "const ",
        "static ",
        "struct ",
        "enum ",
        "type ",
    ] {
        if let Some(stripped) = rest.strip_prefix(keyword) {
            rest = stripped;
            break;
        }
    }
    rest.chars()
        .take_while(|character| character.is_ascii_alphanumeric() || *character == '_')
        .collect()
}

/// One WRITING PATH of the session store: the public store method that writes through the one
/// write, and the word this store names that path by.
#[derive(Debug, Clone, PartialEq, Eq)]
struct WritePath {
    method: String,
    word: String,
}

/// The word a writing path is named by: the LAST word of its method's name that the shared
/// write seam's own name does not carry, so what is left of `refresh_provider_token_session`
/// and of `start_exchanged_provider_token_session` is the verb each path is spoken of as.
fn path_word(method: &str) -> String {
    let shared: Vec<&str> = SESSION_WRITE.trim_end_matches('(').split('_').collect();
    method
        .split('_')
        .rfind(|word| !shared.contains(word))
        .unwrap_or(method)
        .to_string()
}

/// Every writing path of the session store, derived from the store's code: the public methods
/// whose bodies call the one write over the session map.
fn write_paths(source: &str) -> Vec<WritePath> {
    let mut open: Option<String> = None;
    let mut paths: Vec<WritePath> = Vec::new();
    for line in code_lines(source) {
        if let Some(rest) = line.strip_prefix("pub fn ") {
            open = Some(item_name(rest));
            continue;
        }
        if line.starts_with("fn ") {
            // A private helper is no path: it is the one place the write lives.
            open = None;
            continue;
        }
        if !line.contains(SESSION_WRITE) {
            continue;
        }
        if let Some(method) = open.take() {
            let word = path_word(&method);
            paths.push(WritePath { method, word });
        }
    }
    paths
}

/// The prose of a doc with every code span taken out: a `` [`Self::refresh_…`] `` link names a
/// path's own seam rather than attributing anything to that path, so a census is read off the
/// PROSE alone.
fn prose(doc: &str) -> String {
    let mut prose = String::new();
    let mut in_code = false;
    for character in doc.chars() {
        if character == '`' {
            in_code = !in_code;
            prose.push(' ');
            continue;
        }
        if !in_code {
            prose.push(character);
        }
    }
    prose
}

/// The words of a doc's prose, lowercased: each maximal run of letters and digits, so
/// "an exchange's" carries the word "exchange".
fn words(doc: &str) -> Vec<String> {
    prose(doc)
        .split(|character: char| !character.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Whether two words share a stem: one opens the other, over at least [`STEM_CHARS`]
/// characters, so "exchanged" is named by "exchange" and "refresh" by "refreshing".
fn same_stem(word: &str, other: &str) -> bool {
    let shared = word.len().min(other.len());
    shared >= STEM_CHARS && (word.starts_with(other) || other.starts_with(word))
}

/// Whether a doc's prose attributes what it documents to one writing path: it names that
/// path's word somewhere the word is the PATH and not the secret a session is named by.
fn names_path(doc_words: &[String], path: &WritePath) -> bool {
    doc_words.iter().enumerate().any(|(at, word)| {
        same_stem(word, &path.word)
            && doc_words
                .get(at + 1)
                .is_none_or(|next| !SECRET_NOUNS.contains(&next.as_str()))
    })
}

/// One documented item of the store that the writing paths SHARE: what the failure names it
/// by, its doc, and the paths that doc attributes it to.
#[derive(Debug)]
struct Shared {
    about: String,
    doc: String,
    named: Vec<String>,
}

/// The body of the session record, as the text between its declaration and the line that
/// closes it: every documented field in it is written on every path.
fn session_record_body(source: &str) -> &str {
    let at = source
        .find(SESSION_RECORD)
        .unwrap_or_else(|| panic!("{STATE_PATH}: expected the file to declare {SESSION_RECORD:?}"));
    let rest = &source[at + SESSION_RECORD.len()..];
    let end = rest
        .find("\n}")
        .unwrap_or_else(|| panic!("{STATE_PATH}: expected {SESSION_RECORD:?} to be closed"));
    &rest[..end]
}

/// Every documented item of the store the writing paths share, with the paths its doc
/// attributes it to: the items whose name names the session store or the session record, and
/// every member of the record — minus the items whose own name names ONE path, which are that
/// path's own.
fn shared_items(source: &str, paths: &[WritePath]) -> Vec<Shared> {
    let named_items = crate::sibling_census_completeness::documented_items(source)
        .into_iter()
        .map(|item| (item_name(&item.signature), item.doc))
        .filter(|(name, _)| {
            let name = normalised(name);
            FAMILY_MARKERS.iter().any(|marker| name.contains(marker))
        });
    let members = crate::sibling_census_completeness::documented_items(session_record_body(source))
        .into_iter()
        .map(|item| {
            (
                format!("ProviderTokenSession::{}", item_name(&item.signature)),
                item.doc,
            )
        });

    named_items
        .chain(members)
        .filter(|(name, _)| {
            let name = normalised(name);
            !paths
                .iter()
                .any(|path| name.contains(&normalised(&path.word)))
        })
        .map(|(about, doc)| {
            let doc_words = words(&doc);
            let named = paths
                .iter()
                .filter(|path| names_path(&doc_words, path))
                .map(|path| path.word.clone())
                .collect();
            Shared { about, doc, named }
        })
        .collect()
}

/// The two items the store's census was short of before this rule was pinned: a regression
/// floor under the derivation, so a reading that stopped finding them fails here rather than
/// passing over them.
const FORMERLY_SHORT: [&str; 2] = [
    "PROVIDER_TOKEN_SESSION_QUOTA",
    "ProviderTokenSession::client_id",
];

/// The store's writing paths are derived from its code, and every doc over something they
/// share which attributes it to a path names every one of them.
#[test]
fn every_shared_token_session_doc_names_every_writing_path() {
    let paths = write_paths(STATE_SOURCE);
    assert!(
        paths.len() >= 2,
        "{STATE_PATH}: this store is written on more than one path, so the derivation must \
         find them off the methods calling {SESSION_WRITE:?}, got {paths:?}"
    );

    let shared = shared_items(STATE_SOURCE, &paths);
    let about: Vec<&str> = shared.iter().map(|item| item.about.as_str()).collect();
    for item in FORMERLY_SHORT {
        assert!(
            about.contains(&item),
            "case {item:?}: the paths share this item, so the derivation must hold its doc, \
             got {about:?}"
        );
    }
    let complete = shared
        .iter()
        .filter(|item| item.named.len() == paths.len())
        .count();
    assert!(
        complete >= 1,
        "{STATE_PATH}: this store states who writes it, so the reading must find a doc \
         naming every one of {paths:?}; it found none among {} shared items ({about:?})",
        shared.len()
    );

    for item in &shared {
        if item.named.is_empty() {
            // A doc that attributes the item to no path states no census, and owes none.
            continue;
        }
        let unnamed: Vec<&str> = paths
            .iter()
            .filter(|path| !item.named.contains(&path.word))
            .map(|path| path.method.as_str())
            .collect();
        assert!(
            unnamed.is_empty(),
            "case {:?}: the writing paths share this item, so a doc that names one of them \
             names every one; it names {:?} and leaves {unnamed:?} out: {:?}",
            item.about,
            item.named,
            item.doc
        );
    }
}

/// A store source in the shape the reading looks at: two public methods writing through the
/// one write, a bound and a record member above the docs a row gives, and one doc on the
/// refreshing path's own seam.
fn synthetic_store(bound_doc: &str, member_doc: &str, path_doc: &str) -> String {
    format!(
        "impl Store {{\n\
         \x20   /// {path_doc}\n\
         \x20   pub fn refresh_provider_token_session(&mut self) {{\n\
         \x20       self.put_provider_token_session(None);\n\
         \x20   }}\n\
         \n\
         \x20   /// Start the session an exchange of a code grants.\n\
         \x20   pub fn start_exchanged_provider_token_session(&mut self) {{\n\
         \x20       self.put_provider_token_session(Some(digest));\n\
         \x20   }}\n\
         \n\
         \x20   /// The one write both paths funnel through.\n\
         \x20   fn put_provider_token_session(&mut self, digest: Option<String>) {{}}\n\
         }}\n\
         \n\
         /// {bound_doc}\n\
         pub const PROVIDER_TOKEN_SESSION_QUOTA: usize = 7;\n\
         \n\
         /// One live session.\n\
         {SESSION_RECORD}\n\
         \x20   /// {member_doc}\n\
         \x20   pub client_id: Option<String>,\n\
         }}\n"
    )
}

/// One row of the reading's own case: what it stands for, the doc over the shared bound, the
/// doc over the shared member, the doc over the refreshing path's own seam, and the shared
/// items the reading must report as attributed to one path alone.
type ReadingRow = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);

/// The reading the census is derived by FINDS a census short of a path, so the case above
/// cannot pass vacuously. The rows differ along what the rule generalises over: which path a
/// short census names, whether the word names the path or the secret both paths carry, where
/// the doc stands (over the bound, over a member of the record), whether it names the paths in
/// prose or only through a link to one path's seam, and a doc over a path's OWN seam, which
/// owes no census at all.
#[test]
fn the_reading_finds_a_census_short_of_a_writing_path() {
    let complete = "What the store holds before a token request that would start another \
                    session is refused: an exchange, which always starts one, and a refresh \
                    naming a session the store does not hold.";
    let both_on_the_member = "The clientId the request named, an exchange's as much as a \
                              refresh's.";
    let own_seam = "Make the access token the live one of the session this refresh \
                    addresses.";

    let rows: [ReadingRow; 6] = [
        (
            "both docs name both paths",
            complete,
            both_on_the_member,
            own_seam,
            &[],
        ),
        (
            "the bound's census names the refresh alone",
            "What the store holds before a refresh that would start another one is refused.",
            both_on_the_member,
            own_seam,
            &["PROVIDER_TOKEN_SESSION_QUOTA"],
        ),
        (
            "the bound's census names the exchange alone",
            "What the store holds before an exchange that starts another session is refused.",
            both_on_the_member,
            own_seam,
            &["PROVIDER_TOKEN_SESSION_QUOTA"],
        ),
        (
            "the member's doc names the refreshing request alone",
            complete,
            "The clientId the refreshing request named, if it named one.",
            own_seam,
            &["ProviderTokenSession::client_id"],
        ),
        (
            "both docs speak of a refresh token, which is the secret and not a path",
            "What the store holds: a session is named by a refresh token, so without a bound \
             every request naming a fresh refresh token would add an entry.",
            "The clientId carried beside the refresh token this session is named by.",
            own_seam,
            &[],
        ),
        (
            "the shared docs name a path only through a link to its seam",
            "What the store holds, as [`Self::refresh_provider_token_session`] reads it.",
            "The clientId, copied from the key [`Self::refresh_provider_token_session`] \
             takes.",
            own_seam,
            &[],
        ),
    ];

    for (case, bound_doc, member_doc, path_doc, expected) in rows {
        let source = synthetic_store(bound_doc, member_doc, path_doc);
        let paths = write_paths(&source);
        let derived: Vec<String> = paths.iter().map(|path| path.word.clone()).collect();
        assert_eq!(
            derived,
            vec!["refresh".to_string(), "exchanged".to_string()],
            "case {case:?}: expected the writing paths to be read off the methods calling \
             the one write, got {paths:?}"
        );

        let short: Vec<String> = shared_items(&source, &paths)
            .into_iter()
            .filter(|item| !item.named.is_empty() && item.named.len() < paths.len())
            .map(|item| item.about)
            .collect();
        let expected: Vec<String> = expected.iter().map(|item| (*item).to_string()).collect();
        assert_eq!(
            short, expected,
            "case {case:?}: expected the reading to report {expected:?} as short of a path, \
             got {short:?} for {source:?}"
        );
    }
}

/// A SigV4 credential scope naming this service: it is what routes a request here.
const SIGNED_FOR_AMPLIFYUIBUILDER: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/amplifyuibuilder/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The only `TokenProviders` value the model declares
/// (`smithy_query(query="shape",shape="TokenProviders")`).
const PROVIDER: &str = "figma";

/// One emulator, plus the engine the sessions it wrote are read back through.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    async fn call(&self, uri: &str, body: Value) -> (u16, Value) {
        let request = ::http::Request::builder()
            .method("POST")
            .uri(uri)
            .header("host", "amplifyuibuilder.eu-west-1.amazonaws.com")
            .header("authorization", SIGNED_FOR_AMPLIFYUIBUILDER)
            .header("content-type", "application/json")
            .body(Bytes::from(body.to_string()))
            .expect("the test request is well formed");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                panic!(
                    "{uri} answered a body that is not JSON ({error}): {:?}",
                    String::from_utf8_lossy(&bytes)
                )
            })
        };
        (status, body)
    }

    /// `POST /tokens/{provider}` with the `ExchangeCodeForTokenRequestBody` payload.
    async fn exchange(&self, code: &str, client_id: Option<&str>) -> (u16, Value) {
        let mut body = json!({"code": code, "redirectUri": "https://studio.example.com/cb"});
        if let Some(client_id) = client_id {
            body["clientId"] = json!(client_id);
        }
        self.call(&format!("/tokens/{PROVIDER}"), body).await
    }

    /// `POST /tokens/{provider}/refresh` with the `RefreshTokenRequestBody` payload.
    async fn refresh(&self, token: &str, client_id: Option<&str>) -> (u16, Value) {
        self.call(
            &format!("/tokens/{PROVIDER}/refresh"),
            match client_id {
                Some(client_id) => json!({"token": token, "clientId": client_id}),
                None => json!({"token": token}),
            },
        )
        .await
    }

    /// The session the store holds for one (provider, clientId, refresh token), if any.
    fn session(&self, key: &ProviderTokenKey) -> Option<ProviderTokenSession> {
        service_state(&*self.engine)
            .expect("the shared engine holds this service's state")
            .lock()
            .provider_token_session(key)
            .cloned()
    }
}

/// The key a request addresses, as the store names it.
fn key(token: &str, client_id: Option<&str>) -> ProviderTokenKey {
    (
        PROVIDER.to_string(),
        client_id.map(str::to_string),
        token.to_string(),
    )
}

/// The `accessToken` of an answer, or the empty string.
fn access_token(body: &Value) -> String {
    body["accessToken"].as_str().unwrap_or_default().to_string()
}

/// The wire half: the client a session RECORDS is the one the request named, on both writing
/// paths. An exchange starts a session named by the client it carried, a refresh of that
/// session under the same client replaces it and keeps that client, and the same refresh token
/// presented by ANOTHER client names a session of its own.
#[tokio::test]
async fn both_writing_paths_record_the_client_the_request_named() {
    // The rows differ along what the member generalises over: a client named, a client named
    // the empty string, and a request naming none — each with another client to tell the
    // session apart from.
    let rows: [(&str, Option<&str>, Option<&str>); 3] = [
        ("a client the exchange named", Some("amplify-studio"), None),
        ("a client named the empty string", Some(""), Some("other")),
        ("no client named at all", None, Some("amplify-studio")),
    ];

    for (case, client_id, other_client) in rows {
        let emulator = Emulator::new();
        let (status, body) = emulator.exchange("an-authorization-code", client_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: an exchange must answer HTTP 200, got {status} with {body:?}"
        );
        let refresh_token = body["refreshToken"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let named = key(&refresh_token, client_id);

        let started = emulator.session(&named).unwrap_or_else(|| {
            panic!(
                "case {case:?}: the store must hold the session the exchange started under \
                 the client it named"
            )
        });
        assert_eq!(
            started.client_id.as_deref(),
            client_id,
            "case {case:?}: the session an exchange starts records the clientId that \
             exchange carried, got {:?}",
            started.client_id
        );
        assert_eq!(
            started.access_token,
            access_token(&body),
            "case {case:?}: that session must hold the access token the caller was handed, \
             got {:?}",
            started.access_token
        );

        // The refreshing path writes the same record, under the same name.
        let (status, body) = emulator.refresh(&refresh_token, client_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a refresh of that session must answer HTTP 200, got {status} \
             with {body:?}"
        );
        let refreshed = emulator.session(&named).unwrap_or_else(|| {
            panic!("case {case:?}: the refresh must write the session it addressed")
        });
        assert_eq!(
            refreshed.client_id.as_deref(),
            client_id,
            "case {case:?}: a refresh records the clientId its own request carried, got {:?}",
            refreshed.client_id
        );
        assert_eq!(
            refreshed.access_token,
            access_token(&body),
            "case {case:?}: the refreshed session must hold the access token the caller was \
             handed, got {:?}",
            refreshed.access_token
        );

        // The client is part of the session's NAME on both paths: the same refresh token
        // presented by another client is another session, and the exchange's is untouched.
        let others_key = key(&refresh_token, other_client);
        assert!(
            emulator.session(&others_key).is_none(),
            "case {case:?}: no session may stand under {other_client:?} before that client \
             calls, got {:?}",
            emulator.session(&others_key)
        );
        let (status, body) = emulator.refresh(&refresh_token, other_client).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a refresh by another client must answer HTTP 200, got {status} \
             with {body:?}"
        );
        let others = emulator.session(&others_key).unwrap_or_else(|| {
            panic!(
                "case {case:?}: the same refresh token presented by {other_client:?} names a \
                 session of its own"
            )
        });
        assert_eq!(
            others.client_id.as_deref(),
            other_client,
            "case {case:?}: that session records the other client, got {:?}",
            others.client_id
        );
        assert_ne!(
            others.access_token,
            refreshed.access_token,
            "case {case:?}: the two sessions hold their own access tokens, got {:?} twice",
            others.access_token
        );
        assert_eq!(
            emulator.session(&named).map(|session| session.access_token),
            Some(refreshed.access_token.clone()),
            "case {case:?}: the session named by {client_id:?} must be left as it was"
        );
    }
}
