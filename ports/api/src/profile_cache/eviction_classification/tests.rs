use super::{
    openapi_operations::OPENAPI_OPERATIONS,
    rpc_methods::{RpcMethod, RPC_METHODS},
    Eviction,
};
use crate::{
    openapi::ApiDoc,
    rpc::openrpc::{generate_openrpc_spec, OpenRpcSpecConfig},
};

use std::collections::BTreeSet;
use utoipa::OpenApi;

const DISPATCHERS_DIR: &str =
    concat!(env!("CARGO_MANIFEST_DIR"), "/src/rpc/dispatchers");

const HTTP_VERBS: [&str; 8] = [
    "get", "put", "post", "delete", "options", "head", "patch", "trace",
];

fn rpc_methods() -> Vec<&'static RpcMethod> {
    let methods = RPC_METHODS.iter();

    #[cfg(feature = "federation")]
    let methods = methods.chain(super::rpc_methods::FEDERATION_RPC_METHODS);

    methods.collect()
}

fn documented_rpc_methods() -> BTreeSet<String> {
    let spec = generate_openrpc_spec(&OpenRpcSpecConfig::default());

    spec["methods"]
        .as_array()
        .expect("OpenRPC spec without methods")
        .iter()
        .map(|method| {
            method["name"]
                .as_str()
                .expect("OpenRPC method without a name")
                .to_string()
        })
        .collect()
}

fn documented_openapi_operations() -> BTreeSet<String> {
    let spec = serde_json::to_value(ApiDoc::openapi()).unwrap();

    spec["paths"]
        .as_object()
        .expect("OpenAPI document without paths")
        .iter()
        .flat_map(|(path, item)| {
            HTTP_VERBS.iter().filter_map(move |verb| {
                let operation = item.get(*verb)?;
                Some(
                    operation["operationId"]
                        .as_str()
                        .unwrap_or_else(|| {
                            panic!("{verb} {path} has no operationId")
                        })
                        .to_string(),
                )
            })
        })
        .collect()
}

/// The names the table misses and the names it lists that do not exist
fn compare(
    documented: &BTreeSet<String>,
    classified: &[&str],
) -> (Vec<String>, Vec<String>) {
    let classified: BTreeSet<String> =
        classified.iter().map(|name| name.to_string()).collect();

    (
        documented.difference(&classified).cloned().collect(),
        classified.difference(documented).cloned().collect(),
    )
}

fn duplicates(names: &[&str]) -> Vec<String> {
    let mut seen = BTreeSet::new();

    names
        .iter()
        .filter(|name| !seen.insert(**name))
        .map(|name| name.to_string())
        .collect()
}

#[test]
fn every_openrpc_method_is_classified() {
    let names: Vec<&str> =
        rpc_methods().iter().map(|method| method.name).collect();

    let (unclassified, stale) = compare(&documented_rpc_methods(), &names);

    assert!(
        unclassified.is_empty() && stale.is_empty(),
        "update RPC_METHODS in profile_cache/eviction_classification \
         (decide whether each method evicts the cached profile)\n\
         unclassified methods: {unclassified:#?}\n\
         listed but not in the OpenRPC document: {stale:#?}"
    );

    assert_eq!(duplicates(&names), Vec::<String>::new(), "listed twice");
}

#[test]
fn every_openapi_operation_is_classified() {
    let ids: Vec<&str> = OPENAPI_OPERATIONS.iter().map(|(id, _)| *id).collect();

    let (unclassified, stale) = compare(&documented_openapi_operations(), &ids);

    assert!(
        unclassified.is_empty() && stale.is_empty(),
        "update OPENAPI_OPERATIONS in profile_cache/eviction_classification \
         (decide whether each operation evicts the cached profile)\n\
         unclassified operations: {unclassified:#?}\n\
         listed but not in the OpenAPI document: {stale:#?}"
    );

    assert_eq!(duplicates(&ids), Vec::<String>::new(), "listed twice");
}

// ? ---------------------------------------------------------------------------
// ? Dispatcher source scan
// ? ---------------------------------------------------------------------------

/// A match arm on `method_names` constants: the constants and its body
struct Arm<'a> {
    constants: Vec<&'a str>,
    body: &'a str,
}

/// The match arms of a dispatcher source. An arm body runs from its `=>` to
/// the next arm pattern, or to the end of the source.
fn arms(source: &str) -> Vec<Arm<'_>> {
    const PREFIX: &str = "method_names::";

    // (start of the pattern, constant, end of `=>` when it closes the arm)
    let mut patterns: Vec<(usize, &str, Option<usize>)> = vec![];

    for (start, _) in source.match_indices(PREFIX) {
        let name_start = start + PREFIX.len();
        let name_end = source[name_start..]
            .find(|c: char| {
                !(c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
            })
            .map_or(source.len(), |len| name_start + len);
        let rest = source[name_end..].trim_start();

        if rest.starts_with('|') && !rest.starts_with("||") {
            patterns.push((start, &source[name_start..name_end], None));
        }

        if rest.starts_with("=>") {
            let body_start = source.len() - rest.len() + 2;
            patterns.push((
                start,
                &source[name_start..name_end],
                Some(body_start),
            ));
        }
    }

    let mut arms = vec![];
    let mut constants = vec![];

    for (index, (_, name, body_start)) in patterns.iter().enumerate() {
        constants.push(*name);

        let Some(body_start) = body_start else {
            continue;
        };

        let body_end = patterns
            .get(index + 1)
            .map_or(source.len(), |(next, _, _)| *next);

        arms.push(Arm {
            constants: std::mem::take(&mut constants),
            body: &source[*body_start..body_end],
        });
    }

    arms
}

fn dispatcher_sources() -> Vec<(String, String)> {
    let mut sources: Vec<(String, String)> = std::fs::read_dir(DISPATCHERS_DIR)
        .expect("dispatchers directory")
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "rs"))
        .map(|path| {
            let source = std::fs::read_to_string(&path).unwrap();
            let code = match source.find("#[cfg(test)]") {
                Some(tests) => source[..tests].to_string(),
                None => source,
            };
            (
                path.file_name().unwrap().to_string_lossy().into_owned(),
                code,
            )
        })
        .collect();

    sources.sort();
    sources
}

/// A source scan, not a proof: an `Evicts` method's dispatcher arm must
/// mention `AffectedProfiles`, a `DoesNotEvict` arm must not
#[test]
fn rpc_dispatchers_match_the_classification() {
    let sources = dispatcher_sources();
    let mut mismatches = vec![];

    for method in rpc_methods() {
        let bodies: Vec<(&str, &str)> = sources
            .iter()
            .flat_map(|(file, source)| {
                arms(source)
                    .into_iter()
                    .filter(|arm| arm.constants.contains(&method.constant))
                    .map(move |arm| (file.as_str(), arm.body))
            })
            .collect();

        let evicts = method.eviction == Eviction::Evicts;

        if evicts && bodies.is_empty() {
            mismatches.push(format!(
                "{} ({}): Evicts, but no dispatcher arm found",
                method.name, method.constant
            ));
        }

        for (file, body) in bodies {
            if body.contains("AffectedProfiles") != evicts {
                mismatches.push(format!(
                    "{} ({}) in {file}: classified {:?}",
                    method.name, method.constant, method.eviction
                ));
            }
        }
    }

    assert!(
        mismatches.is_empty(),
        "source scan of src/rpc/dispatchers: an Evicts method's arm must \
         use AffectedProfiles and a DoesNotEvict arm must not; fix the \
         handler or its entry in profile_cache/eviction_classification:\n\
         {mismatches:#?}"
    );
}

#[test]
fn arms_split_at_each_pattern_and_share_or_patterns() {
    let source = "match m {
        method_names::A => { one(); }
        method_names::B
        | method_names::C => { AffectedProfiles::of(); }
        _ => if x == method_names::D { two() },
    }";

    let arms = arms(source);

    assert_eq!(arms.len(), 2);
    assert_eq!(arms[0].constants, vec!["A"]);
    assert!(arms[0].body.contains("one()"));
    assert!(!arms[0].body.contains("AffectedProfiles"));
    assert_eq!(arms[1].constants, vec!["B", "C"]);
    assert!(arms[1].body.contains("AffectedProfiles"));
}
