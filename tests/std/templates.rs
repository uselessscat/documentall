//! Each test reads the matching FR and AC in docs/requirements/stdlib.
//! The fenced TOML in the AC describes the expected embedded schema.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::OnceLock;

use documentall::model::{Node, Value as DocumentValue};
use documentall::profile::{
    build_profile_from_sources, load_stdlib_definitions, parse_config, Profile, RawTypeDef,
    TypeDef, STD_NAMESPACE,
};
use documentall::syntax::parse_str;
use serde::Serialize;
use serde_json::{json, Map, Value};

const TEMPLATE_REQUIREMENTS: &str = "requirements/stdlib";

struct StandardLibrary {
    profile: Profile,
    declarations: Vec<RawTypeDef>,
}

fn standard_library(requirements: &Path) -> &'static StandardLibrary {
    static LIBRARY: OnceLock<StandardLibrary> = OnceLock::new();
    LIBRARY.get_or_init(|| {
        let config = parse_config("documentall.toml", "name = \"standard-templates\"\n").unwrap();
        let profile = build_profile_from_sources(config, &[], true).unwrap();
        let namespace = format!("{STD_NAMESPACE}::");
        let embedded: BTreeSet<_> = profile
            .types
            .keys()
            .filter_map(|name| name.strip_prefix(&namespace).map(str::to_owned))
            .collect();
        let documented: BTreeSet<_> = fs::read_dir(requirements)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| {
                path.extension()
                    .is_some_and(|extension| extension == "dall")
            })
            .map(|path| path.file_stem().unwrap().to_str().unwrap().to_owned())
            .collect();
        assert_eq!(documented, embedded, "every embedded template needs one FR");
        let declarations = load_stdlib_definitions().unwrap();
        StandardLibrary {
            profile,
            declarations,
        }
    })
}

fn statement(node: &Node) -> &str {
    node.fields
        .iter()
        .find_map(|field| match &field.value {
            DocumentValue::Prose { value } if field.key == "statement" => Some(value.as_str()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("{} needs a statement", node.id))
}

fn schema_attributes(value: &impl Serialize, ignored: &[&str]) -> Value {
    let Value::Object(mut attributes) = serde_json::to_value(value).unwrap() else {
        panic!("schema attributes must be an object");
    };
    attributes.retain(|name, value| {
        !ignored.contains(&name.as_str())
            && value != &Value::Bool(false)
            && !value.as_array().is_some_and(Vec::is_empty)
    });
    Value::Object(attributes)
}

fn template_structure(template: &TypeDef) -> Value {
    let fields: Map<_, _> = template
        .fields
        .iter()
        .map(|(name, field)| (name.clone(), schema_attributes(field, &["origin", "position"])))
        .collect();
    let mut structure = json!({ "fields": fields });
    if !template.children.is_empty() {
        structure["children"] = json!(template.children);
    }
    if !template.checks.is_empty() {
        let checks: Map<_, _> = template
            .checks
            .iter()
            .map(|(name, check)| {
                (
                    name.clone(),
                    schema_attributes(check, &["origin", "kind", "message"]),
                )
            })
            .collect();
        structure["checks"] = Value::Object(checks);
    }
    structure
}

fn verify_template(name: &str) {
    let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs");
    // The published crate includes test code but omits the documentation.
    if !docs.is_dir() {
        return;
    }

    let requirements = docs.join(TEMPLATE_REQUIREMENTS);
    let path = requirements.join(format!("{name}.dall"));
    let path_name = path.to_str().unwrap();
    let source = fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path_name}: {error}"));
    let requirement = parse_str(path_name, &source).unwrap();
    let id = format!("std-{name}");
    assert_eq!(
        requirement.kind, "selfdoc::requirements::requirement",
        "{path_name}"
    );
    assert_eq!(requirement.id, id, "{path_name}");
    let [criterion] = requirement.children.as_slice() else {
        panic!("{path_name} must contain exactly one acceptance criterion");
    };
    assert_eq!(criterion.kind, "selfdoc::requirements::ac", "{path_name}");
    assert_eq!(criterion.id, format!("{id}-structure"), "{path_name}");
    let test_link = format!("{}::{name}", file!());
    let links: Vec<_> = criterion
        .fields
        .iter()
        .filter(|field| field.key == "_test")
        .map(|field| field.value.as_display())
        .collect();
    assert_eq!(links, [test_link], "{path_name} must link its own test");

    let (_, examples) = statement(criterion)
        .split_once("\n```toml\n")
        .expect("acceptance criterion needs a fenced TOML structure");
    let (example, _) = examples.split_once("\n```\n").expect("unclosed TOML fence");
    let expected = toml::from_str::<toml::Table>(example)
        .unwrap_or_else(|error| panic!("{path_name}: {error}"));
    let library = standard_library(&requirements);
    let canonical = format!("{STD_NAMESPACE}::{name}");
    let actual = template_structure(&library.profile.types[&canonical]);
    assert_eq!(
        actual,
        serde_json::to_value(expected).unwrap(),
        "{canonical} differs from {path_name} ({})",
        criterion.id
    );

    let declaration = library
        .declarations
        .iter()
        .find(|declaration| declaration.name == canonical)
        .unwrap();
    let requirement_statement = statement(&requirement);
    let group = declaration.file.strip_prefix("_std::").unwrap();
    let declaration_path = format!("`src/domain/stdlib/{group}.dall`");
    assert!(
        requirement_statement.contains(&declaration_path),
        "{path_name} must point to {declaration_path}"
    );
    let cited_sources: BTreeSet<_> = requirement_statement
        .split("](")
        .skip(1)
        .filter_map(|link| link.split_once(')').map(|(url, _)| url))
        .filter(|url| url.starts_with("https://"))
        .collect();
    let declared_sources: BTreeSet<_> = declaration.sources.iter().map(String::as_str).collect();
    assert!(
        !cited_sources.is_empty(),
        "{path_name} needs a published source"
    );
    assert_eq!(
        declared_sources, cited_sources,
        "{canonical} must declare the same sources as {path_name}"
    );
}

#[test]
fn ac() {
    verify_template("ac");
}

#[test]
fn activity() {
    verify_template("activity");
}

#[test]
fn actor() {
    verify_template("actor");
}

#[test]
fn adr() {
    verify_template("adr");
}

#[test]
fn association() {
    verify_template("association");
}

#[test]
fn boundary() {
    verify_template("boundary");
}

#[test]
fn class() {
    verify_template("class");
}

#[test]
fn component() {
    verify_template("component");
}

#[test]
fn contract() {
    verify_template("contract");
}

#[test]
fn decision() {
    verify_template("decision");
}

#[test]
fn dependency() {
    verify_template("dependency");
}

#[test]
fn diagram() {
    verify_template("diagram");
}

#[test]
fn entity() {
    verify_template("entity");
}

#[test]
fn event_contract() {
    verify_template("event_contract");
}

#[test]
fn evidence() {
    verify_template("evidence");
}

#[test]
fn flow() {
    verify_template("flow");
}

#[test]
fn fr() {
    verify_template("fr");
}

#[test]
fn generalization() {
    verify_template("generalization");
}

#[test]
fn include() {
    verify_template("include");
}

#[test]
fn interface() {
    verify_template("interface");
}

#[test]
fn kpi() {
    verify_template("kpi");
}

#[test]
fn legal() {
    verify_template("legal");
}

#[test]
fn lifeline() {
    verify_template("lifeline");
}

#[test]
fn message() {
    verify_template("message");
}

#[test]
fn nfr() {
    verify_template("nfr");
}

#[test]
fn obligation() {
    verify_template("obligation");
}

#[test]
fn process() {
    verify_template("process");
}

#[test]
fn realization() {
    verify_template("realization");
}

#[test]
fn risk() {
    verify_template("risk");
}

#[test]
fn rule() {
    verify_template("rule");
}

#[test]
fn runbook() {
    verify_template("runbook");
}

#[test]
fn scenario() {
    verify_template("scenario");
}

#[test]
fn source() {
    verify_template("source");
}

#[test]
fn state() {
    verify_template("state");
}

#[test]
fn term() {
    verify_template("term");
}

#[test]
fn testcase() {
    verify_template("testcase");
}

#[test]
fn transition() {
    verify_template("transition");
}

#[test]
fn usecase() {
    verify_template("usecase");
}
