use std::time::Duration;

use serde_json::{Value, json};

pub(crate) const MAX_QUERY_CHARS: usize = 200;
pub(crate) const MAX_RECENT: usize = 10;
pub(crate) const RESULT_LIMIT: usize = 50;
pub(crate) const INTERNAL_TIMEOUT: Duration = Duration::from_secs(2);
pub(crate) const EXTERNAL_TIMEOUT: Duration = Duration::from_secs(5);
const TOGGLE_DOMAINS: &[&str] = &[
    "light",
    "switch",
    "fan",
    "input_boolean",
    "media_player",
    "humidifier",
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Entity {
    pub(crate) entity_id: String,
    pub(crate) name: String,
    pub(crate) state: String,
    pub(crate) unit: Option<String>,
    pub(crate) last_changed: Option<String>,
}

impl Entity {
    pub(crate) fn state_text(&self) -> String {
        let state = if self.state.is_empty() {
            "—"
        } else {
            self.state.as_str()
        };
        match self.unit.as_deref().filter(|unit| !unit.is_empty()) {
            Some(unit) => format!("{state} {unit}"),
            None => state.to_owned(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ActionVerb {
    On,
    Off,
    Toggle,
    Run,
    Trigger,
    Press,
}

impl ActionVerb {
    pub(crate) fn from_token(token: &str) -> Option<Self> {
        match token.to_ascii_lowercase().as_str() {
            "on" => Some(Self::On),
            "off" => Some(Self::Off),
            "toggle" => Some(Self::Toggle),
            "run" => Some(Self::Run),
            "trigger" => Some(Self::Trigger),
            "press" => Some(Self::Press),
            _ => None,
        }
    }

    pub(crate) fn token(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::Off => "off",
            Self::Toggle => "toggle",
            Self::Run => "run",
            Self::Trigger => "trigger",
            Self::Press => "press",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ServiceCall {
    pub(crate) entity_id: String,
    pub(crate) path: String,
    pub(crate) body: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ParsedQuery<'a> {
    pub(crate) filter: &'a str,
    pub(crate) action: Option<ActionVerb>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Endpoint {
    pub(crate) url: String,
    pub(crate) timeout: Duration,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct ConnectionInfo {
    pub(crate) version: Option<String>,
    pub(crate) location: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum HaError {
    Http { status: u16 },
    Network,
    InvalidResponse,
}

pub(crate) fn valid_entity_id(entity_id: &str) -> bool {
    let Some((domain, object)) = entity_id.split_once('.') else {
        return false;
    };
    !domain.is_empty()
        && !object.is_empty()
        && domain
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
        && object
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

pub(crate) fn domain_of(entity_id: &str) -> Option<&str> {
    let (domain, object) = entity_id.split_once('.')?;
    (!domain.is_empty() && !object.is_empty()).then_some(domain)
}

pub(crate) fn normalize_base_url(input: &str) -> Result<Option<String>, ()> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.len() > 512
        || trimmed
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
        || trimmed.contains('?')
        || trimmed.contains('#')
    {
        return Err(());
    }
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return Err(());
    };
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return Err(());
    }
    let authority = rest.split('/').next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err(());
    }
    let normalized = format!("{}://{}", scheme.to_ascii_lowercase(), rest);
    Ok(Some(normalized.trim_end_matches('/').to_owned()))
}

pub(crate) fn endpoints(internal: &str, external: &str, preferred: Option<&str>) -> Vec<Endpoint> {
    let mut ordered: Vec<&str> = Vec::new();
    for candidate in [preferred.unwrap_or(""), internal, external] {
        if !candidate.is_empty() && !ordered.contains(&candidate) {
            ordered.push(candidate);
        }
    }
    ordered
        .into_iter()
        .map(|url| Endpoint {
            url: url.to_owned(),
            timeout: if !internal.is_empty() && url == internal {
                INTERNAL_TIMEOUT
            } else {
                EXTERNAL_TIMEOUT
            },
        })
        .collect()
}

pub(crate) fn parse_tail(tail: &str) -> ParsedQuery<'_> {
    let trimmed = tail.trim();
    if let Some((rest, last)) = trimmed.rsplit_once(char::is_whitespace)
        && let Some(action) = ActionVerb::from_token(last)
    {
        let filter = rest.trim_end();
        if !filter.is_empty() {
            return ParsedQuery {
                filter,
                action: Some(action),
            };
        }
    }
    ParsedQuery {
        filter: trimmed,
        action: None,
    }
}

pub(crate) fn actions_for(entity_id: &str) -> Vec<ActionVerb> {
    match domain_of(entity_id).unwrap_or("") {
        domain if TOGGLE_DOMAINS.contains(&domain) => {
            vec![ActionVerb::On, ActionVerb::Off, ActionVerb::Toggle]
        }
        "scene" | "script" => vec![ActionVerb::Run],
        "automation" => vec![ActionVerb::Trigger, ActionVerb::On, ActionVerb::Off],
        "button" | "input_button" => vec![ActionVerb::Press],
        _ => Vec::new(),
    }
}

pub(crate) fn action_hint(entity_id: &str) -> String {
    actions_for(entity_id)
        .into_iter()
        .map(ActionVerb::token)
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum GlyphTone {
    Neutral,
    Active,
    Inactive,
}

pub(crate) fn entity_glyph(entity: &Entity) -> &'static str {
    entity_glyph_and_tone(entity).0
}

pub(crate) fn entity_tone(entity: &Entity) -> GlyphTone {
    entity_glyph_and_tone(entity).1
}

pub(crate) fn action_glyph(entity: &Entity, action: ActionVerb) -> (&'static str, GlyphTone) {
    match action {
        ActionVerb::Toggle | ActionVerb::Press => glyph_and_tone(entity, &entity.state),
        ActionVerb::On | ActionVerb::Run | ActionVerb::Trigger => glyph_and_tone(entity, "on"),
        ActionVerb::Off => glyph_and_tone(entity, "off"),
    }
}

fn entity_glyph_and_tone(entity: &Entity) -> (&'static str, GlyphTone) {
    glyph_and_tone(entity, &entity.state)
}

fn glyph_and_tone(entity: &Entity, state: &str) -> (&'static str, GlyphTone) {
    use GlyphTone::{Active, Inactive, Neutral};
    let state = state.trim().to_lowercase();
    let domain = domain_of(&entity.entity_id).unwrap_or("");
    let on = state == "on";
    match domain {
        "light" => ("💡", if on { Active } else { Inactive }),
        "switch" | "input_boolean" => {
            if on {
                ("●", Active)
            } else {
                ("○", Inactive)
            }
        }
        "fan" => {
            if on {
                ("✳", Active)
            } else {
                ("○", Inactive)
            }
        }
        "media_player" => match state.as_str() {
            "playing" => ("▶", Active),
            "paused" => ("⏸", Active),
            "on" | "idle" => ("●", Active),
            "off" => ("○", Inactive),
            _ => ("◉", Neutral),
        },
        "humidifier" => {
            if on {
                ("💧", Active)
            } else {
                ("○", Inactive)
            }
        }
        "scene" => ("✦", Active),
        "script" => ("▶", Active),
        "automation" => ("⚙", if on { Active } else { Inactive }),
        "button" | "input_button" => ("◎", Neutral),
        "binary_sensor" => {
            if on {
                ("●", Active)
            } else {
                ("○", Inactive)
            }
        }
        "sensor" => ("◉", Neutral),
        "lock" => match state.as_str() {
            "locked" => ("🔒", Inactive),
            "unlocked" => ("🔓", Active),
            _ => ("🔒", Neutral),
        },
        "cover" => match state.as_str() {
            "open" | "opening" => ("▴", Active),
            "closed" | "closing" => ("▾", Inactive),
            _ => ("◉", Neutral),
        },
        "climate" => match state.as_str() {
            "cool" => ("❄", Active),
            "heat" | "heat_cool" => ("♨", Active),
            "off" => ("○", Inactive),
            _ => ("◉", Neutral),
        },
        "person" | "device_tracker" => {
            if matches!(state.as_str(), "not_home" | "unavailable" | "unknown" | "") {
                ("◇", Inactive)
            } else {
                ("⌂", Active)
            }
        }
        "zone" => ("⌂", Neutral),
        "sun" => {
            if state == "above_horizon" {
                ("☀", Active)
            } else {
                ("☾", Neutral)
            }
        }
        "weather" => match state.as_str() {
            "sunny" | "clear-night" => ("☀", Active),
            "rainy" | "pouring" | "lightning-rainy" => ("☂", Active),
            "snowy" | "snowy-rainy" => ("❄", Neutral),
            "cloudy" | "partlycloudy" | "fog" | "hail" | "windy" | "exceptional" => ("☁", Neutral),
            _ => ("☁", Neutral),
        },
        _ => ("⌂", Neutral),
    }
}

pub(crate) fn exact_entity<'a>(entities: &'a [Entity], filter: &str) -> Option<&'a Entity> {
    let filter = filter.trim();
    if filter.is_empty() {
        return None;
    }
    entities.iter().find(|entity| {
        entity.entity_id.eq_ignore_ascii_case(filter)
            || entity
                .entity_id
                .split_once('.')
                .is_some_and(|(_, object)| object.eq_ignore_ascii_case(filter))
            || entity.name.eq_ignore_ascii_case(filter)
    })
}

fn completion_suffix(candidate: &str, typed_lower: &str, typed_chars: usize) -> Option<String> {
    let lower = candidate.to_lowercase();
    if !lower.starts_with(typed_lower) {
        return None;
    }
    let head: String = candidate.chars().take(typed_chars).collect();
    if head.to_lowercase() != typed_lower {
        return None;
    }
    let suffix: String = candidate.chars().skip(typed_chars).collect();
    (!suffix.is_empty()).then_some(suffix)
}

pub(crate) fn entity_completion(entities: &[Entity], partial: &str) -> Option<String> {
    let partial = partial.trim();
    if partial.is_empty() {
        return None;
    }
    let typed_lower = partial.to_lowercase();
    let typed_chars = partial.chars().count();
    let matches = filter_entities(entities, partial);
    for entity in &matches {
        if let Some(suffix) = completion_suffix(&entity.entity_id, &typed_lower, typed_chars) {
            return Some(suffix);
        }
    }
    for entity in &matches {
        if let Some((_, object)) = entity.entity_id.split_once('.')
            && let Some(suffix) = completion_suffix(object, &typed_lower, typed_chars)
        {
            return Some(suffix);
        }
    }
    for entity in &matches {
        if let Some(suffix) = completion_suffix(&entity.name, &typed_lower, typed_chars) {
            return Some(suffix);
        }
    }
    None
}

pub(crate) fn action_completion(
    entities: &[Entity],
    filter: &str,
    partial: &str,
) -> Option<String> {
    let entity = exact_entity(entities, filter)?;
    let actions = actions_for(&entity.entity_id);
    if actions.is_empty() {
        return None;
    }
    let partial = partial.trim();
    if partial.is_empty() {
        return actions.first().map(|action| action.token().to_owned());
    }
    let typed_lower = partial.to_lowercase();
    let typed_chars = partial.chars().count();
    for action in actions {
        if let Some(suffix) = completion_suffix(action.token(), &typed_lower, typed_chars) {
            return Some(suffix);
        }
    }
    None
}

pub(crate) fn service_call(entity_id: &str, verb: ActionVerb) -> Option<ServiceCall> {
    if !valid_entity_id(entity_id) {
        return None;
    }
    let domain = domain_of(entity_id)?;
    let service = match (domain, verb) {
        (domain, ActionVerb::On) if TOGGLE_DOMAINS.contains(&domain) => "turn_on",
        (domain, ActionVerb::Off) if TOGGLE_DOMAINS.contains(&domain) => "turn_off",
        (domain, ActionVerb::Toggle) if TOGGLE_DOMAINS.contains(&domain) => "toggle",
        ("scene" | "script", ActionVerb::Run) => "turn_on",
        ("automation", ActionVerb::Trigger) => "trigger",
        ("automation", ActionVerb::On) => "turn_on",
        ("automation", ActionVerb::Off) => "turn_off",
        ("button" | "input_button", ActionVerb::Press) => "press",
        _ => return None,
    };
    let mut body = json!({ "entity_id": entity_id });
    if domain == "automation" && verb == ActionVerb::Trigger {
        body["skip_condition"] = json!(false);
    }
    Some(ServiceCall {
        entity_id: entity_id.to_owned(),
        path: format!("{domain}/{service}"),
        body: body.to_string(),
    })
}

pub(crate) fn parse_states(body: &str) -> Result<Vec<Entity>, HaError> {
    let value: Value = serde_json::from_str(body).map_err(|_| HaError::InvalidResponse)?;
    let items = value.as_array().ok_or(HaError::InvalidResponse)?;
    let mut entities = Vec::with_capacity(items.len());
    for item in items {
        let Some(entity_id) = item["entity_id"].as_str().filter(|id| valid_entity_id(id)) else {
            continue;
        };
        let Some(state) = item["state"].as_str() else {
            continue;
        };
        let attributes = &item["attributes"];
        let name = attributes["friendly_name"]
            .as_str()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or(entity_id)
            .to_owned();
        let unit = attributes["unit_of_measurement"]
            .as_str()
            .map(str::trim)
            .filter(|unit| !unit.is_empty())
            .map(str::to_owned);
        let last_changed = item["last_changed"]
            .as_str()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        entities.push(Entity {
            entity_id: entity_id.to_owned(),
            name,
            state: state.to_owned(),
            unit,
            last_changed,
        });
    }
    Ok(entities)
}

pub(crate) fn entity_detail(entity: &Entity) -> String {
    let mut lines = vec![
        format!("{}: {}", crate::lang::t("ID"), entity.entity_id),
        format!("{}: {}", crate::lang::t("Stato"), entity.state_text()),
    ];
    if let Some(last_changed) = &entity.last_changed {
        lines.push(format!(
            "{}: {}",
            crate::lang::t("Ultimo aggiornamento"),
            last_changed
        ));
    }
    lines.join("\n")
}

pub(crate) fn filter_entities<'a>(entities: &'a [Entity], filter: &str) -> Vec<&'a Entity> {
    let tokens: Vec<String> = filter.split_whitespace().map(str::to_lowercase).collect();
    let first = tokens.first().map(String::as_str).unwrap_or("");
    let mut matches: Vec<(u8, &Entity)> = entities
        .iter()
        .filter(|entity| {
            if tokens.is_empty() {
                return true;
            }
            let haystack = format!("{} {}", entity.name, entity.entity_id).to_lowercase();
            tokens.iter().all(|token| haystack.contains(token))
        })
        .map(|entity| {
            let name = entity.name.to_lowercase();
            let id = entity.entity_id.to_lowercase();
            let rank = if id == first || name == first {
                0
            } else if id.starts_with(first) || name.starts_with(first) {
                1
            } else {
                2
            };
            (rank, entity)
        })
        .collect();
    matches.sort_by(|left, right| {
        left.0
            .cmp(&right.0)
            .then_with(|| left.1.name.to_lowercase().cmp(&right.1.name.to_lowercase()))
            .then_with(|| left.1.entity_id.cmp(&right.1.entity_id))
    });
    matches.into_iter().map(|(_, entity)| entity).collect()
}

pub(crate) fn merge_states(snapshot: &mut Vec<Entity>, updates: &[Entity]) {
    for update in updates {
        if let Some(existing) = snapshot
            .iter_mut()
            .find(|entity| entity.entity_id == update.entity_id)
        {
            existing.state = update.state.clone();
            existing.last_changed = update.last_changed.clone();
            if update.name != update.entity_id {
                existing.name = update.name.clone();
            }
            if update.unit.is_some() {
                existing.unit = update.unit.clone();
            }
        } else {
            snapshot.push(update.clone());
        }
    }
}

pub(crate) fn record_recent(recent: &mut Vec<String>, entity_id: &str) {
    if !valid_entity_id(entity_id) {
        return;
    }
    recent.retain(|existing| !existing.eq_ignore_ascii_case(entity_id));
    recent.insert(0, entity_id.to_owned());
    recent.truncate(MAX_RECENT);
}

pub(crate) fn recent_from_json(value: Option<&str>) -> Vec<String> {
    let Some(value) = value else {
        return Vec::new();
    };
    let Ok(entries) = serde_json::from_str::<Vec<String>>(value) else {
        return Vec::new();
    };
    let mut recent = Vec::new();
    for entry in entries {
        if recent.len() >= MAX_RECENT {
            break;
        }
        if valid_entity_id(&entry)
            && !recent
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(&entry))
        {
            recent.push(entry);
        }
    }
    recent
}

pub(crate) fn recent_to_json(recent: &[String]) -> String {
    serde_json::to_string(recent).unwrap_or_else(|_| "[]".to_owned())
}

pub(crate) fn error_title() -> &'static str {
    crate::lang::t("Errore Home Assistant")
}

pub(crate) fn error_message(error: &HaError) -> String {
    match error {
        HaError::Http { status } => match status {
            401 => crate::lang::t("Token di Home Assistant non valido o non autorizzato."),
            403 => {
                crate::lang::t("Accesso negato da Home Assistant (HTTP 403). Può dipendere da un blocco IP o dal proxy.")
            }
            404 => crate::lang::t("Endpoint di Home Assistant non trovato. Controlla l’URL."),
            400..=499 => crate::lang::t("Richiesta rifiutata da Home Assistant."),
            _ => crate::lang::t("Home Assistant non è disponibile."),
        }
        .to_owned(),
        HaError::Network => {
            crate::lang::t("Impossibile contattare Home Assistant. Controlla URL e connessione.")
                .to_owned()
        }
        HaError::InvalidResponse => {
            crate::lang::t("Risposta di Home Assistant non valida.").to_owned()
        }
    }
}

#[cfg(windows)]
fn build_agent(timeout: Duration) -> ureq::Agent {
    ureq::config::Config::builder()
        .http_status_as_error(false)
        .timeout_global(Some(timeout))
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .provider(ureq::tls::TlsProvider::NativeTls)
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .new_agent()
}

#[cfg(windows)]
fn read_status_body(
    mut response: ureq::http::Response<ureq::Body>,
    limit: u64,
) -> Result<(u16, String), HaError> {
    let status = response.status().as_u16();
    let body = response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_string()
        .map_err(|_| HaError::InvalidResponse)?;
    Ok((status, body))
}

#[cfg(windows)]
fn cached_agent(timeout: Duration) -> ureq::Agent {
    static INTERNAL: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    static EXTERNAL: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    if timeout == INTERNAL_TIMEOUT {
        INTERNAL
            .get_or_init(|| build_agent(INTERNAL_TIMEOUT))
            .clone()
    } else if timeout == EXTERNAL_TIMEOUT {
        EXTERNAL
            .get_or_init(|| build_agent(EXTERNAL_TIMEOUT))
            .clone()
    } else {
        build_agent(timeout)
    }
}

#[cfg(windows)]
fn with_fallback<T>(
    targets: &[Endpoint],
    call: impl Fn(&ureq::Agent, &str) -> Result<T, HaError>,
) -> Result<(T, String), HaError> {
    let mut last = HaError::Network;
    for endpoint in targets {
        let agent = cached_agent(endpoint.timeout);
        match call(&agent, &endpoint.url) {
            Ok(value) => return Ok((value, endpoint.url.clone())),
            Err(error @ (HaError::Http { .. } | HaError::InvalidResponse)) => return Err(error),
            Err(HaError::Network) => last = HaError::Network,
        }
    }
    Err(last)
}

#[cfg(windows)]
fn api_get(
    agent: &ureq::Agent,
    base_url: &str,
    path: &str,
    token: &str,
    limit: u64,
) -> Result<(u16, String), HaError> {
    let response = agent
        .get(&format!("{base_url}{path}"))
        .header("Authorization", &format!("Bearer {token}"))
        .header("Accept", "application/json")
        .header("User-Agent", "ShortcutBuddy")
        .call()
        .map_err(|_| HaError::Network)?;
    read_status_body(response, limit)
}

#[cfg(windows)]
fn ensure_success(status: u16, body: &str) -> Result<(), HaError> {
    let _ = body;
    if (200..300).contains(&status) {
        Ok(())
    } else {
        Err(HaError::Http { status })
    }
}

#[cfg(windows)]
const TEST_BODY_LIMIT: u64 = 256 * 1024;
#[cfg(windows)]
const STATES_BODY_LIMIT: u64 = 8 * 1024 * 1024;
#[cfg(windows)]
const SERVICE_BODY_LIMIT: u64 = 1024 * 1024;

#[cfg(windows)]
pub(crate) fn fetch_entities(
    targets: &[Endpoint],
    token: &str,
) -> Result<(Vec<Entity>, String), HaError> {
    with_fallback(targets, |agent, base_url| {
        let (status, body) = api_get(agent, base_url, "/api/states", token, STATES_BODY_LIMIT)?;
        ensure_success(status, &body)?;
        parse_states(&body)
    })
}

#[cfg(windows)]
pub(crate) fn test_connection(
    targets: &[Endpoint],
    token: &str,
) -> Result<(ConnectionInfo, String), HaError> {
    with_fallback(targets, |agent, base_url| {
        let (status, body) = api_get(agent, base_url, "/api/", token, TEST_BODY_LIMIT)?;
        ensure_success(status, &body)?;
        let info = match api_get(agent, base_url, "/api/config", token, TEST_BODY_LIMIT) {
            Ok((status, body)) if (200..300).contains(&status) => {
                let Ok(value) = serde_json::from_str::<Value>(&body) else {
                    return Ok(ConnectionInfo::default());
                };
                let version = value["version"]
                    .as_str()
                    .map(str::trim)
                    .filter(|version| !version.is_empty())
                    .map(str::to_owned);
                let location = value["location_name"]
                    .as_str()
                    .map(str::trim)
                    .filter(|location| !location.is_empty())
                    .map(str::to_owned);
                ConnectionInfo { version, location }
            }
            _ => ConnectionInfo::default(),
        };
        Ok(info)
    })
}

#[cfg(windows)]
pub(crate) fn call_service(
    targets: &[Endpoint],
    token: &str,
    call: &ServiceCall,
) -> Result<(Vec<Entity>, String), HaError> {
    with_fallback(targets, |agent, base_url| {
        let response = agent
            .post(&format!("{base_url}/api/services/{}", call.path))
            .header("Authorization", &format!("Bearer {token}"))
            .header("Content-Type", "application/json")
            .header("Accept", "application/json")
            .header("User-Agent", "ShortcutBuddy")
            .send(call.body.as_bytes())
            .map_err(|_| HaError::Network)?;
        let (status, body) = read_status_body(response, SERVICE_BODY_LIMIT)?;
        ensure_success(status, &body)?;
        Ok(parse_states(&body).unwrap_or_default())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entity(id: &str, name: &str, state: &str, unit: Option<&str>) -> Entity {
        Entity {
            entity_id: id.into(),
            name: name.into(),
            state: state.into(),
            unit: unit.map(str::to_owned),
            last_changed: None,
        }
    }

    #[test]
    fn base_urls_are_validated_and_normalized() {
        assert_eq!(
            normalize_base_url(" http://192.168.1.20:8123/ "),
            Ok(Some("http://192.168.1.20:8123".into()))
        );
        assert_eq!(
            normalize_base_url("HTTPS://example.ui.nabu.casa/ha/"),
            Ok(Some("https://example.ui.nabu.casa/ha".into()))
        );
        assert_eq!(normalize_base_url("   "), Ok(None));
        for invalid in [
            "homeassistant.local:8123",
            "ftp://example.org",
            "http://",
            "http://exa mple.org",
            "http://user:pass@example.org",
            "http://example.org/?x=1",
            "http://example.org/#frag",
        ] {
            assert_eq!(normalize_base_url(invalid), Err(()), "{invalid}");
        }
    }

    #[test]
    fn endpoints_put_preferred_first_and_use_short_internal_timeout() {
        let list = endpoints(
            "http://lan:8123",
            "https://cloud.example",
            Some("https://cloud.example"),
        );
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].url, "https://cloud.example");
        assert_eq!(list[0].timeout, EXTERNAL_TIMEOUT);
        assert_eq!(list[1].url, "http://lan:8123");
        assert_eq!(list[1].timeout, INTERNAL_TIMEOUT);

        let single = endpoints("http://lan:8123", "", None);
        assert_eq!(single.len(), 1);
        assert_eq!(single[0].timeout, INTERNAL_TIMEOUT);

        let same = endpoints("http://lan:8123", "http://lan:8123", None);
        assert_eq!(same.len(), 1);

        assert!(endpoints("", "", None).is_empty());
    }

    #[test]
    fn tails_split_filter_and_trailing_action_verb() {
        assert_eq!(
            parse_tail("lume_soggiorno on"),
            ParsedQuery {
                filter: "lume_soggiorno",
                action: Some(ActionVerb::On)
            }
        );
        assert_eq!(
            parse_tail("  luce cucina  TOGGLE "),
            ParsedQuery {
                filter: "luce cucina",
                action: Some(ActionVerb::Toggle)
            }
        );
        assert_eq!(
            parse_tail("lume_soggiorno"),
            ParsedQuery {
                filter: "lume_soggiorno",
                action: None
            }
        );
        assert_eq!(
            parse_tail("on"),
            ParsedQuery {
                filter: "on",
                action: None
            }
        );
        assert_eq!(
            parse_tail(""),
            ParsedQuery {
                filter: "",
                action: None
            }
        );
    }

    #[test]
    fn entities_parse_states_and_fall_back_to_entity_id() {
        let body = r#"[
            {"entity_id":"light.lume_soggiorno","state":"on","attributes":{"friendly_name":"Luce soggiorno"},"last_changed":"2026-12-27T10:00:00+00:00"},
            {"entity_id":"sensor.temperatura","state":"21.5","attributes":{"friendly_name":"Temp","unit_of_measurement":"°C"}},
            {"entity_id":"bad","state":"on"},
            {"entity_id":"switch.senza_nome","state":"off","attributes":{}}
        ]"#;
        let entities = parse_states(body).unwrap();
        assert_eq!(entities.len(), 3);
        assert_eq!(entities[0].name, "Luce soggiorno");
        assert_eq!(entities[0].state_text(), "on");
        assert_eq!(entities[1].state_text(), "21.5 °C");
        assert_eq!(entities[2].name, "switch.senza_nome");
        assert_eq!(parse_states("{}"), Err(HaError::InvalidResponse));
        assert_eq!(parse_states("not json"), Err(HaError::InvalidResponse));
        assert_eq!(parse_states("[]"), Ok(Vec::new()));
    }

    #[test]
    fn action_rules_map_domains_to_services() {
        assert_eq!(
            actions_for("light.lume"),
            vec![ActionVerb::On, ActionVerb::Off, ActionVerb::Toggle]
        );
        assert_eq!(actions_for("script.buonanotte"), vec![ActionVerb::Run]);
        assert_eq!(actions_for("scene.cena"), vec![ActionVerb::Run]);
        assert_eq!(
            actions_for("automation.allarme"),
            vec![ActionVerb::Trigger, ActionVerb::On, ActionVerb::Off]
        );
        assert_eq!(actions_for("button.campanello"), vec![ActionVerb::Press]);
        assert!(actions_for("sensor.temperatura").is_empty());
        assert!(actions_for("lock.porta").is_empty());

        let call = service_call("light.lume", ActionVerb::Toggle).unwrap();
        assert_eq!(call.path, "light/toggle");
        assert_eq!(call.entity_id, "light.lume");
        let body: Value = serde_json::from_str(&call.body).unwrap();
        assert_eq!(body["entity_id"], "light.lume");

        let script = service_call("script.buonanotte", ActionVerb::Run).unwrap();
        assert_eq!(script.path, "script/turn_on");

        let automation = service_call("automation.allarme", ActionVerb::Trigger).unwrap();
        assert_eq!(automation.path, "automation/trigger");
        let body: Value = serde_json::from_str(&automation.body).unwrap();
        assert_eq!(body["skip_condition"], false);
        assert_eq!(
            service_call("automation.allarme", ActionVerb::On)
                .unwrap()
                .path,
            "automation/turn_on"
        );
        assert!(service_call("sensor.temperatura", ActionVerb::On).is_none());
        assert!(service_call("lock.porta", ActionVerb::Toggle).is_none());
        assert!(service_call("light.", ActionVerb::Toggle).is_none());
    }

    #[test]
    fn filter_ranks_exact_and_prefix_matches_first() {
        let entities = vec![
            entity("light.luce_cucina", "Luce cucina", "off", None),
            entity("light.lume_soggiorno", "Lume soggiorno", "on", None),
            entity("switch.lume_ingresso", "Lume ingresso", "off", None),
        ];
        let matched = filter_entities(&entities, "lume_soggiorno");
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].entity_id, "light.lume_soggiorno");
        let matched = filter_entities(&entities, "lume");
        assert_eq!(
            matched
                .iter()
                .map(|item| item.entity_id.as_str())
                .collect::<Vec<_>>(),
            ["switch.lume_ingresso", "light.lume_soggiorno"]
        );
        assert_eq!(filter_entities(&entities, "cucina").len(), 1);
        assert_eq!(filter_entities(&entities, "inesistente").len(), 0);
        assert_eq!(filter_entities(&entities, "").len(), 3);
    }

    #[test]
    fn entity_glyphs_and_tones_describe_domain_and_state() {
        for (domain_entity, glyph, tone) in [
            (
                entity("light.lume", "Lume", "on", None),
                "💡",
                GlyphTone::Active,
            ),
            (
                entity("light.lume", "Lume", "off", None),
                "💡",
                GlyphTone::Inactive,
            ),
            (
                entity("switch.presa", "Presa", "on", None),
                "●",
                GlyphTone::Active,
            ),
            (
                entity("switch.presa", "Presa", "off", None),
                "○",
                GlyphTone::Inactive,
            ),
            (
                entity("media_player.tv", "TV", "playing", None),
                "▶",
                GlyphTone::Active,
            ),
            (
                entity("lock.porta", "Porta", "locked", None),
                "🔒",
                GlyphTone::Inactive,
            ),
            (
                entity("lock.porta", "Porta", "unlocked", None),
                "🔓",
                GlyphTone::Active,
            ),
            (
                entity("sensor.temp", "Temp", "21", Some("°C")),
                "◉",
                GlyphTone::Neutral,
            ),
            (
                entity("person.marco", "Marco", "Casa", None),
                "⌂",
                GlyphTone::Active,
            ),
            (
                entity("person.marco", "Marco", "not_home", None),
                "◇",
                GlyphTone::Inactive,
            ),
        ] {
            assert_eq!(entity_glyph(&domain_entity), glyph);
            assert_eq!(entity_tone(&domain_entity), tone);
        }
    }

    #[test]
    fn exact_entity_and_completion_match_ids_names_and_action_verbs() {
        let entities = vec![
            entity("light.lume_soggiorno", "Lume soggiorno", "on", None),
            entity("switch.lume_ingresso", "Lume ingresso", "off", None),
            entity("light.luce_cucina", "Luce cucina", "off", None),
            entity("sensor.temperatura", "Temperatura", "21", Some("°C")),
            entity("automation.allarme", "Allarme", "on", None),
        ];
        assert_eq!(
            exact_entity(&entities, "lume_soggiorno").unwrap().entity_id,
            "light.lume_soggiorno"
        );
        assert_eq!(
            exact_entity(&entities, "Lume soggiorno").unwrap().entity_id,
            "light.lume_soggiorno"
        );
        assert_eq!(
            exact_entity(&entities, "light.lume_soggiorno")
                .unwrap()
                .entity_id,
            "light.lume_soggiorno"
        );
        assert!(exact_entity(&entities, "lume").is_none());
        assert!(exact_entity(&entities, "").is_none());

        assert_eq!(
            entity_completion(&entities, "light.lum").as_deref(),
            Some("e_soggiorno")
        );
        assert_eq!(
            entity_completion(&entities, "lume_sogg").as_deref(),
            Some("iorno")
        );
        assert_eq!(
            entity_completion(&entities, "luce cuc").as_deref(),
            Some("ina")
        );
        assert!(entity_completion(&entities, "lume_soggiorno").is_none());
        assert!(entity_completion(&entities, "zzz").is_none());

        let light = entity("light.lume", "Lume", "off", None);
        assert_eq!(
            action_glyph(&light, ActionVerb::On),
            ("💡", GlyphTone::Active)
        );
        assert_eq!(
            action_glyph(&light, ActionVerb::Off),
            ("💡", GlyphTone::Inactive)
        );
        assert_eq!(
            action_completion(&entities, "lume_soggiorno", "").as_deref(),
            Some("on")
        );
        assert_eq!(
            action_completion(&entities, "lume_soggiorno", "t").as_deref(),
            Some("oggle")
        );
        assert_eq!(
            action_completion(&entities, "lume_soggiorno", "of").as_deref(),
            Some("f")
        );
        assert!(action_completion(&entities, "lume_soggiorno", "on").is_none());
        assert_eq!(
            action_completion(&entities, "automation.allarme", "tr").as_deref(),
            Some("igger")
        );
        assert!(action_completion(&entities, "sensor.temperatura", "").is_none());
    }

    #[test]
    fn service_responses_merge_state_without_losing_local_names_or_units() {
        let mut snapshot = vec![
            entity("light.lume", "Lume", "off", None),
            entity("sensor.temp", "Temperatura", "20", Some("°C")),
        ];
        let updates = vec![
            entity("light.lume", "light.lume", "on", None),
            entity("sensor.temp", "sensor.temp", "21.5", None),
            entity("switch.nuovo", "switch.nuovo", "on", None),
        ];
        merge_states(&mut snapshot, &updates);
        assert_eq!(snapshot[0].state, "on");
        assert_eq!(snapshot[0].name, "Lume");
        assert_eq!(snapshot[1].state, "21.5");
        assert_eq!(snapshot[1].name, "Temperatura");
        assert_eq!(snapshot[1].unit.as_deref(), Some("°C"));
        assert_eq!(snapshot[2].entity_id, "switch.nuovo");
    }

    #[test]
    fn recent_entities_are_validated_deduplicated_and_capped() {
        let mut recent = Vec::new();
        for index in 0..(MAX_RECENT + 4) {
            record_recent(&mut recent, &format!("light.luce_{index}"));
        }
        assert_eq!(recent.len(), MAX_RECENT);
        assert_eq!(recent[0], format!("light.luce_{}", MAX_RECENT + 3));
        record_recent(&mut recent, "light.luce_10");
        assert_eq!(recent[0], "light.luce_10");
        assert_eq!(recent.len(), MAX_RECENT);
        record_recent(&mut recent, "not an id");
        assert_eq!(recent[0], "light.luce_10");

        let json = recent_to_json(&recent);
        let loaded = recent_from_json(Some(&json));
        assert_eq!(loaded, recent);
        assert!(recent_from_json(Some("bad")).is_empty());
        assert!(recent_from_json(None).is_empty());
    }

    #[test]
    fn error_messages_are_specific() {
        assert!(error_message(&HaError::Http { status: 401 }).contains("Token"));
        assert!(error_message(&HaError::Http { status: 403 }).contains("proxy"));
        assert!(error_message(&HaError::Http { status: 404 }).contains("Endpoint"));
        assert!(error_message(&HaError::Network).contains("contattare"));
        assert!(error_message(&HaError::InvalidResponse).contains("non valida"));
    }

    #[cfg(windows)]
    fn serve(
        requests: usize,
        respond: impl Fn(&str) -> (u16, String) + Send + 'static,
    ) -> (String, std::thread::JoinHandle<Vec<String>>) {
        use std::{
            io::{Read, Write},
            net::TcpListener,
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for _ in 0..requests {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buffer = Vec::new();
                loop {
                    let mut chunk = [0u8; 4096];
                    let count = stream.read(&mut chunk).unwrap();
                    if count == 0 {
                        break;
                    }
                    buffer.extend_from_slice(&chunk[..count]);
                    if buffer.windows(4).any(|window| window == b"\r\n\r\n") {
                        break;
                    }
                }
                let request = String::from_utf8_lossy(&buffer).into_owned();
                let (status, body) = respond(&request);
                let reason = if (200..300).contains(&status) {
                    "OK"
                } else {
                    "Error"
                };
                let response = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(response.as_bytes()).unwrap();
                seen.push(request);
            }
            seen
        });
        (format!("http://{address}"), handle)
    }

    #[cfg(windows)]
    #[test]
    fn http_client_sends_the_bearer_token_and_parses_config() {
        let (url, handle) = serve(2, |request| {
            if request.starts_with("GET /api/ ") {
                (200, r#"{"message":"API running."}"#.into())
            } else {
                (
                    200,
                    r#"{"version":"2026.12.0","location_name":"Casa"}"#.into(),
                )
            }
        });
        let targets = vec![Endpoint {
            url: url.clone(),
            timeout: Duration::from_secs(2),
        }];
        let (info, used) = test_connection(&targets, "secret-token").unwrap();
        assert_eq!(
            info,
            ConnectionInfo {
                version: Some("2026.12.0".into()),
                location: Some("Casa".into()),
            }
        );
        assert_eq!(used, url);
        let requests = handle.join().unwrap();
        assert_eq!(requests.len(), 2);
        for request in &requests {
            assert!(
                request
                    .to_ascii_lowercase()
                    .contains("authorization: bearer secret-token")
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn connection_test_ignores_config_errors_and_falls_back_on_network_failure() {
        let (url, handle) = serve(2, |request| {
            if request.starts_with("GET /api/ ") {
                (200, r#"{"message":"API running."}"#.into())
            } else {
                (403, "forbidden".into())
            }
        });
        let targets = vec![Endpoint {
            url: url.clone(),
            timeout: Duration::from_secs(2),
        }];
        let (info, used) = test_connection(&targets, "token").unwrap();
        assert_eq!(info, ConnectionInfo::default());
        assert_eq!(used, url);
        handle.join().unwrap();

        let dead = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            format!("http://{}", listener.local_addr().unwrap())
        };
        let (url, handle) = serve(2, |request| {
            if request.starts_with("GET /api/ ") {
                (200, r#"{"message":"API running."}"#.into())
            } else {
                (403, "forbidden".into())
            }
        });
        let targets = vec![
            Endpoint {
                url: dead,
                timeout: Duration::from_millis(300),
            },
            Endpoint {
                url: url.clone(),
                timeout: Duration::from_secs(2),
            },
        ];
        let (_, used) = test_connection(&targets, "token").unwrap();
        assert_eq!(used, url);
        handle.join().unwrap();
    }
}
