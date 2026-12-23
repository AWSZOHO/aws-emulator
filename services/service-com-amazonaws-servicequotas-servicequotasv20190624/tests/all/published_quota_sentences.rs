// SPDX-License-Identifier: CC0-1.0

//! The SENTENCE a default-quota row publishes, over the wire.
//!
//! THE RULE: the `Description` a default-quota row serves is the sentence AWS publishes under
//! THAT row's own `QuotaCode`, served letter for letter — the text's own irregularities
//! included: a word the publication doubles, a sentence it closes with no stop, a clause the
//! quota's own name never repeats, a second sentence, a measure worded as a size rather than
//! as a count — rather than a wording re-authored here from the row's name. The same sentence
//! answers the listing, the single default read and the applied read, because `QuotaCode` is
//! the only key a client resolves a quota by.
//!
//! The rows below span what the rule generalises over rather than one recorded response: ten
//! service codes; a sentence published with a closing stop beside two published without one;
//! a counted plane beside a measured size in megabytes and a burst request rate; a one-clause
//! sentence beside two-sentence texts; a text whose plane is worded exactly as the row's name
//! words it beside texts that word it otherwise (`launchess` for the launch plane, rescore
//! EXECUTION PLANS for the capacity-unit plane, CONCURRENT GENERATIVE AI requests for the
//! in-flight plane, this service's own name BEFORE the connection class for the multicloud
//! plane); a plane counted per catalog beside planes counted per account, per
//! provider per account, per project, per region and per bot locale.
//!
//! SOURCE for every expectation: the recorded `ListAWSDefaultServiceQuotas` response of each
//! service code, which states the sentence published under each code — which is where
//! `src/state/quota_rows/<code>.rs` takes each row's text from.
//! `smithy_query(query="shape", shape="ServiceQuota")` for `Description` being a served
//! member and for its `@length 0..350` bound.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`) is the one `quota_workflow.rs`
//! owns, so this suite keeps no second copy of it.

use serde_json::json;

use crate::quota_workflow::{client, default_quotas_by_code, emulator, DESCRIPTION_MAX_LENGTH};

/// One pinned sentence: the service code, the quota code it is published under, and the text.
struct PublishedSentence {
    service_code: &'static str,
    quota_code: &'static str,
    sentence: &'static str,
}

/// The sentences this suite pins.
const SENTENCES: &[PublishedSentence] = &[
    // evidently — the burst clause of a request rate, the doubled word of the launch plane,
    // and a per-project plane this issue's evidence never cited, which words the plane with
    // no `that` at all.
    PublishedSentence {
        service_code: "evidently",
        quota_code: "L-2992F357",
        sentence: "The maximum number of PostProjectEvents requests per second (RPS) that you \
                   can send in one burst in this account in the current Region.",
    },
    PublishedSentence {
        service_code: "evidently",
        quota_code: "L-63083ACB",
        sentence: "The maximum number of launchess that you can have per project.",
    },
    PublishedSentence {
        service_code: "evidently",
        quota_code: "L-E6200B63",
        sentence: "The maximum number of features you can have per project.",
    },
    PublishedSentence {
        service_code: "evidently",
        quota_code: "L-DA4D659A",
        sentence: "The maximum number of running launches that you can have per project at the \
                   same time.",
    },
    // fms — a sentence published with NO closing stop.
    PublishedSentence {
        service_code: "fms",
        quota_code: "L-74591874",
        sentence: "The maximum number of admin accounts that you can onboard under a single \
                   organization in Firewall Manager",
    },
    // glue — two sentences, the first wording the plane as the CONCURRENT generative AI
    // requests of the account rather than as the in-flight requests its name counts.
    PublishedSentence {
        service_code: "glue",
        quota_code: "L-958728D1",
        sentence: "The maximum number of concurrent generative AI completion requests allowed \
                   per account in the current Region. These requests are used for code \
                   generation and Spark troubleshooting in AWS Glue.",
    },
    // inspector — a plane counted by what the account may HOLD at any given time.
    PublishedSentence {
        service_code: "inspector",
        quota_code: "L-7A3AEC10",
        sentence: "The maximum number of assessment templates that you can have at any given \
                   time per account per region.",
    },
    // interconnect — the one row of that catalog whose sentence names the connections without
    // the service's own name before them, beside one that carries it.
    PublishedSentence {
        service_code: "interconnect",
        quota_code: "L-7B96960D",
        sentence: "The maximum number of AWS Interconnect multicloud connections allowed per \
                   provider per account.",
    },
    PublishedSentence {
        service_code: "interconnect",
        quota_code: "L-00139C4D",
        sentence: "The maximum number of active AWS Interconnect connections allowed per \
                   account.",
    },
    // kafkaconnect — a per-Region plane closed by what the caller may create, beside the
    // two-sentence text of the connect-worker plane this issue's evidence never cited.
    PublishedSentence {
        service_code: "kafkaconnect",
        quota_code: "L-F71212B3",
        sentence: "The maximum number of custom plugins per Region that you can create.",
    },
    PublishedSentence {
        service_code: "kafkaconnect",
        quota_code: "L-C78B0952",
        sentence: "The maximum number of connect workers per Region. If a connector has \
                   auto-scaling turned on, the maximum number of workers configured counts \
                   towards quota usage instead of the number of connect workers in use at a \
                   given time.",
    },
    // kendra — a measured SIZE worded as a size in MB rather than as a count, beside a count.
    PublishedSentence {
        service_code: "kendra",
        quota_code: "L-C0EA1398",
        sentence: "The maximum thesaurus file size in MB.",
    },
    PublishedSentence {
        service_code: "kendra",
        quota_code: "L-7107C1BC",
        sentence: "The maximum number of characters in query text.",
    },
    // kendra-ranking — the capacity-unit plane, whose sentence counts rescore EXECUTION PLANS.
    PublishedSentence {
        service_code: "kendra-ranking",
        quota_code: "L-B6E8F579",
        sentence: "The maximum number of rescore execution plans per account.",
    },
    PublishedSentence {
        service_code: "kendra-ranking",
        quota_code: "L-C0B580BB",
        sentence: "The maximum number of tokens in the body of a single document.",
    },
    // lakeformation — a LENGTH rather than a count, a plane counted per catalog, and the
    // LF-Tag plane, published with no closing stop.
    PublishedSentence {
        service_code: "lakeformation",
        quota_code: "L-3D55E97C",
        sentence: "The maximum length of a path that can be registered per catalog.",
    },
    PublishedSentence {
        service_code: "lakeformation",
        quota_code: "L-F165AF61",
        sentence: "The maximum number of lf tag per account",
    },
    // lex — a plane counted per locale per bot in the account's Region.
    PublishedSentence {
        service_code: "lex",
        quota_code: "L-824BBA1D",
        sentence: "The maximum number of custom slot type values and synonyms that you can have \
                   per locale per bot in this account in the current Region.",
    },
    PublishedSentence {
        service_code: "lex",
        quota_code: "L-36FA8BD2",
        sentence: "The maximum number of bots that you can create in this account in the \
                   current Region.",
    },
];

/// RULE: every one of these codes serves the sentence published under it, letter for letter,
/// through the listing, the single default read and the applied read alike.
#[tokio::test]
async fn every_row_serves_the_sentence_published_under_its_code() {
    let engine = emulator();
    let caller = client(&engine, "us-west-2");

    let mut catalogs = std::collections::BTreeMap::new();
    for row in SENTENCES {
        if !catalogs.contains_key(row.service_code) {
            let catalog = default_quotas_by_code(&caller, row.service_code).await;
            catalogs.insert(row.service_code, catalog);
        }
    }

    for row in SENTENCES {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let listed = catalogs[row.service_code]
            .get(row.quota_code)
            .unwrap_or_else(|| panic!("case {case}: the code this service publishes has no row"));
        assert_eq!(
            listed["Description"],
            json!(row.sentence),
            "case {case} in ListAWSDefaultServiceQuotas: expected the text published under this \
             code {:?}, got {:?}",
            row.sentence,
            listed["Description"]
        );
        assert!(
            row.sentence.chars().count() <= DESCRIPTION_MAX_LENGTH,
            "case {case}: a published text fits the modelled bound, got {} characters",
            row.sentence.chars().count()
        );

        for operation in ["GetAWSDefaultServiceQuota", "GetServiceQuota"] {
            let served = caller
                .ok(
                    operation,
                    json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code}),
                )
                .await["Quota"]["Description"]
                .clone();
            assert_eq!(
                served,
                json!(row.sentence),
                "case {case} in {operation}: expected the text published under this code {:?}, \
                 got {served:?}",
                row.sentence
            );
        }
    }
}

/// The pinned table spans the forms the rule generalises over, so a sentence cannot quietly
/// be re-authored into the one shape a template would produce.
#[test]
fn the_pinned_table_spans_the_published_forms() {
    let services: std::collections::BTreeSet<&str> =
        SENTENCES.iter().map(|row| row.service_code).collect();
    assert!(
        services.len() >= 10,
        "expected the ten service codes this suite reads, got {services:?}"
    );

    assert!(
        SENTENCES.iter().any(|row| row.sentence.ends_with('.'))
            && SENTENCES.iter().any(|row| !row.sentence.ends_with('.')),
        "expected a sentence published with a closing stop beside one published without"
    );
    assert!(
        SENTENCES
            .iter()
            .any(|row| row.sentence.matches(". ").count() >= 1),
        "expected a text published as more than one sentence"
    );
    assert!(
        SENTENCES
            .iter()
            .any(|row| row.sentence.starts_with("The maximum number of"))
            && SENTENCES
                .iter()
                .any(|row| !row.sentence.starts_with("The maximum number of")),
        "expected a counted plane beside a measured one"
    );

    let codes: std::collections::BTreeSet<(&str, &str)> = SENTENCES
        .iter()
        .map(|row| (row.service_code, row.quota_code))
        .collect();
    assert_eq!(
        codes.len(),
        SENTENCES.len(),
        "expected each code to be pinned once, got {} rows for {} codes",
        SENTENCES.len(),
        codes.len()
    );
}
