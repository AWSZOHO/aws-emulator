// SPDX-License-Identifier: CC0-1.0

//! The PUBLISHED FACTS this mirror is decided from: the repositories the Docker Official
//! Images catalogue lists, and the releases and declared program of the few of them this
//! emulator holds an entry for.
//!
//! Nothing here is computed from a request and no tag is invented: each list is the gallery's
//! own listing of that repository. What is DECIDED from them is the parent module's
//! ([`super`]), which is also where the shape of an entry is stated
//! ([`super::PublishedRepository`]).
//!
//! ## Why a variant tag stands beside every other name a release is published under
//!
//! A Docker Official Image publishes ONE release under several names at once — the full
//! version, each version family that release leads, and the moving channel it is on — and it
//! publishes a BUILD VARIANT of that release (an Alpine-based build, a libc flavour, a build
//! carrying an extra interpreter) under that same set of names with the variant's suffix on
//! each of them, the suffix ALONE standing for the variant of the `latest` channel. That is how
//! each of these repositories' own tag listing is grouped: one line per release and variant,
//! naming the full version, the families it leads and the channel together.
//!
//! So a list carrying a family tag without that family's variants answers with NO IMAGE for a
//! reference the gallery serves — and a client whose deployment names the variant of a family
//! (the ordinary way a release is pinned without pinning its minor) has its container fail to
//! pull an image that exists.

use super::*;

/// The tags the gallery's mirror of the BusyBox official image publishes.
///
/// The image's own release tags (its `1.x` versions, each also reachable under the version
/// family it leads), the moving `latest`/`stable`/`unstable` channels, and the libc variants
/// that image documents (`glibc`, `musl`, `uclibc`) — each of them alone, which is the variant
/// of the `latest` channel, and on EVERY other name a release is published under (see this
/// module's own docs).
pub(super) const BUSYBOX_TAGS: &[&str] = &[
    "latest",
    "stable",
    "unstable",
    "1",
    "1.36",
    "1.36.1",
    "1.37",
    "1.37.0",
    "glibc",
    "musl",
    "uclibc",
    "stable-glibc",
    "stable-musl",
    "stable-uclibc",
    "unstable-glibc",
    "unstable-musl",
    "unstable-uclibc",
    "1-glibc",
    "1-musl",
    "1-uclibc",
    "1.36-glibc",
    "1.36-musl",
    "1.36-uclibc",
    "1.36.1-glibc",
    "1.36.1-musl",
    "1.36.1-uclibc",
    "1.37-glibc",
    "1.37-musl",
    "1.37-uclibc",
    "1.37.0-glibc",
    "1.37.0-musl",
    "1.37.0-uclibc",
];

/// The tags the gallery's mirror of the nginx official image publishes: its `1.x` release
/// families, the two branches that image names (`mainline`, `stable`), the Alpine-based
/// variants of each and the `perl` build, plus `latest`.
///
/// SOURCE: that repository's own published tag list, which carries one family tag per RELEASE
/// BRANCH of the server — and the server's branches advance. nginx's own release scheme names
/// two of them at a time ("there are two versions of nginx: mainline and stable", the project's
/// download page): a stable branch under an EVEN minor, cut from the mainline that preceded it,
/// and the mainline branch that carries on under the next ODD minor. So the families below run
/// from the oldest branch the mirror still carries up to the current pair, and a release of a
/// branch cut after this list was written is published too — a family left out here is a release
/// of the image that the gallery serves and this emulator would answer for with no image.
///
/// The build VARIANTS that image documents (`alpine`, `alpine-slim`, `perl`) are published on
/// every one of those names as well as alone (see this module's own docs), the bare variant
/// being the variant of the `latest` channel.
pub(super) const NGINX_TAGS: &[&str] = &[
    "latest",
    "mainline",
    "stable",
    "alpine",
    "alpine-slim",
    "perl",
    "mainline-alpine",
    "mainline-alpine-slim",
    "mainline-perl",
    "stable-alpine",
    "stable-alpine-slim",
    "stable-perl",
    "1",
    "1-alpine",
    "1-alpine-slim",
    "1-perl",
    "1.26",
    "1.26-alpine",
    "1.26-alpine-slim",
    "1.26-perl",
    "1.27",
    "1.27-alpine",
    "1.27-alpine-slim",
    "1.27-perl",
    "1.28",
    "1.28-alpine",
    "1.28-alpine-slim",
    "1.28-perl",
    "1.29",
    "1.29-alpine",
    "1.29-alpine-slim",
    "1.29-perl",
    "1.30",
    "1.30-alpine",
    "1.30-alpine-slim",
    "1.30-perl",
    "1.31",
    "1.31-alpine",
    "1.31-alpine-slim",
    "1.31-perl",
];

/// The tags the gallery's mirror of the Apache HTTP Server official image publishes: its `2`
/// and `2.4` release families, the Alpine-based variant that image documents — alone, which is
/// the variant of the `latest` channel, and on each of those families (see this module's own
/// docs) — and `latest`.
pub(super) const HTTPD_TAGS: &[&str] =
    &["latest", "alpine", "2", "2-alpine", "2.4", "2.4-alpine"];

/// The tags the gallery's listing of the Amazon Linux image publishes: the two major releases
/// the distribution still ships container images of (`2023` and `2`), the moving `latest`
/// channel, and the MINIMAL build each of them is published as — alone, which is the minimal
/// build of the `latest` channel, and on each of those majors (see this module's own docs).
///
/// SOURCE: that repository's own published tag listing (`gallery.ecr.aws/amazonlinux/amazonlinux`,
/// the listing `DescribeImageTags` reads for a repository of a gallery registry). Its DATED
/// builds — one per build of a major, named after the build's own date — are published beside
/// these, and no held list can enumerate them, exactly as a point release of a mirrored server
/// image cannot be ([`NGINX_TAGS`]).
pub(super) const AMAZON_LINUX_TAGS: &[&str] = &[
    "latest",
    "minimal",
    "2023",
    "2023-minimal",
    "2",
    "2-minimal",
];

/// The repositories of the gallery whose RELEASES and declared program this emulator holds —
/// the entries that refine what a registry of the gallery already decides (see the module
/// docs), so a tag one of them publishes no release under names no image.
///
/// Most are Docker Official Images, published in the gallery under the `docker` alias with the
/// `library/` path those images carry; one is the distribution image AWS itself publishes under
/// its own alias ([`AMAZON_LINUX_REGISTRY_ALIAS`]), whose releases that listing publishes just
/// as the mirror publishes a Docker Official Image's. Every one is an image whose own PROGRAM a
/// container of this emulator performs: the multi-call binary a small image's command invokes
/// its applets through, the two web servers an image ships
/// (`::service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::container_servers`
/// holds that reading, which is also where the repositories each server's image is published
/// under are listed), and the login shell a distribution image drops into. An entry is what
/// states that program, and holding one costs the repository the general answer: its tag list
/// then decides every reference into it, so an entry belongs only to a repository whose
/// published tags are known — every other repository the gallery lists is served without one.
pub const PUBLISHED_REPOSITORIES: &[PublishedRepository] = &[
    PublishedRepository {
        registry_alias: DOCKER_OFFICIAL_IMAGES_ALIAS,
        repository_name: "library/busybox",
        image_tags: BUSYBOX_TAGS,
        // The BusyBox official image's own default command is the SHELL that multi-call
        // binary provides, which is what a container of it runs when its client names no
        // program: the image's documented command, and the one a `docker run` of it drops
        // into.
        image_program: &["sh"],
    },
    PublishedRepository {
        registry_alias: DOCKER_OFFICIAL_IMAGES_ALIAS,
        repository_name: "library/nginx",
        image_tags: NGINX_TAGS,
        // The command the nginx official image documents for its own container: the server in
        // the foreground, which is how that image runs it.
        image_program: &["nginx", "-g", "daemon off;"],
    },
    PublishedRepository {
        registry_alias: DOCKER_OFFICIAL_IMAGES_ALIAS,
        repository_name: "library/httpd",
        image_tags: HTTPD_TAGS,
        // The Apache HTTP Server official image's own command, which its documentation names
        // as the foreground wrapper the image ships.
        image_program: &["httpd-foreground"],
    },
    PublishedRepository {
        registry_alias: AMAZON_LINUX_REGISTRY_ALIAS,
        repository_name: AMAZON_LINUX_REPOSITORY,
        image_tags: AMAZON_LINUX_TAGS,
        // The Amazon Linux container image's own default command, which its documentation
        // names as the login shell the image drops into.
        image_program: &["/bin/bash"],
    },
];

/// The alias the gallery publishes the Amazon Linux container image's registry under, which is
/// the publishing account's own alias in it.
pub(super) const AMAZON_LINUX_REGISTRY_ALIAS: &str = "amazonlinux";

/// The repository that registry publishes the distribution's container image as, which a
/// reference spells after the alias (`<host>/amazonlinux/amazonlinux:<tag>`).
pub(super) const AMAZON_LINUX_REPOSITORY: &str = "amazonlinux";

/// The alias the gallery publishes its mirror of the Docker Official Images under, which is
/// the registry every entry above belongs to.
pub(super) const DOCKER_OFFICIAL_IMAGES_ALIAS: &str = "docker";

/// The namespace a Docker Official Image's own repository carries on the registry the gallery
/// mirrors it from: "Docker Official Images" live under `library`, which is why the gallery
/// spells each of them `library/<name>` under its [`DOCKER_OFFICIAL_IMAGES_ALIAS`] and why a
/// reference that names the bare `<name>` addresses the same repository.
pub(super) const OFFICIAL_IMAGES_NAMESPACE: &str = "library";

/// The names the Docker Official Images catalogue publishes a repository under, which is the
/// repository list of the namespace the gallery's [`DOCKER_OFFICIAL_IMAGES_ALIAS`] mirrors
/// ([`OFFICIAL_IMAGES_NAMESPACE`]).
///
/// SOURCE: that namespace's own published catalogue — the `library/` image definitions of the
/// Docker Official Images, which is the list the gallery's mirror of them carries and the list
/// a container runtime resolves a bare reference against. The entries this emulator holds an
/// IMAGE of are a few of these ([`PUBLISHED_REPOSITORIES`]); the rest are repositories that
/// exist and whose releases are not held here, which is why a reference into one of them is
/// left undecided rather than answered.
///
/// ABSENCE from this list is the only thing decided from it, so a name too many only leaves a
/// reference undecided, exactly as before.
pub(super) const OFFICIAL_IMAGE_NAMES: &[&str] = &[
    "adminer",
    "aerospike",
    "almalinux",
    "alpine",
    "alt",
    "amazoncorretto",
    "amazonlinux",
    "api-firewall",
    "arangodb",
    "archlinux",
    "backdrop",
    "bash",
    "bonita",
    "buildpack-deps",
    "busybox",
    "caddy",
    "cassandra",
    "chronograf",
    "cirros",
    "clearlinux",
    "clefos",
    "clickhouse",
    "clojure",
    "composer",
    "convertigo",
    "couchbase",
    "couchdb",
    "crate",
    "dart",
    "debian",
    "docker",
    "drupal",
    "eclipse-mosquitto",
    "eclipse-temurin",
    "eggdrop",
    "elasticsearch",
    "elixir",
    "emqx",
    "erlang",
    "fedora",
    "flink",
    "fluentd",
    "friendica",
    "gazebo",
    "gcc",
    "geonetwork",
    "ghost",
    "golang",
    "gradle",
    "groovy",
    "haproxy",
    "haskell",
    "haxe",
    "hello-world",
    "hitch",
    "httpd",
    "hylang",
    "ibm-semeru-runtimes",
    "ibmjava",
    "influxdb",
    "irssi",
    "jetty",
    "joomla",
    "jruby",
    "julia",
    "kapacitor",
    "kibana",
    "kong",
    "krakend",
    "lightstreamer",
    "logstash",
    "mageia",
    "mariadb",
    "matomo",
    "maven",
    "mediawiki",
    "memcached",
    "mongo",
    "mongo-express",
    "monica",
    "mono",
    "mysql",
    "nats",
    "neo4j",
    "neurodebian",
    "nextcloud",
    "nginx",
    "node",
    "notary",
    "odoo",
    "open-liberty",
    "openjdk",
    "oraclelinux",
    "orientdb",
    "percona",
    "perl",
    "photon",
    "php",
    "phpmyadmin",
    "plone",
    "postfixadmin",
    "postgres",
    "pypy",
    "python",
    "r-base",
    "rabbitmq",
    "rakudo-star",
    "redis",
    "redmine",
    "registry",
    "rethinkdb",
    "rocket.chat",
    "rockylinux",
    "ros",
    "ruby",
    "rust",
    "sapmachine",
    "satosa",
    "scratch",
    "silverpeas",
    "solr",
    "sonarqube",
    "spark",
    "spiped",
    "storm",
    "swift",
    "swipl",
    "teamspeak",
    "telegraf",
    "tomcat",
    "tomee",
    "traefik",
    "ubuntu",
    "unit",
    "varnish",
    "websphere-liberty",
    "wordpress",
    "xwiki",
    "yourls",
    "znc",
    "zookeeper",
];
