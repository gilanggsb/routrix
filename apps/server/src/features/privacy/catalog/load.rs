// The vendored betterleaks.toml is an unmodified upstream copy (commit 774597e9).
// Its allowlist holds example-looking keys (AIzaSy...); they are upstream test data.

//! TOML parsing for the Betterleaks catalog. Bad entries are reported, never fatal.

use serde::Deserialize;

use super::{Catalog, CatalogRule};

#[derive(Deserialize)]
struct RawCatalog {
    filter: Option<String>,
    #[serde(default)]
    rules: Vec<toml::Value>,
}

#[derive(Deserialize)]
struct RawRule {
    id: String,
    #[serde(default)]
    regex: String,
    #[serde(default)]
    keywords: Vec<String>,
    #[serde(rename = "valueGroup", default)]
    value_group: usize,
    filter: Option<String>,
    #[serde(default)]
    components: Vec<toml::Value>,
    #[serde(rename = "skipReport", default)]
    skip_report: bool,
}

impl From<RawRule> for CatalogRule {
    fn from(raw: RawRule) -> Self {
        CatalogRule {
            id: raw.id,
            keywords: raw.keywords.into_iter().map(|k| k.to_lowercase()).collect(),
            regex_src: raw.regex,
            value_group: raw.value_group,
            filter_src: raw.filter,
            has_components: !raw.components.is_empty(),
            skip_report: raw.skip_report,
        }
    }
}

/// Parse the catalog text. A malformed rule is listed in `parse_errors` by id.
pub(super) fn parse(text: &str) -> Catalog {
    let raw: RawCatalog = match toml::from_str(text) {
        Ok(raw) => raw,
        Err(e) => {
            return Catalog {
                parse_errors: vec![format!("<catalog>: {e}")],
                ..Catalog::default()
            };
        }
    };
    let mut catalog = Catalog {
        global_filter_src: raw.filter,
        ..Catalog::default()
    };
    for (index, value) in raw.rules.into_iter().enumerate() {
        let label = rule_label(&value, index);
        match value.try_into::<RawRule>() {
            Ok(rule) => catalog.rules.push(rule.into()),
            Err(e) => catalog.parse_errors.push(format!("{label}: {e}")),
        }
    }
    catalog
}

fn rule_label(value: &toml::Value, index: usize) -> String {
    value
        .get("id")
        .and_then(toml::Value::as_str)
        .map_or_else(|| format!("<rule #{index}>"), str::to_string)
}
