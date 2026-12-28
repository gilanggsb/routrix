use serde_json::{Map, Value};
use sqlx::Row;

use crate::{
    features::proxy_pools::resolve_candidate_proxy,
    shared::{
        db_core::{
            Database, DbError, ExecutionCandidate, ProviderNodeRecord, ProxyEndpointConfig,
            default_provider_base_url,
        },
        keys::ExternalKeyProvider,
        storage::open_sensitive_json_fields,
    },
    translate::FormatLabel,
};

pub(crate) struct DecryptedConnection {
    pub(crate) id: String,
    pub(crate) provider: String,
    pub(crate) data: Value,
}

impl Database {
    pub async fn resolve_execution_candidates(
        &self,
        key_provider: &dyn ExternalKeyProvider,
        requested_model: &str,
    ) -> Result<Vec<ExecutionCandidate>, DbError> {
        self.resolve_execution_candidates_with_connections(key_provider, requested_model)
            .await
            .map(|(candidates, _)| candidates)
    }

    /// Same as `resolve_execution_candidates`, and also returns the decrypted active
    /// connections so the privacy firewall can match their secrets. Drop them with the request.
    pub(crate) async fn resolve_execution_candidates_with_connections(
        &self,
        key_provider: &dyn ExternalKeyProvider,
        requested_model: &str,
    ) -> Result<(Vec<ExecutionCandidate>, Vec<DecryptedConnection>), DbError> {
        let trimmed = requested_model.trim();
        if trimmed.is_empty() {
            return Err(DbError::InvalidInput);
        }
        let target_name = self.resolve_alias_chain(trimmed).await?;
        let model_specs = self.expand_combo_or_single(&target_name).await?;
        let mut connections = self.load_active_connections_decrypted(key_provider).await?;
        // The prefix set for a provider routes to all its connections.
        let prefixes = self.list_provider_prefixes().await?;
        for conn in &mut connections {
            if let Some(prefix) = prefixes.get(&conn.provider) {
                conn.data["prefix"] = Value::String(prefix.clone());
            }
        }
        let nodes = self.list_provider_nodes().await?;
        let active_pools = self.list_active_proxy_endpoints(key_provider).await?;

        let mut candidates = Vec::new();
        for spec in &model_specs {
            append_spec_candidates(spec, &connections, &nodes, &active_pools, &mut candidates);
        }
        Ok((candidates, connections))
    }

    async fn resolve_alias_chain(&self, initial: &str) -> Result<String, DbError> {
        let mut target_name = initial.to_owned();
        for _ in 0..5 {
            let Some(next) = self.get_alias(&target_name).await? else {
                break;
            };
            if next == target_name {
                break;
            }
            target_name = next;
        }
        Ok(target_name)
    }

    pub(crate) async fn load_active_connections_decrypted(
        &self,
        key_provider: &dyn ExternalKeyProvider,
    ) -> Result<Vec<DecryptedConnection>, DbError> {
        let rows = sqlx::query(
            "SELECT id, provider, data FROM providerConnections WHERE isActive = 1 ORDER BY priority DESC, createdAt ASC, id ASC",
        )
        .fetch_all(&self.pool)
        .await?;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let raw_data: String = row.get("data");
            let mut data: Value =
                serde_json::from_str(&raw_data).map_err(|_| DbError::UnsupportedVersion)?;
            let _ = open_sensitive_json_fields(&mut data, key_provider, false)?;
            out.push(DecryptedConnection {
                id: row.get("id"),
                provider: row.get("provider"),
                data,
            });
        }
        Ok(out)
    }
}

fn append_spec_candidates(
    spec: &str,
    connections: &[DecryptedConnection],
    nodes: &[ProviderNodeRecord],
    active_pools: &[(String, ProxyEndpointConfig)],
    candidates: &mut Vec<ExecutionCandidate>,
) {
    let (explicit_provider, upstream_model) = match spec.split_once('/') {
        Some((prov, mdl)) => (Some(prov.trim()), mdl.trim().to_owned()),
        None => (None, spec.trim().to_owned()),
    };
    if upstream_model.is_empty() {
        return;
    }
    for conn in connections {
        let data_obj = conn.data.as_object();
        if let Some(req_prov) = explicit_provider
            && !connection_matches_provider_token(&conn.provider, data_obj, nodes, req_prov)
        {
            continue;
        }
        let linked_node = find_linked_node(&conn.provider, data_obj, nodes);
        let Some(base_url) = candidate_base_url(&conn.provider, data_obj, linked_node) else {
            continue;
        };
        let api_key = extract_connection_api_key(data_obj);
        let proxy = resolve_candidate_proxy(data_obj, active_pools);
        let format = candidate_format(&conn.provider, linked_node);
        candidates.push(ExecutionCandidate {
            connection_id: conn.id.clone(),
            provider: conn.provider.clone(),
            provider_name: linked_node
                .map(|node| node.name.trim())
                .filter(|name| !name.is_empty())
                .map(str::to_owned),
            upstream_model: upstream_model.clone(),
            base_url,
            api_key,
            format,
            proxy,
            headers: conn.data["headers"].clone(),
        });
    }
}

/// The base URL the gateway sends this connection's credential to.
pub(crate) fn resolve_connection_base_url(
    provider: &str,
    data_obj: Option<&Map<String, Value>>,
    nodes: &[ProviderNodeRecord],
) -> Option<String> {
    let linked_node = find_linked_node(provider, data_obj, nodes);
    candidate_base_url(provider, data_obj, linked_node)
}

fn extract_connection_api_key(data_obj: Option<&Map<String, Value>>) -> Option<String> {
    data_obj.and_then(|obj| {
        obj.get("apiKey")
            .or_else(|| obj.get("accessToken"))
            .and_then(Value::as_str)
            .or_else(|| {
                obj.get("token")
                    .and_then(|t| t.get("accessToken"))
                    .and_then(Value::as_str)
            })
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    })
}

fn find_linked_node<'a>(
    provider: &str,
    data_obj: Option<&Map<String, Value>>,
    nodes: &'a [ProviderNodeRecord],
) -> Option<&'a ProviderNodeRecord> {
    if let Some(node_id) = data_obj.and_then(|obj| obj.get("nodeId").and_then(Value::as_str))
        && let Some(node) = nodes.iter().find(|n| n.id == node_id)
    {
        return Some(node);
    }
    nodes.iter().find(|n| n.id == provider)
}

fn str_eq_ci(value: Option<&Value>, target: &str) -> bool {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .is_some_and(|s| s.eq_ignore_ascii_case(target))
}

fn connection_matches_provider_token(
    provider: &str,
    data_obj: Option<&Map<String, Value>>,
    nodes: &[ProviderNodeRecord],
    token: &str,
) -> bool {
    if provider.eq_ignore_ascii_case(token) {
        return true;
    }
    if let Some(obj) = data_obj {
        if str_eq_ci(obj.get("prefix"), token) {
            return true;
        }
        if let Some(specific) = obj.get("providerSpecificData").and_then(Value::as_object)
            && str_eq_ci(specific.get("prefix"), token)
        {
            return true;
        }
    }
    find_linked_node(provider, data_obj, nodes)
        .is_some_and(|node| str_eq_ci(node.data.get("prefix"), token))
}

fn candidate_base_url(
    provider: &str,
    data_obj: Option<&Map<String, Value>>,
    linked_node: Option<&ProviderNodeRecord>,
) -> Option<String> {
    data_obj
        .and_then(|obj| {
            obj.get("baseUrl")
                .or_else(|| obj.get("url"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .or_else(|| {
                    obj.get("providerSpecificData")
                        .and_then(Value::as_object)
                        .and_then(|s| s.get("baseUrl").and_then(Value::as_str))
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                })
        })
        .or_else(|| {
            linked_node
                .and_then(|node| node.data.get("baseUrl").and_then(Value::as_str))
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        })
        .or_else(|| default_provider_base_url(provider).map(str::to_owned))
}

fn candidate_format(provider: &str, linked_node: Option<&ProviderNodeRecord>) -> FormatLabel {
    let direct = FormatLabel::from_provider(provider);
    if direct != FormatLabel::OpenAi {
        return direct;
    }
    linked_node
        .map(|node| FormatLabel::from_provider(&node.node_type))
        .unwrap_or(direct)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn candidates_for(node_name: &str) -> Vec<ExecutionCandidate> {
        let node_id = "openai-compatible-chat-1234abcd-0000";
        let nodes = vec![ProviderNodeRecord {
            id: node_id.to_owned(),
            node_type: "openai-compatible".to_owned(),
            name: node_name.to_owned(),
            data: json!({"baseUrl": "https://example.test/v1"}),
            created_at: String::new(),
            updated_at: String::new(),
        }];
        let connections = vec![DecryptedConnection {
            id: "conn-1".to_owned(),
            provider: node_id.to_owned(),
            data: json!({"apiKey": "k"}),
        }];
        let mut out = Vec::new();
        append_spec_candidates("gpt-x", &connections, &nodes, &[], &mut out);
        out
    }

    #[test]
    fn candidate_label_uses_node_name_and_short_id() {
        let candidates = candidates_for("My Node");
        assert_eq!(candidates.len(), 1);
        let candidate = &candidates[0];
        assert_eq!(candidate.provider, "openai-compatible-chat-1234abcd-0000");
        assert_eq!(candidate.provider_name.as_deref(), Some("My Node"));
        assert_eq!(candidate.provider_label(), "My Node [openai-c]");
    }

    #[test]
    fn candidate_label_falls_back_to_id_when_name_empty() {
        let candidates = candidates_for("  ");
        assert_eq!(candidates[0].provider_name, None);
        assert_eq!(
            candidates[0].provider_label(),
            "openai-compatible-chat-1234abcd-0000"
        );
    }

    #[test]
    fn candidate_label_uses_uuid_prefix_of_id() {
        let mut candidate = candidates_for("My Node").remove(0);
        candidate.provider =
            "openai-compatible-chat-6edf9186-1111-2222-3333-444455556666".to_owned();
        assert_eq!(candidate.provider_label(), "My Node [6edf9186]");
        candidate.provider = "6edf9186-1111-2222-3333-444455556666".to_owned();
        assert_eq!(candidate.provider_label(), "My Node [6edf9186]");
    }
}
