use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// A key/value row in a Bruno file. Disabled rows are prefixed with ~ in the file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyValue {
    pub key: String,
    pub value: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// A @ prefixed variable: it lives only for this run instead of being persisted.
    #[serde(default)]
    pub local: bool,
    /// text or file for multipart fields.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
}

impl KeyValue {
    pub fn new(key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: value.into(),
            enabled: true,
            description: None,
            local: false,
            kind: None,
            content_type: None,
        }
    }
}

/// The content of an inactive body block kept verbatim from the .bru file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum BodyContent {
    /// A text block (json, text, xml, sparql).
    Text(String),
    /// A key/value block (form-urlencoded, multipart-form, file).
    Form(Vec<KeyValue>),
}

/// Whether a request is an ordinary HTTP request or a WebSocket one. The
/// `.bru` format marks WebSocket requests with `meta type: ws` and a `ws { }`
/// block in place of the method block; OpenCollection YAML uses
/// `info.type: websocket` and a `websocket` section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum RequestKind {
    #[default]
    Http,
    Ws,
}

impl RequestKind {
    pub const ALL: [RequestKind; 2] = [RequestKind::Http, RequestKind::Ws];

    /// The token used in the `meta` block and in OpenCollection's `info.type`.
    pub fn token(self) -> &'static str {
        match self {
            RequestKind::Http => "http",
            RequestKind::Ws => "ws",
        }
    }

    pub fn from_token(token: &str) -> RequestKind {
        match token {
            "ws" | "websocket" => RequestKind::Ws,
            _ => RequestKind::Http,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            RequestKind::Http => "Request",
            RequestKind::Ws => "WebSocket",
        }
    }
}

/// One saved message of a WebSocket request, stored as a `body:ws` block in
/// `.bru` files and as an entry of `websocket.message` in OpenCollection YAML.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct WsMessage {
    /// The display name in the request pane's message list.
    pub name: String,
    /// The payload type the official app offers: `json`, `xml` or `text`.
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub content: String,
    /// Whether this is the message the pane marks as the default to send.
    #[serde(default)]
    pub selected: bool,
}

impl WsMessage {
    pub fn new(name: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            kind: "json".to_string(),
            content: content.into(),
            selected: false,
        }
    }

    /// The label the message list shows; unnamed messages fall back to their
    /// content type.
    pub fn label(&self, index: usize) -> String {
        if self.name.trim().is_empty() {
            format!("message {}", index + 1)
        } else {
            self.name.clone()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum BodyKind {
    #[default]
    None,
    Json,
    Text,
    Xml,
    Sparql,
    FormUrlEncoded,
    MultipartForm,
    File,
}

impl BodyKind {
    pub const ALL: [BodyKind; 8] = [
        BodyKind::None,
        BodyKind::Json,
        BodyKind::Text,
        BodyKind::Xml,
        BodyKind::Sparql,
        BodyKind::FormUrlEncoded,
        BodyKind::MultipartForm,
        BodyKind::File,
    ];

    /// The token used in a body: line.
    pub fn token(self) -> &'static str {
        match self {
            BodyKind::None => "none",
            BodyKind::Json => "json",
            BodyKind::Text => "text",
            BodyKind::Xml => "xml",
            BodyKind::Sparql => "sparql",
            BodyKind::FormUrlEncoded => "form-urlencoded",
            BodyKind::MultipartForm => "multipart-form",
            BodyKind::File => "file",
        }
    }

    pub fn label(self) -> &'static str {
        // The names the official body mode selector shows.
        match self {
            BodyKind::None => "No Body",
            BodyKind::Json => "JSON",
            BodyKind::Text => "TEXT",
            BodyKind::Xml => "XML",
            BodyKind::Sparql => "SPARQL",
            BodyKind::FormUrlEncoded => "Form URL Encoded",
            BodyKind::MultipartForm => "Multipart Form",
            BodyKind::File => "File / Binary",
        }
    }

    pub fn from_token(token: &str) -> BodyKind {
        match token {
            "json" => BodyKind::Json,
            "text" => BodyKind::Text,
            "xml" => BodyKind::Xml,
            "sparql" => BodyKind::Sparql,
            "form-urlencoded" => BodyKind::FormUrlEncoded,
            "multipart-form" => BodyKind::MultipartForm,
            // GraphQL requests are no longer supported; their bodies open as
            // empty rather than failing the whole file.
            "graphql" => BodyKind::None,
            "file" => BodyKind::File,
            _ => BodyKind::None,
        }
    }

    pub fn is_form(self) -> bool {
        matches!(
            self,
            BodyKind::FormUrlEncoded | BodyKind::MultipartForm | BodyKind::File
        )
    }

    pub fn has_text(self) -> bool {
        matches!(
            self,
            BodyKind::Json | BodyKind::Text | BodyKind::Xml | BodyKind::Sparql
        )
    }
}

/// The authentication mode of a request, folder or collection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum AuthMode {
    #[default]
    None,
    Inherit,
    Basic,
    Bearer,
    ApiKey,
    Digest,
    OAuth2,
    AwsV4,
    Wsse,
    Ntlm,
    Oauth1,
    EdgeGrid,
}

impl AuthMode {
    /// Modes the Rust core can actually execute.
    pub const SUPPORTED_MODES: [AuthMode; 12] = [
        AuthMode::None,
        AuthMode::Inherit,
        AuthMode::Basic,
        AuthMode::Bearer,
        AuthMode::ApiKey,
        AuthMode::Digest,
        AuthMode::OAuth2,
        AuthMode::Oauth1,
        AuthMode::AwsV4,
        AuthMode::Wsse,
        AuthMode::Ntlm,
        AuthMode::EdgeGrid,
    ];

    pub fn token(self) -> &'static str {
        match self {
            AuthMode::None => "none",
            AuthMode::Inherit => "inherit",
            AuthMode::Basic => "basic",
            AuthMode::Bearer => "bearer",
            AuthMode::ApiKey => "apikey",
            AuthMode::Digest => "digest",
            AuthMode::OAuth2 => "oauth2",
            AuthMode::AwsV4 => "awsv4",
            AuthMode::Wsse => "wsse",
            AuthMode::Ntlm => "ntlm",
            AuthMode::Oauth1 => "oauth1",
            AuthMode::EdgeGrid => "akamai-edgegrid",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AuthMode::None => "No Auth",
            AuthMode::Inherit => "Inherit",
            AuthMode::Basic => "Basic Auth",
            AuthMode::Bearer => "Bearer Token",
            AuthMode::ApiKey => "API Key",
            AuthMode::Digest => "Digest Auth",
            AuthMode::OAuth2 => "OAuth 2.0",
            AuthMode::AwsV4 => "AWS Sig V4",
            AuthMode::Wsse => "WSSE Auth",
            AuthMode::Ntlm => "NTLM",
            AuthMode::Oauth1 => "OAuth 1.0",
            AuthMode::EdgeGrid => "Akamai EdgeGrid",
        }
    }

    /// The label the official auth mode menu shows, where it differs from the
    /// humanized label (`humanizeRequestAuthMode` vs the menu items).
    pub fn menu_label(self) -> &'static str {
        match self {
            AuthMode::AwsV4 => "AWS Sig v4",
            AuthMode::Ntlm => "NTLM Auth",
            _ => self.label(),
        }
    }

    pub fn from_token(token: &str) -> AuthMode {
        match token {
            "inherit" => AuthMode::Inherit,
            "basic" => AuthMode::Basic,
            "bearer" => AuthMode::Bearer,
            "apikey" => AuthMode::ApiKey,
            "digest" => AuthMode::Digest,
            "oauth2" => AuthMode::OAuth2,
            "awsv4" => AuthMode::AwsV4,
            "wsse" => AuthMode::Wsse,
            "ntlm" => AuthMode::Ntlm,
            "oauth1" => AuthMode::Oauth1,
            "akamai-edgegrid" | "edgegrid" => AuthMode::EdgeGrid,
            _ => AuthMode::None,
        }
    }

    /// The field keys each mode uses inside its `auth:{mode}` block, in the
    /// official `.bru` spellings (oauth1 is snake_case, awsv4 and edgegrid
    /// are camelCase, matching upstream `bruToJson.js`). The editor prunes
    /// foreign keys on a mode switch, so one mode's credentials never leak
    /// into another mode's block.
    pub fn bru_field_keys(self) -> &'static [&'static str] {
        match self {
            AuthMode::None | AuthMode::Inherit => &[],
            AuthMode::Basic | AuthMode::Digest | AuthMode::Wsse => &["username", "password"],
            AuthMode::Bearer => &["token"],
            AuthMode::ApiKey => &["key", "value", "placement"],
            AuthMode::Ntlm => &["username", "password", "domain"],
            AuthMode::Oauth1 => &[
                "consumer_key",
                "consumer_secret",
                "access_token",
                "token_secret",
                "callback_url",
                "verifier",
                "signature_method",
                "private_key",
                "privateKeyType",
                "add_params_to",
                "placement",
                "realm",
                "nonce",
                "timestamp",
                "version",
                "include_body_hash",
            ],
            AuthMode::OAuth2 => &[
                "grant_type",
                "callback_url",
                "authorization_url",
                "access_token_url",
                "refresh_token_url",
                "client_id",
                "client_secret",
                "scope",
                "state",
                "pkce",
                "username",
                "password",
                "credentials_placement",
                "credentials_id",
                "token_source",
                "token_placement",
                "token_header_prefix",
                "token_query_key",
                "auto_fetch_token",
                "auto_refresh_token",
            ],
            AuthMode::AwsV4 => &[
                "accessKeyId",
                "secretAccessKey",
                "sessionToken",
                "service",
                "region",
                "profileName",
            ],
            AuthMode::EdgeGrid => &[
                "clientToken",
                "accessToken",
                "clientSecret",
                "nonce",
                "timestamp",
                "baseURL",
                "headersToSign",
                "maxBodySize",
            ],
        }
    }

    /// Keeps only the fields of this mode with actual values, as the
    /// official app replaces the auth block on a mode switch: credentials
    /// of the previous mode never reach the new mode's block in the file.
    pub fn prune_fields(self, fields: &mut Vec<crate::model::KeyValue>) {
        let known = self.bru_field_keys();
        fields.retain(|field| known.contains(&field.key.as_str()) && !field.value.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pruning_keeps_only_values_of_the_selected_mode() {
        let mut fields = vec![
            KeyValue::new("username", "u"),
            KeyValue::new("password", "p"),
            KeyValue::new("token", "t"),
            KeyValue::new("consumer_key", "ck"),
        ];
        AuthMode::Bearer.prune_fields(&mut fields);
        assert_eq!(fields.len(), 1);
        assert_eq!(fields[0].key, "token");

        // Empty values are placeholders from the editor, never data.
        let mut blank = vec![KeyValue::new("token", ""), KeyValue::new("username", "u")];
        AuthMode::Bearer.prune_fields(&mut blank);
        assert!(blank.is_empty());

        // None and Inherit have no fields of their own.
        let mut filled = vec![KeyValue::new("token", "t")];
        AuthMode::None.prune_fields(&mut filled);
        assert!(filled.is_empty());
    }

    #[test]
    fn oauth1_uses_the_official_dot_bru_spellings() {
        let keys = AuthMode::Oauth1.bru_field_keys();
        for key in [
            "consumer_key",
            "token_secret",
            "signature_method",
            "add_params_to",
        ] {
            assert!(keys.contains(&key), "missing {key}");
        }
        // The other schemes keep the official camelCase or lowercase keys.
        assert!(AuthMode::AwsV4.bru_field_keys().contains(&"accessKeyId"));
        assert!(AuthMode::Basic.bru_field_keys().contains(&"username"));
    }
}

/// A parsed .bru request. The same model is used by the app and the CLI.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Request {
    pub name: String,
    #[serde(default)]
    pub seq: Option<i64>,
    /// Whether this is an HTTP or a WebSocket request.
    #[serde(default)]
    pub kind: RequestKind,
    #[serde(default)]
    pub method: String,
    #[serde(default)]
    pub url: String,
    /// The saved messages of a WebSocket request, in file order.
    #[serde(default)]
    pub ws_messages: Vec<WsMessage>,
    #[serde(default)]
    pub body_kind: BodyKind,
    #[serde(default)]
    pub body_text: String,
    #[serde(default)]
    pub body_form: Vec<KeyValue>,
    #[serde(default)]
    pub auth_mode: AuthMode,
    #[serde(default)]
    pub auth_fields: Vec<KeyValue>,
    #[serde(default)]
    pub query: Vec<KeyValue>,
    #[serde(default)]
    pub path_params: Vec<KeyValue>,
    #[serde(default)]
    pub headers: Vec<KeyValue>,
    #[serde(default)]
    pub vars_pre: Vec<KeyValue>,
    #[serde(default)]
    pub vars_post: Vec<KeyValue>,
    #[serde(default)]
    pub asserts: Vec<KeyValue>,
    #[serde(default)]
    pub script_pre: String,
    #[serde(default)]
    pub script_post: String,
    #[serde(default)]
    pub tests: String,
    #[serde(default)]
    pub docs: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
    /// `settings.timeout` written as `inherit` in the official formats: the
    /// request follows the Preferences timeout instead of carrying a number.
    #[serde(default)]
    pub timeout_inherit: bool,
    /// The WebSocket keep-alive interval in milliseconds: the session pings
    /// the server this often. None or 0 disables it.
    #[serde(default)]
    pub keep_alive_ms: Option<u64>,
    /// Maximum redirects to follow; None uses the built-in default of 5.
    #[serde(default)]
    pub max_redirects: Option<u32>,
    #[serde(default)]
    pub follow_redirects: Option<bool>,
    #[serde(default)]
    pub verify_tls: Option<bool>,
    #[serde(default)]
    pub encode_url: Option<bool>,
    /// Whether an Authorization header is forwarded across a cross-origin
    /// redirect; None or true forwards it, as in the official app.
    #[serde(default)]
    pub forward_authorization_header: Option<bool>,
    /// Default headers (such as User-Agent or Accept) the request leaves off
    /// the wire; `Host` is never omitted and explicit headers always win.
    #[serde(default)]
    pub omit_headers: Vec<String>,
    /// Auth blocks from the .bru file other than the active one, kept
    /// verbatim (token + fields) so a save never drops the data that other
    /// tools wrote. The active block lives in auth_mode/auth_fields.
    #[serde(default)]
    pub extra_auth: Vec<(String, Vec<KeyValue>)>,
    /// Body blocks other than the active one, kept verbatim. The .bru format
    /// stores every body type alongside the selector in the method block.
    #[serde(default)]
    pub extra_bodies: Vec<(String, BodyContent)>,
    /// The original OpenCollection YAML document, when this request came from
    /// a `.yml`/`.yaml` file. Saving merges into it so fields this app does not
    /// model survive a round trip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra_yml: Option<serde_yaml::Value>,
    /// Saved request/response examples, stored as `example { }` blocks in the
    /// same `.bru` file, as in the official app.
    #[serde(default)]
    pub examples: Vec<RequestExample>,
}

/// One saved example: a named snapshot of a request and its response, kept
/// inside the request's own `.bru` file. Examples have no seq, settings,
/// tags, scripts or assertions.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RequestExample {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default)]
    pub request: ExampleRequest,
    #[serde(default)]
    pub response: ExampleResponse,
}

/// The request half of an example: url, method, headers, query and body.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ExampleRequest {
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub method: String,
    /// The body token (`json`, `text`, `xml`, `form-urlencoded`, ...), as in
    /// the example's `mode` entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(default)]
    pub query: Vec<KeyValue>,
    #[serde(default)]
    pub path: Vec<KeyValue>,
    #[serde(default)]
    pub headers: Vec<KeyValue>,
    /// The body of a text mode (`body:json: { ... }`), verbatim.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_text: Option<String>,
    /// The rows of a form mode (`body:form-urlencoded { ... }`).
    #[serde(default)]
    pub body_form: Vec<KeyValue>,
}

/// The response half of an example: status, headers and a typed body.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ExampleResponse {
    #[serde(default)]
    pub status: u16,
    #[serde(default)]
    pub status_text: String,
    #[serde(default)]
    pub headers: Vec<KeyValue>,
    /// The body type label (`json`, `text`, `xml`, ...).
    #[serde(default)]
    pub body_type: String,
    #[serde(default)]
    pub body: String,
}

impl Request {
    pub fn new(name: impl Into<String>, method: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            method: method.into().to_uppercase(),
            url: String::new(),
            auth_mode: AuthMode::None,
            // Official `DEFAULT_HTTP_ITEM_SETTINGS` for a newly created
            // request: URL encoding on, Authorization not forwarded across
            // origins.
            encode_url: Some(true),
            forward_authorization_header: Some(false),
            ..Self::default()
        }
    }

    /// A new WebSocket request. The official app badges it with `WS` rather
    /// than an HTTP method, so the method field carries that label.
    pub fn new_websocket(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            kind: RequestKind::Ws,
            method: "WS".to_string(),
            url: String::new(),
            auth_mode: AuthMode::Inherit,
            ..Self::default()
        }
    }

    pub fn is_websocket(&self) -> bool {
        self.kind == RequestKind::Ws
    }

    pub fn auth_field(&self, key: &str) -> String {
        self.auth_fields
            .iter()
            .find(|f| f.key.eq_ignore_ascii_case(key))
            .map(|f| f.value.clone())
            .unwrap_or_default()
    }

    pub fn set_auth_field(&mut self, key: &str, value: impl Into<String>) {
        let value = value.into();
        if let Some(field) = self
            .auth_fields
            .iter_mut()
            .find(|f| f.key.eq_ignore_ascii_case(key))
        {
            field.value = value;
        } else {
            self.auth_fields.push(KeyValue::new(key, value));
        }
    }
}

/// Headers, auth, variables and scripts inherited by every request below a folder or collection.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RequestDefaults {
    pub name: String,
    pub seq: Option<i64>,
    pub headers: Vec<KeyValue>,
    pub auth_mode: AuthMode,
    pub auth_fields: Vec<KeyValue>,
    /// Inactive auth blocks kept verbatim, as in [Request::extra_auth].
    pub extra_auth: Vec<(String, Vec<KeyValue>)>,
    pub vars_pre: Vec<KeyValue>,
    pub vars_post: Vec<KeyValue>,
    pub asserts: Vec<KeyValue>,
    /// Tags from the `meta` block; requests inherit them from their folders.
    #[serde(default)]
    pub tags: Vec<String>,
    pub script_pre: String,
    pub script_post: String,
    pub tests: String,
    pub docs: String,
    /// The original `folder.yml`/`opencollection.yml` document, as in
    /// [Request::extra_yml].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra_yml: Option<serde_yaml::Value>,
}

impl RequestDefaults {
    pub fn auth_field(&self, key: &str) -> String {
        self.auth_fields
            .iter()
            .find(|f| f.key.eq_ignore_ascii_case(key))
            .map(|f| f.value.clone())
            .unwrap_or_default()
    }

    pub fn set_auth_field(&mut self, key: &str, value: impl Into<String>) {
        let value = value.into();
        if let Some(field) = self
            .auth_fields
            .iter_mut()
            .find(|f| f.key.eq_ignore_ascii_case(key))
        {
            field.value = value;
        } else {
            self.auth_fields.push(KeyValue::new(key, value));
        }
    }

    pub fn is_empty(&self) -> bool {
        self.headers.is_empty()
            && self.auth_mode == AuthMode::None
            && self.auth_fields.is_empty()
            && self.vars_pre.is_empty()
            && self.vars_post.is_empty()
            && self.asserts.is_empty()
            && self.script_pre.is_empty()
            && self.script_post.is_empty()
            && self.tests.is_empty()
    }
}

/// One `httpVersion` setting of the official `requestSettings` block. The
/// values match the OpenCollection schema: `auto`, `1.1` or `2` (older
/// APICat builds wrote `http1`/`http2`; normalization accepts both).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HttpSettings {
    #[serde(
        rename = "httpVersion",
        alias = "version",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub version: Option<String>,
}

/// The official `requestSettings` block of bruno.json: an HTTP version per
/// request type. An absent, `inherit` or invalid value resolves to the
/// application preference.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RequestSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http: Option<HttpSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graphql: Option<HttpSettings>,
    #[serde(default, flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// Normalizes an HTTP version setting to the official OpenCollection modes
/// (`auto`, `1.1`, `2`). Legacy APICat values (`http1`, `http2`) and
/// `inherit`/blank resolve to `None`, meaning "inherit".
pub fn normalize_http_version(value: &str) -> Option<&'static str> {
    match value.trim().to_ascii_lowercase().as_str() {
        "auto" => Some("auto"),
        "1.1" | "http1" | "http/1.1" | "http/1" => Some("1.1"),
        "2" | "http2" | "http/2" => Some("2"),
        _ => None,
    }
}

impl CollectionConfig {
    /// The collection's HTTP version setting, preferring the official
    /// `requestSettings.http.httpVersion` over the legacy `http.version`
    /// field, normalized to `auto` / `1.1` / `2`.
    pub fn http_version(&self) -> Option<&'static str> {
        self.request_settings
            .as_ref()
            .and_then(|settings| settings.http.as_ref())
            .and_then(|http| http.version.as_deref())
            .and_then(normalize_http_version)
            .or_else(|| {
                self.http
                    .as_ref()
                    .and_then(|http| http.version.as_deref())
                    .and_then(normalize_http_version)
            })
    }

    /// Rewrites the configuration into the official bruno.json shape: the
    /// HTTP version lives in `requestSettings.http.httpVersion` (or is
    /// omitted for inherit), the legacy `http` field is dropped and
    /// non-official spellings (`http1`, `http2`) are normalized.
    pub fn normalized(mut self) -> Self {
        let effective = self.http_version().map(str::to_string);
        let mut settings = self.request_settings.take().unwrap_or_default();
        if let Some(graphql) = settings.graphql.take() {
            let normalized = graphql
                .version
                .as_deref()
                .and_then(normalize_http_version)
                .map(str::to_string);
            settings.graphql = normalized.map(|version| HttpSettings {
                version: Some(version),
            });
        }
        settings.http = effective.map(|version| HttpSettings {
            version: Some(version),
        });
        self.request_settings =
            if settings.http.is_none() && settings.graphql.is_none() && settings.extra.is_empty() {
                None
            } else {
                Some(settings)
            };
        self.http = None;
        self
    }
}

/// bruno.json. Unknown fields are preserved so opening and saving keeps generator metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CollectionConfig {
    #[serde(default = "default_version")]
    pub version: String,
    #[serde(default)]
    pub name: String,
    #[serde(rename = "type", default = "default_collection_type")]
    pub kind: String,
    /// The official `requestSettings` block: `{ "http": { "httpVersion": "auto" | "1.1" | "2" } }`.
    #[serde(
        rename = "requestSettings",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub request_settings: Option<RequestSettings>,
    /// Legacy APICat field `{ "version": "http1" | "http2" }`; read for
    /// backwards compatibility, migrated into `requestSettings` on save.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http: Option<HttpSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy: Option<ProxyConfig>,
    #[serde(
        rename = "clientCertificates",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub client_certificates: Option<ClientCertificateSettings>,
    #[serde(default, flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// Collection-level proxy settings, stored as `proxy` in bruno.json.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProxyConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_proxy_protocol")]
    pub protocol: String,
    #[serde(default)]
    pub hostname: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(default)]
    pub auth: ProxyAuth,
    #[serde(rename = "bypassProxy", default)]
    pub bypass_proxy: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProxyAuth {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
}

/// Collection-level client certificates, stored as `clientCertificates` in bruno.json.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientCertificateSettings {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub certs: Vec<ClientCertificate>,
}

impl Default for ClientCertificateSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            certs: Vec::new(),
        }
    }
}

/// One host -> certificate binding. `type` is `cert` (PEM certificate + key) or `pfx`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientCertificate {
    #[serde(default)]
    pub domain: String,
    #[serde(rename = "type", default = "default_cert_type")]
    pub kind: String,
    #[serde(rename = "certFilePath", default)]
    pub cert_file_path: String,
    #[serde(rename = "keyFilePath", default)]
    pub key_file_path: String,
    #[serde(rename = "pfxFilePath", default)]
    pub pfx_file_path: String,
    #[serde(default)]
    pub passphrase: String,
}

fn default_version() -> String {
    "1".to_string()
}

fn default_collection_type() -> String {
    "collection".to_string()
}

fn default_proxy_protocol() -> String {
    "http".to_string()
}

fn default_cert_type() -> String {
    "cert".to_string()
}

fn default_true() -> bool {
    true
}

impl Default for ProxyConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            protocol: default_proxy_protocol(),
            hostname: String::new(),
            port: None,
            auth: ProxyAuth::default(),
            bypass_proxy: String::new(),
        }
    }
}

impl Default for CollectionConfig {
    fn default() -> Self {
        Self {
            version: default_version(),
            name: String::new(),
            kind: default_collection_type(),
            request_settings: None,
            http: None,
            proxy: None,
            client_certificates: None,
            extra: serde_json::Map::new(),
        }
    }
}

/// One entry of an environment's `vars:secret` list: a variable whose value
/// the official app masks. The value itself lives in the `vars` section like
/// any other variable; the list only marks which names are secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecretVar {
    pub name: String,
    #[serde(default)]
    pub enabled: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Environment {
    pub name: String,
    #[serde(skip)]
    pub path: PathBuf,
    #[serde(default)]
    pub vars: Vec<KeyValue>,
    #[serde(default)]
    pub secrets: Vec<SecretVar>,
    /// The original environment `.yml` document, as in [Request::extra_yml].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra_yml: Option<serde_yaml::Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemKind {
    Folder,
    Request,
}

#[derive(Debug, Clone)]
pub struct Item {
    pub name: String,
    pub path: PathBuf,
    pub seq: Option<i64>,
    pub kind: ItemKind,
    pub defaults: RequestDefaults,
    pub request: Option<Request>,
    pub children: Vec<Item>,
}

impl Item {
    pub fn is_folder(&self) -> bool {
        self.kind == ItemKind::Folder
    }

    pub fn find(&self, path: &std::path::Path) -> Option<&Item> {
        if self.path == path {
            return Some(self);
        }
        for child in &self.children {
            if let Some(found) = child.find(path) {
                return Some(found);
            }
        }
        None
    }

    pub fn find_mut(&mut self, path: &std::path::Path) -> Option<&mut Item> {
        if self.path == path {
            return Some(self);
        }
        for child in &mut self.children {
            if let Some(found) = child.find_mut(path) {
                return Some(found);
            }
        }
        None
    }
}

#[derive(Debug, Clone)]
pub struct Collection {
    pub root: PathBuf,
    pub config: CollectionConfig,
    pub defaults: RequestDefaults,
    pub items: Vec<Item>,
    pub environments: Vec<Environment>,
}

impl Collection {
    pub fn name(&self) -> &str {
        if self.config.name.is_empty() {
            self.root
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Collection")
        } else {
            &self.config.name
        }
    }

    pub fn find(&self, path: &std::path::Path) -> Option<&Item> {
        for item in &self.items {
            if let Some(found) = item.find(path) {
                return Some(found);
            }
        }
        None
    }

    pub fn find_mut(&mut self, path: &std::path::Path) -> Option<&mut Item> {
        for item in &mut self.items {
            if let Some(found) = item.find_mut(path) {
                return Some(found);
            }
        }
        None
    }

    pub fn environment(&self, name: &str) -> Option<&Environment> {
        self.environments.iter().find(|e| e.name == name)
    }

    /// The defaults a request or folder inherits: those of the folders above
    /// it, from the collection root down to its parent folder.
    ///
    /// The item's own defaults are not in the chain — an item never inherits
    /// from itself, and a request's own (usually empty) defaults would
    /// otherwise shadow the folder's auth.
    pub fn defaults_for(&self, path: &std::path::Path) -> Vec<&RequestDefaults> {
        fn walk<'a>(
            items: &'a [Item],
            path: &std::path::Path,
            chain: &mut Vec<&'a RequestDefaults>,
        ) -> bool {
            for item in items {
                if item.path == path {
                    return true;
                }
                if item.is_folder() {
                    let len = chain.len();
                    chain.push(&item.defaults);
                    if walk(&item.children, path, chain) {
                        return true;
                    }
                    chain.truncate(len);
                }
            }
            false
        }

        let mut chain = Vec::new();
        walk(&self.items, path, &mut chain);
        chain
    }
}
