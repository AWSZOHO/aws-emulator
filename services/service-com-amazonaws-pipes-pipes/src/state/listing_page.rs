// SPDX-License-Identifier: CC0-1.0

//! The continuation token `ListPipes` hands out, and what it is bound to.
//!
//! A page token names a position in ONE walk, and a walk is the listing's filter arguments
//! together with the order the records are enumerated in: resuming under other arguments
//! would report a position taken in a different query. So the arguments the page was taken
//! under travel INSIDE the token beside the position, and a token replayed under others is
//! refused rather than honoured — a paginating client that changes its filters mid-walk is
//! told to start the walk again instead of being handed rows from the wrong query.
//!
//! The token stays opaque to its caller: it is the hex rendering of the document below, so
//! a caller passes back what it was handed rather than building one.

use serde_json::{Map, Value};

/// The member of the token document that carries the position: the name of the last pipe the
/// page reported, which the next page resumes immediately after.
const POSITION_MEMBER: &str = "After";

/// The member that carries the arguments the page was taken under.
const ARGUMENTS_MEMBER: &str = "Arguments";

/// The filter arguments one `ListPipes` walk is made under — every request member that
/// narrows WHICH pipes a walk enumerates, as the model names them.
///
/// `Limit` is deliberately absent: it bounds how many of the walk's pipes one page reports
/// and narrows the walk itself not at all, so a client is free to ask for a shorter or a
/// longer page while resuming the same walk.
#[derive(Debug, Clone, Copy, Default)]
pub struct ListingArguments<'a> {
    pub name_prefix: Option<&'a str>,
    pub desired_state: Option<&'a str>,
    pub current_state: Option<&'a str>,
    pub source_prefix: Option<&'a str>,
    pub target_prefix: Option<&'a str>,
}

impl ListingArguments<'_> {
    /// These arguments as the token document carries them: one member per filter the
    /// request NAMED, keyed as the model names the member. A filter the request did not
    /// name contributes no member, so dropping a filter and adding one are both a change.
    fn document(&self) -> Map<String, Value> {
        let named = [
            ("NamePrefix", self.name_prefix),
            ("DesiredState", self.desired_state),
            ("CurrentState", self.current_state),
            ("SourcePrefix", self.source_prefix),
            ("TargetPrefix", self.target_prefix),
        ];
        named
            .into_iter()
            .filter_map(|(member, value)| {
                value.map(|value| (member.to_string(), Value::String(value.to_string())))
            })
            .collect()
    }
}

/// What a `NextToken` a request carried turns out to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenReading {
    /// A value this service cannot interpret at all: not a token it ever issued.
    Unreadable,
    /// A token this service issued, for a walk made under OTHER filter arguments.
    AnotherWalk,
    /// A token for this walk: the name the next page resumes immediately after.
    ResumeAfter(String),
}

/// The `NextToken` that resumes the walk `arguments` describes immediately after
/// `last_returned_name`.
pub fn mint(last_returned_name: &str, arguments: &ListingArguments<'_>) -> String {
    let mut document = Map::new();
    document.insert(
        POSITION_MEMBER.to_string(),
        Value::String(last_returned_name.to_string()),
    );
    document.insert(
        ARGUMENTS_MEMBER.to_string(),
        Value::Object(arguments.document()),
    );
    ::hex::encode(Value::Object(document).to_string().as_bytes())
}

/// What `token` is, read against the `arguments` of the request that replayed it.
pub fn read(token: &str, arguments: &ListingArguments<'_>) -> TokenReading {
    let Ok(bytes) = ::hex::decode(token) else {
        return TokenReading::Unreadable;
    };
    let Ok(text) = String::from_utf8(bytes) else {
        return TokenReading::Unreadable;
    };
    let Ok(Value::Object(document)) = ::serde_json::from_str::<Value>(&text) else {
        return TokenReading::Unreadable;
    };
    let (Some(Value::String(after)), Some(Value::Object(minted))) = (
        document.get(POSITION_MEMBER),
        document.get(ARGUMENTS_MEMBER),
    ) else {
        return TokenReading::Unreadable;
    };
    if *minted != arguments.document() {
        return TokenReading::AnotherWalk;
    }
    TokenReading::ResumeAfter(after.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The arguments of a walk narrowed by `name_prefix` alone.
    fn by_name(name_prefix: Option<&str>) -> ListingArguments<'_> {
        ListingArguments {
            name_prefix,
            ..Default::default()
        }
    }

    /// RULE: a token resumes the walk it was minted for, and only that one — a replay under
    /// any other set of filter arguments is read as another walk.
    ///
    /// The rows differ along how the replayed arguments differ from the minted ones: one
    /// filter's value changed, that filter dropped, a filter added, and every filter the
    /// same.
    #[test]
    fn a_token_resumes_only_the_walk_it_was_minted_for() {
        let minted_under = ListingArguments {
            name_prefix: Some("orders"),
            ..Default::default()
        };
        let token = mint("orders-2", &minted_under);

        // (case, the arguments the replay carries, what the token reads as)
        let rows: Vec<(&str, ListingArguments<'_>, TokenReading)> = vec![
            (
                "the same arguments",
                minted_under,
                TokenReading::ResumeAfter("orders-2".to_string()),
            ),
            (
                "another name prefix",
                by_name(Some("other")),
                TokenReading::AnotherWalk,
            ),
            (
                "the name prefix dropped",
                by_name(None),
                TokenReading::AnotherWalk,
            ),
            (
                "a state filter added",
                ListingArguments {
                    name_prefix: Some("orders"),
                    desired_state: Some("RUNNING"),
                    ..Default::default()
                },
                TokenReading::AnotherWalk,
            ),
            (
                "every filter named at once",
                ListingArguments {
                    name_prefix: Some("orders"),
                    desired_state: Some("RUNNING"),
                    current_state: Some("RUNNING"),
                    source_prefix: Some("arn:aws:sqs"),
                    target_prefix: Some("arn:aws:lambda"),
                },
                TokenReading::AnotherWalk,
            ),
        ];

        for (case, replayed, expected) in rows {
            let reading = read(&token, &replayed);
            assert_eq!(
                reading, expected,
                "case {case:?}: expected {expected:?}, got {reading:?}"
            );
        }
    }

    /// RULE: a value this service never issued is unreadable, whatever shape it has — so it
    /// is answered as the parameter it could not interpret rather than as a walk mismatch.
    ///
    /// The rows differ along WHY the value cannot be read: not the encoding at all, an odd
    /// number of encoding digits, an encoding of bytes that are not text, an encoding of
    /// text that is not the document, and a minted token with a digit dropped or appended.
    #[test]
    fn a_value_this_service_never_issued_is_unreadable() {
        let issued = mint("orders-2", &by_name(Some("orders")));

        // (case, the value the row replays)
        let rows: Vec<(&str, String)> = vec![
            ("plain text", "page-two".to_string()),
            ("one encoding digit", "a".to_string()),
            ("an odd number of digits", "a1b".to_string()),
            ("bytes that are not text", "fffe".to_string()),
            ("text that is not the document", ::hex::encode("orders-2")),
            (
                "a document with no position",
                ::hex::encode(r#"{"Arguments":{}}"#),
            ),
            (
                "an issued token with its last digit dropped",
                issued[..issued.len() - 1].to_string(),
            ),
            ("an issued token with a digit appended", format!("{issued}f")),
        ];

        for (case, value) in rows {
            let reading = read(&value, &by_name(Some("orders")));
            assert_eq!(
                reading,
                TokenReading::Unreadable,
                "case {case:?}: expected an unreadable token, got {reading:?}"
            );
        }
    }

    /// RULE: the position round-trips through the token whatever name it holds, so a walk
    /// resumes exactly after the pipe the page before it ended on.
    #[test]
    fn the_position_round_trips_through_the_token() {
        // The characters `PipeName` admits (`^[\.\-_A-Za-z0-9]+$`), at the published length
        // bounds of that member (1..=64).
        let names = [
            "a".to_string(),
            "Z9".to_string(),
            "pipe.name-with_every.allowed-char_09".to_string(),
            "n".repeat(64),
        ];
        let arguments = by_name(None);
        for name in names {
            let reading = read(&mint(&name, &arguments), &arguments);
            assert_eq!(
                reading,
                TokenReading::ResumeAfter(name.clone()),
                "case {name:?}: the token must resume after the name it was minted for, \
                 got {reading:?}"
            );
        }
    }
}
