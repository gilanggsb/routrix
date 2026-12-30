//! One typed pass over the models.dev catalog.
//!
//! The 7 MB body used to be parsed twice into a full `serde_json::Value` tree.
//! Here a single `from_slice` keeps only the fields we use (price and context
//! window per model) and skips the rest without building values. Entries of an
//! unexpected shape are ignored instead of failing the whole sync.

use std::{borrow::Cow, collections::BTreeMap, fmt, marker::PhantomData};

use serde::{
    Deserialize, Deserializer,
    de::{self, IgnoredAny, MapAccess, SeqAccess, Visitor},
};

use crate::shared::db_core::PricingRate;

use super::{context_windows::bare_name, pricing_catalog::strip_vendor_prefix};

pub(crate) struct ParsedCatalog {
    pub rates: BTreeMap<String, PricingRate>,
    pub context_windows: BTreeMap<String, u64>,
}

/// Parses a `models.dev/api.json` payload into the slim rates map and the
/// context-window map. A non-object root returns an error.
pub(crate) fn parse_catalog(raw: &[u8]) -> Result<ParsedCatalog, String> {
    let Lax(Root(root)) =
        serde_json::from_slice(raw).map_err(|_| "catalog response is not valid JSON".to_owned())?;
    let providers = root.ok_or_else(|| "catalog root must be a JSON object".to_owned())?;
    Ok(ParsedCatalog {
        rates: build_rates(&providers),
        context_windows: build_context_windows(&providers),
    })
}

fn build_rates(providers: &Providers) -> BTreeMap<String, PricingRate> {
    let mut rates = BTreeMap::new();
    for (provider_id, provider) in providers {
        let prov_lower = provider_id.0.trim().to_ascii_lowercase();
        if prov_lower.is_empty() {
            continue;
        }
        for (model_id, model) in &provider.models {
            let Some(rate) = model.rate else { continue };
            let model_lower = model_id.0.trim().to_ascii_lowercase();
            if model_lower.is_empty() {
                continue;
            }
            rates.insert(format!("{prov_lower}/{model_lower}"), rate);
            let base_lower = strip_vendor_prefix(&model_lower).to_owned();
            if !base_lower.is_empty() {
                rates.entry(base_lower).or_insert(rate);
            }
        }
    }
    rates
}

/// Maps a bare model name to its context window. Resellers sometimes list a
/// smaller cap for the same model, so the most common value wins.
fn build_context_windows(providers: &Providers) -> BTreeMap<String, u64> {
    let mut votes: BTreeMap<String, BTreeMap<u64, usize>> = BTreeMap::new();
    for provider in providers.values() {
        for (id, model) in &provider.models {
            let name = bare_name(&id.0);
            if let Some(window) = model
                .window
                .filter(|&tokens| tokens > 0 && !name.is_empty())
            {
                *votes.entry(name).or_default().entry(window).or_default() += 1;
            }
        }
    }
    votes
        .into_iter()
        .filter_map(|(name, sizes)| {
            let (window, _) = sizes.into_iter().max_by_key(|&(_, count)| count)?;
            Some((name, window))
        })
        .collect()
}

type Providers<'a> = BTreeMap<Key<'a>, Provider<'a>>;

/// Map key that borrows from the input when it has no escapes.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Key<'a>(Cow<'a, str>);

impl<'de> Deserialize<'de> for Key<'de> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct KeyVisitor;
        impl<'de> Visitor<'de> for KeyVisitor {
            type Value = Key<'de>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a string key")
            }
            fn visit_borrowed_str<E: de::Error>(self, v: &'de str) -> Result<Key<'de>, E> {
                Ok(Key(Cow::Borrowed(v)))
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Key<'de>, E> {
                Ok(Key(Cow::Owned(v.to_owned())))
            }
        }
        deserializer.deserialize_str(KeyVisitor)
    }
}

/// A JSON value read leniently: the expected shape fills `T`, any other shape
/// becomes `T::default()` and is skipped.
trait Lenient<'de>: Default {
    fn from_map<A: MapAccess<'de>>(mut map: A) -> Result<Self, A::Error> {
        while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
        Ok(Self::default())
    }
    fn from_u64(_: u64) -> Self {
        Self::default()
    }
    fn from_i64(_: i64) -> Self {
        Self::default()
    }
    fn from_f64(_: f64) -> Self {
        Self::default()
    }
}

struct Lax<T>(T);

impl<'de, T: Lenient<'de>> Deserialize<'de> for Lax<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct LaxVisitor<T>(PhantomData<T>);
        impl<'de, T: Lenient<'de>> Visitor<'de> for LaxVisitor<T> {
            type Value = Lax<T>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("any JSON value")
            }
            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Lax<T>, A::Error> {
                T::from_map(map).map(Lax)
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Lax<T>, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(Lax(T::default()))
            }
            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Lax<T>, E> {
                Ok(Lax(T::from_u64(v)))
            }
            fn visit_i64<E: de::Error>(self, v: i64) -> Result<Lax<T>, E> {
                Ok(Lax(T::from_i64(v)))
            }
            fn visit_f64<E: de::Error>(self, v: f64) -> Result<Lax<T>, E> {
                Ok(Lax(T::from_f64(v)))
            }
            fn visit_bool<E: de::Error>(self, _: bool) -> Result<Lax<T>, E> {
                Ok(Lax(T::default()))
            }
            fn visit_str<E: de::Error>(self, _: &str) -> Result<Lax<T>, E> {
                Ok(Lax(T::default()))
            }
            fn visit_unit<E: de::Error>(self) -> Result<Lax<T>, E> {
                Ok(Lax(T::default()))
            }
        }
        deserializer.deserialize_any(LaxVisitor(PhantomData))
    }
}

/// Catalog root; `None` when the top-level value is not an object.
#[derive(Default)]
struct Root<'a>(Option<Providers<'a>>);

impl<'de> Lenient<'de> for Root<'de> {
    fn from_map<A: MapAccess<'de>>(mut map: A) -> Result<Self, A::Error> {
        let mut providers = Providers::new();
        while let Some(key) = map.next_key::<Key>()? {
            providers.insert(key, map.next_value::<Lax<Provider>>()?.0);
        }
        Ok(Root(Some(providers)))
    }
}

#[derive(Default)]
struct Provider<'a> {
    models: BTreeMap<Key<'a>, Model>,
}

impl<'de> Lenient<'de> for Provider<'de> {
    fn from_map<A: MapAccess<'de>>(mut map: A) -> Result<Self, A::Error> {
        let mut provider = Provider::default();
        while let Some(key) = map.next_key::<Key>()? {
            if key.0 == "models" {
                provider.models = map.next_value::<Lax<Models>>()?.0.0;
            } else {
                map.next_value::<IgnoredAny>()?;
            }
        }
        Ok(provider)
    }
}

#[derive(Default)]
struct Models<'a>(BTreeMap<Key<'a>, Model>);

impl<'de> Lenient<'de> for Models<'de> {
    fn from_map<A: MapAccess<'de>>(mut map: A) -> Result<Self, A::Error> {
        let mut models = BTreeMap::new();
        while let Some(key) = map.next_key::<Key>()? {
            models.insert(key, map.next_value::<Lax<Model>>()?.0);
        }
        Ok(Models(models))
    }
}

#[derive(Default)]
struct Model {
    rate: Option<PricingRate>,
    window: Option<u64>,
}

impl<'de> Lenient<'de> for Model {
    fn from_map<A: MapAccess<'de>>(mut map: A) -> Result<Self, A::Error> {
        let mut model = Model::default();
        while let Some(key) = map.next_key::<Key>()? {
            match &*key.0 {
                "cost" => model.rate = map.next_value::<Lax<Cost>>()?.0.0,
                "limit" => model.window = map.next_value::<Lax<Limit>>()?.0.0,
                _ => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        Ok(model)
    }
}

/// A price in `cost`; `None` unless input and output are valid non-negative numbers.
#[derive(Default)]
struct Cost(Option<PricingRate>);

impl<'de> Lenient<'de> for Cost {
    fn from_map<A: MapAccess<'de>>(mut map: A) -> Result<Self, A::Error> {
        let (mut input, mut output, mut cached) = (None, None, None);
        while let Some(key) = map.next_key::<Key>()? {
            let slot = match &*key.0 {
                "input" => &mut input,
                "output" => &mut output,
                "cache_read" => &mut cached,
                _ => {
                    map.next_value::<IgnoredAny>()?;
                    continue;
                }
            };
            *slot = map.next_value::<Lax<Num>>()?.0.float.filter(|v| *v >= 0.0);
        }
        Ok(Cost(input.zip(output).map(|(input, output)| PricingRate {
            input,
            output,
            cached,
        })))
    }
}

/// `limit.context`, kept only when it is a non-negative integer.
#[derive(Default)]
struct Limit(Option<u64>);

impl<'de> Lenient<'de> for Limit {
    fn from_map<A: MapAccess<'de>>(mut map: A) -> Result<Self, A::Error> {
        let mut context = None;
        while let Some(key) = map.next_key::<Key>()? {
            if key.0 == "context" {
                context = map.next_value::<Lax<Num>>()?.0.uint;
            } else {
                map.next_value::<IgnoredAny>()?;
            }
        }
        Ok(Limit(context))
    }
}

/// A JSON number seen as `f64` and as `u64`, like `Value::as_f64` and `as_u64`.
#[derive(Default)]
struct Num {
    float: Option<f64>,
    uint: Option<u64>,
}

impl Lenient<'_> for Num {
    fn from_u64(v: u64) -> Self {
        Num {
            float: Some(v as f64),
            uint: Some(v),
        }
    }
    fn from_i64(v: i64) -> Self {
        Num {
            float: Some(v as f64),
            uint: u64::try_from(v).ok(),
        }
    }
    fn from_f64(v: f64) -> Self {
        Num {
            float: Some(v),
            uint: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const SAMPLE: &str = include_str!("../../../tests/fixtures/models-dev-sample.json");
    const EXPECTED: &str = include_str!("../../../tests/fixtures/models-dev-sample.expected.json");

    fn snapshot(raw: &[u8]) -> Value {
        let parsed = parse_catalog(raw).unwrap();
        let rates: BTreeMap<_, _> = parsed
            .rates
            .into_iter()
            .map(|(key, r)| {
                (
                    key,
                    json!({"input": r.input, "output": r.output, "cached": r.cached}),
                )
            })
            .collect();
        json!({"rates": rates, "contextWindows": parsed.context_windows})
    }

    /// The expected file was produced by the old two-pass `Value` parsers.
    #[test]
    fn single_pass_matches_the_old_parsers_on_a_trimmed_real_catalog() {
        let expected: Value = serde_json::from_str(EXPECTED).unwrap();
        assert_eq!(snapshot(SAMPLE.as_bytes()), expected);
    }

    #[test]
    fn bad_input_is_an_error() {
        assert!(parse_catalog(b"not-json").is_err());
        assert!(parse_catalog(b"[1,2]").is_err());
        assert!(parse_catalog(b"{} trailing").is_err());
        assert!(parse_catalog(b"{}").unwrap().rates.is_empty());
    }
}
