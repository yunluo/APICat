//! Variable scopes and {{variable}} interpolation.

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

use chrono::Utc;
use uuid::Uuid;

use crate::model::KeyValue;

/// The pairs of the collection's `.env*` files, consulted before the real
/// process environment when `{{process.env.NAME}}` is resolved. The desktop
/// app fills this when a collection opens.
static DOTENV: OnceLock<RwLock<HashMap<String, String>>> = OnceLock::new();

/// Replaces the `.env` pairs behind `{{process.env.NAME}}`.
pub fn set_dotenv(values: HashMap<String, String>) {
    let cell = DOTENV.get_or_init(|| RwLock::new(HashMap::new()));
    if let Ok(mut slot) = cell.write() {
        *slot = values;
    }
}

fn dotenv_value(key: &str) -> Option<String> {
    let cell = DOTENV.get_or_init(|| RwLock::new(HashMap::new()));
    cell.read().ok().and_then(|slot| slot.get(key).cloned())
}

/// A copy of the `.env` pairs, for consumers that need the whole set — the
/// script runtime's `process.env`, so scripts and interpolation share one
/// source instead of re-reading the files per script.
pub fn dotenv_snapshot() -> HashMap<String, String> {
    let cell = DOTENV.get_or_init(|| RwLock::new(HashMap::new()));
    cell.read().map(|slot| slot.clone()).unwrap_or_default()
}

#[derive(Debug, Clone, Default)]
pub struct Vars {
    values: HashMap<String, String>,
}

impl Vars {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, key: impl Into<String>, value: impl Into<String>) {
        self.values.insert(key.into(), value.into());
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(String::as_str)
    }

    pub fn remove(&mut self, key: &str) {
        self.values.remove(key);
    }

    pub fn contains(&self, key: &str) -> bool {
        self.values.contains_key(key)
    }

    pub fn merge_kv(&mut self, rows: &[KeyValue]) {
        for row in rows {
            if row.enabled && !row.key.is_empty() {
                self.insert(row.key.clone(), row.value.clone());
            }
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &String)> {
        self.values.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    fn resolve_one(&self, name: &str) -> Option<String> {
        let name = name.trim();
        if let Some(env_name) = name.strip_prefix("process.env.") {
            return dotenv_value(env_name).or_else(|| std::env::var(env_name).ok());
        }
        if let Some(value) = self.values.get(name) {
            return Some(value.clone());
        }
        // A value set by a script as an object is kept as JSON text; navigate
        // its members with the official lodash-style dot/bracket paths.
        let mut boundaries: Vec<usize> = name
            .char_indices()
            .filter(|(_, ch)| *ch == '.' || *ch == '[')
            .map(|(index, _)| index)
            .collect();
        boundaries.sort_unstable_by(|a, b| b.cmp(a));
        for boundary in boundaries {
            let base = &name[..boundary];
            let Some(stored) = self.values.get(base) else {
                continue;
            };
            let Ok(parsed) = serde_json::from_str::<serde_json::Value>(stored) else {
                continue;
            };
            let rest = name[boundary..].trim_start_matches('.');
            let path = split_json_path(rest);
            if path.is_empty() {
                continue;
            }
            let refs: Vec<&str> = path.iter().map(String::as_str).collect();
            if let Some(value) = json_path(&parsed, &refs) {
                return Some(value_to_string(value));
            }
        }
        builtin(name)
    }
}

fn rand() -> u128 {
    Uuid::new_v4().as_u128()
}

fn pick<'a>(items: &'a [&'a str], seed: u128) -> &'a str {
    items[(seed % items.len() as u128) as usize]
}

fn random_hex(len: usize) -> String {
    let mut text = String::with_capacity(64);
    while text.len() < len {
        text.push_str(&Uuid::new_v4().simple().to_string());
    }
    text.truncate(len);
    text
}

fn random_chars(len: usize, alphabet: &[u8]) -> String {
    let mut seed = rand();
    let mut out = String::with_capacity(len);
    for _ in 0..len {
        out.push(alphabet[(seed % alphabet.len() as u128) as usize] as char);
        seed /= alphabet.len() as u128;
        if seed == 0 {
            seed = rand();
        }
    }
    out
}

const FIRST_NAMES: &[&str] = &[
    "Alex", "Jordan", "Taylor", "Morgan", "Casey", "Riley", "Jamie", "Avery", "Quinn", "Skyler",
];
const LAST_NAMES: &[&str] = &[
    "Smith", "Johnson", "Brown", "Taylor", "Miller", "Wilson", "Moore", "Clark", "Hall", "Young",
];
const CITIES: &[&str] = &[
    "Shanghai", "Beijing", "Tokyo", "London", "Paris", "Berlin", "Sydney", "Toronto", "Seattle",
    "Austin",
];
const COUNTRIES: &[&str] = &[
    "China",
    "Japan",
    "France",
    "Germany",
    "Canada",
    "Australia",
    "Brazil",
    "India",
    "Italy",
    "Spain",
];
const COUNTRY_CODES: &[&str] = &["CN", "JP", "FR", "DE", "CA", "AU", "BR", "IN", "IT", "ES"];
const CURRENCY_CODES: &[&str] = &["USD", "EUR", "CNY", "JPY", "GBP", "AUD", "CAD", "CHF"];
const WEEKDAYS: &[&str] = &[
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
const MONTHS: &[&str] = &[
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const COLORS: &[&str] = &[
    "red", "green", "blue", "yellow", "purple", "orange", "pink", "cyan", "teal", "gray",
];
const LOREM_WORDS: &[&str] = &[
    "lorem",
    "ipsum",
    "dolor",
    "sit",
    "amet",
    "consectetur",
    "adipiscing",
    "elit",
    "sed",
    "do",
    "eiusmod",
    "tempor",
    "incididunt",
    "ut",
    "labore",
    "et",
    "dolore",
    "magna",
    "aliqua",
];
const DOMAIN_SUFFIXES: &[&str] = &["com", "net", "org", "io", "dev", "example"];
const FILE_EXTS: &[&str] = &["txt", "json", "xml", "csv", "png", "pdf", "md", "log"];
const MIME_TYPES: &[&str] = &[
    "application/json",
    "application/xml",
    "text/plain",
    "text/html",
    "image/png",
    "image/jpeg",
];

fn builtin(name: &str) -> Option<String> {
    let seed = rand();
    let value = match name {
        "$timestamp" => Utc::now().timestamp().to_string(),
        "$isoTimestamp" => Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        "$localTimestamp" => Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        "$guid" | "$randomUUID" => Uuid::new_v4().to_string(),
        "$randomNanoId" => random_chars(
            21,
            b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz_-",
        ),
        "$randomAlphaNumeric" => random_chars(1, b"abcdefghijklmnopqrstuvwxyz0123456789"),
        "$randomBoolean" => {
            if seed % 2 == 0 {
                "true".to_string()
            } else {
                "false".to_string()
            }
        }
        "$randomInt" => (seed % 1001).to_string(),
        "$randomString" => {
            let id = Uuid::new_v4().simple().to_string();
            id[..10].to_string()
        }
        "$randomColor" => pick(COLORS, seed).to_string(),
        "$randomHexColor" => format!("#{:06x}", (seed & 0xff_ffff) as u32),
        "$randomAbbreviation" => random_chars(3, b"ABCDEFGHIJKLMNOPQRSTUVWXYZ"),
        "$randomIP" | "$randomIPV4" => format!(
            "{}.{}.{}.{}",
            seed % 254 + 1,
            (seed >> 8) % 256,
            (seed >> 16) % 256,
            (seed >> 24) % 254 + 1
        ),
        "$randomIPV6" => format!(
            "{:x}:{:x}:{:x}:{:x}:{:x}:{:x}:{:x}:{:x}",
            seed & 0xffff,
            (seed >> 16) & 0xffff,
            (seed >> 32) & 0xffff,
            (seed >> 48) & 0xffff,
            rand() & 0xffff,
            rand() & 0xffff,
            rand() & 0xffff,
            rand() & 0xffff
        ),
        "$randomMACAddress" => {
            let hex = random_hex(12);
            (0..6)
                .map(|index| &hex[index * 2..index * 2 + 2])
                .collect::<Vec<_>>()
                .join(":")
        }
        "$randomPassword" => random_chars(12, b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789"),
        "$randomLocale" => random_chars(2, b"ABCDEFGHIJKLMNOPQRSTUVWXYZ"),
        "$randomUserAgent" => format!(
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/{}.0.0.0 Safari/537.36",
            100 + seed % 30
        ),
        "$randomProtocol" => {
            if seed % 2 == 0 {
                "https".to_string()
            } else {
                "http".to_string()
            }
        }
        "$randomSemver" => format!("{}.{}.{}", seed % 10, (seed >> 8) % 20, (seed >> 16) % 50),
        "$randomFirstName" => pick(FIRST_NAMES, seed).to_string(),
        "$randomLastName" => pick(LAST_NAMES, seed).to_string(),
        "$randomFullName" => format!(
            "{} {}",
            pick(FIRST_NAMES, seed),
            pick(LAST_NAMES, seed >> 8)
        ),
        "$randomNamePrefix" => pick(&["Mr.", "Ms.", "Dr.", "Prof."], seed).to_string(),
        "$randomNameSuffix" => pick(&["Jr.", "Sr.", "II", "III"], seed).to_string(),
        "$randomJobArea" => pick(&["Engineering", "Marketing", "Sales", "Operations"], seed).to_string(),
        "$randomJobDescriptor" => pick(&["Senior", "Lead", "Principal", "Global"], seed).to_string(),
        "$randomJobTitle" => pick(
            &["Software Engineer", "Product Manager", "Designer", "Data Analyst"],
            seed,
        )
        .to_string(),
        "$randomJobType" => pick(&["Manager", "Specialist", "Coordinator", "Director"], seed).to_string(),
        "$randomPhoneNumber" => format!(
            "555-{:04}",
            seed % 10_000
        ),
        "$randomPhoneNumberExt" => format!("555-{:04} x{:03}", seed % 10_000, (seed >> 8) % 1000),
        "$randomCity" => pick(CITIES, seed).to_string(),
        "$randomStreetName" => pick(
            &["Main", "Oak", "Maple", "Cedar", "Pine", "Lake", "Hill", "Park"],
            seed,
        )
        .to_string(),
        "$randomStreetAddress" => format!("{} {} Street", seed % 9999 + 1, pick(&["Main", "Oak", "Maple", "Cedar"], seed >> 8)),
        "$randomCountry" => pick(COUNTRIES, seed).to_string(),
        "$randomCountryCode" => pick(COUNTRY_CODES, seed).to_string(),
        "$randomLatitude" => format!("{:.6}", ((seed % 18000) as f64 / 100.0) - 90.0),
        "$randomLongitude" => format!("{:.6}", ((seed % 36000) as f64 / 100.0) - 180.0),
        "$randomAvatarImage" => format!("https://picsum.photos/seed/{}/128/128", seed % 1000),
        "$randomImageUrl" => format!("https://picsum.photos/seed/{}/640/480", seed % 1000),
        "$randomAbstractImage" => format!("https://picsum.photos/seed/abstract{}/640/480", seed % 1000),
        "$randomAnimalsImage" => format!("https://picsum.photos/seed/animals{}/640/480", seed % 1000),
        "$randomBusinessImage" => format!("https://picsum.photos/seed/business{}/640/480", seed % 1000),
        "$randomCatsImage" => format!("https://picsum.photos/seed/cats{}/640/480", seed % 1000),
        "$randomCityImage" => format!("https://picsum.photos/seed/city{}/640/480", seed % 1000),
        "$randomFoodImage" => format!("https://picsum.photos/seed/food{}/640/480", seed % 1000),
        "$randomNightlifeImage" => format!("https://picsum.photos/seed/nightlife{}/640/480", seed % 1000),
        "$randomFashionImage" => format!("https://picsum.photos/seed/fashion{}/640/480", seed % 1000),
        "$randomPeopleImage" => format!("https://picsum.photos/seed/people{}/640/480", seed % 1000),
        "$randomNatureImage" => format!("https://picsum.photos/seed/nature{}/640/480", seed % 1000),
        "$randomSportsImage" => format!("https://picsum.photos/seed/sports{}/640/480", seed % 1000),
        "$randomTransportImage" => format!("https://picsum.photos/seed/transport{}/640/480", seed % 1000),
        "$randomImageDataUri" => "data:image/png;base64,iVBORw0KGgo=".to_string(),
        "$randomBankAccount" => random_chars(10, b"0123456789"),
        "$randomBankAccountName" => format!("{} {}", pick(FIRST_NAMES, seed), pick(LAST_NAMES, seed >> 8)),
        "$randomCreditCardMask" => format!("**** **** **** {:04}", seed % 10_000),
        "$randomBankAccountBic" => format!("{bank}US33", bank = random_chars(4, b"ABCDEFGHIJKLMNOPQRSTUVWXYZ")),
        "$randomBankAccountIban" => format!("CN{:018}", seed % 1_000_000_000_000_000_000),
        "$randomCurrencyCode" => pick(CURRENCY_CODES, seed).to_string(),
        "$randomCurrencyName" => pick(&["US Dollar", "Euro", "Chinese Yuan", "Japanese Yen"], seed).to_string(),
        "$randomCurrencySymbol" => pick(&["$", "€", "¥", "£"], seed).to_string(),
        "$randomBitcoin" => format!("1{:030}", random_chars(30, b"0123456789abcdef")),
        "$randomTransactionType" => pick(
            &["payment", "invoice", "transfer", "deposit", "withdrawal"],
            seed,
        )
        .to_string(),
        "$randomCompanyName" => format!(
            "{} {}",
            pick(&["Acme", "Globex", "Initech", "Umbrella", "Stark", "Wayne"], seed),
            pick(&["Labs", "Systems", "Group", "Holdings"], seed >> 8)
        ),
        "$randomCompanySuffix" => pick(&["Inc.", "LLC", "Ltd.", "Corp."], seed).to_string(),
        "$randomBs" => format!(
            "{} {} {}",
            pick(&["implement", "leverage", "integrate", "streamline"], seed),
            pick(&["mission-critical", "holistic", "scalable", "seamless"], seed >> 8),
            pick(&["platforms", "solutions", "synergies", "workflows"], seed >> 16)
        ),
        "$randomBsAdjective" => {
            pick(&["mission-critical", "holistic", "scalable", "seamless"], seed).to_string()
        }
        "$randomBsBuzz" => {
            pick(&["implement", "leverage", "integrate", "streamline"], seed).to_string()
        }
        "$randomBsNoun" => pick(&["platforms", "solutions", "synergies", "workflows"], seed).to_string(),
        "$randomCatchPhrase" => format!(
            "{} {} {}",
            pick(&["Adaptive", "Robust", "Integrated", "User-centric"], seed),
            pick(&["24/7", "real-time", "distributed", "global"], seed >> 8),
            pick(&["architecture", "interface", "framework", "system"], seed >> 16)
        ),
        "$randomCatchPhraseAdjective" => {
            pick(&["Adaptive", "Robust", "Integrated", "User-centric"], seed).to_string()
        }
        "$randomCatchPhraseDescriptor" => {
            pick(&["24/7", "real-time", "distributed", "global"], seed).to_string()
        }
        "$randomCatchPhraseNoun" => {
            pick(&["architecture", "interface", "framework", "system"], seed).to_string()
        }
        "$randomDatabaseColumn" => pick(&["id", "name", "email", "created_at", "updated_at"], seed).to_string(),
        "$randomDatabaseType" => pick(&["varchar", "int", "boolean", "timestamp", "text"], seed).to_string(),
        "$randomDatabaseCollation" => pick(&["utf8_general_ci", "en_US.UTF-8", "C"], seed).to_string(),
        "$randomDatabaseEngine" => pick(&["InnoDB", "PostgreSQL", "SQLite", "Memory"], seed).to_string(),
        "$randomDateFuture" => (Utc::now() + chrono::Duration::seconds((seed % 31_536_000) as i64))
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        "$randomDatePast" => (Utc::now() - chrono::Duration::seconds((seed % 31_536_000) as i64))
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        "$randomDateRecent" => (Utc::now() - chrono::Duration::seconds((seed % 86_400) as i64))
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        "$randomWeekday" => pick(WEEKDAYS, seed).to_string(),
        "$randomMonth" => pick(MONTHS, seed).to_string(),
        "$randomDomainName" => format!("{}.{}", pick(LOREM_WORDS, seed), pick(DOMAIN_SUFFIXES, seed >> 8)),
        "$randomDomainSuffix" => pick(DOMAIN_SUFFIXES, seed).to_string(),
        "$randomDomainWord" => pick(LOREM_WORDS, seed).to_string(),
        "$randomEmail" => format!(
            "{}{}@{}.{}",
            pick(FIRST_NAMES, seed).to_lowercase(),
            seed % 1000,
            pick(LOREM_WORDS, seed >> 8),
            pick(DOMAIN_SUFFIXES, seed >> 16)
        ),
        "$randomExampleEmail" => format!(
            "{}{}@example.com",
            pick(FIRST_NAMES, seed).to_lowercase(),
            seed % 1000
        ),
        "$randomUserName" => format!("{}{}", pick(FIRST_NAMES, seed).to_lowercase(), seed % 1000),
        "$randomUrl" => format!(
            "https://{}.{}",
            pick(LOREM_WORDS, seed),
            pick(DOMAIN_SUFFIXES, seed >> 8)
        ),
        "$randomFileName" => format!("{}.{}", pick(LOREM_WORDS, seed), pick(FILE_EXTS, seed >> 8)),
        "$randomFileType" => pick(&["text", "application", "image"], seed).to_string(),
        "$randomFileExt" => pick(FILE_EXTS, seed).to_string(),
        "$randomCommonFileName" => format!("{}.{}", pick(LOREM_WORDS, seed), pick(&["txt", "json", "csv"], seed >> 8)),
        "$randomCommonFileType" => pick(&["text", "application"], seed).to_string(),
        "$randomCommonFileExt" => pick(&["txt", "json", "csv", "xml"], seed).to_string(),
        "$randomFilePath" => format!("/tmp/{}/{}", pick(LOREM_WORDS, seed), pick(LOREM_WORDS, seed >> 8)),
        "$randomDirectoryPath" => format!("/{}", pick(LOREM_WORDS, seed)),
        "$randomMimeType" => pick(MIME_TYPES, seed).to_string(),
        "$randomPrice" => format!("{}.{}", seed % 1000, (seed >> 8) % 100),
        "$randomProduct" => pick(&["Chair", "Table", "Lamp", "Keyboard", "Mouse", "Monitor"], seed).to_string(),
        "$randomProductAdjective" => pick(&["Premium", "Compact", "Ergonomic", "Sleek"], seed).to_string(),
        "$randomProductMaterial" => pick(&["Wood", "Metal", "Plastic", "Glass"], seed).to_string(),
        "$randomProductName" => format!(
            "{} {}",
            pick(&["Premium", "Compact", "Ergonomic"], seed),
            pick(&["Chair", "Lamp", "Keyboard"], seed >> 8)
        ),
        "$randomDepartment" => pick(&["Books", "Electronics", "Clothing", "Home"], seed).to_string(),
        "$randomNoun" | "$randomWord" => pick(LOREM_WORDS, seed).to_string(),
        "$randomVerb" => pick(&["run", "build", "parse", "send"], seed).to_string(),
        "$randomIngverb" => pick(&["running", "building", "parsing", "sending"], seed).to_string(),
        "$randomAdjective" => pick(&["fast", "secure", "simple", "modern"], seed).to_string(),
        "$randomWords" | "$randomLoremWords" => format!(
            "{} {} {}",
            pick(LOREM_WORDS, seed),
            pick(LOREM_WORDS, seed >> 8),
            pick(LOREM_WORDS, seed >> 16)
        ),
        "$randomPhrase" => format!(
            "{} {} {}",
            pick(LOREM_WORDS, seed),
            pick(LOREM_WORDS, seed >> 8),
            pick(LOREM_WORDS, seed >> 16)
        ),
        "$randomLoremWord" => pick(LOREM_WORDS, seed).to_string(),
        "$randomLoremSentence" => format!(
            "{} {}. {} {}.",
            pick(LOREM_WORDS, seed),
            pick(LOREM_WORDS, seed >> 8),
            pick(LOREM_WORDS, seed >> 16),
            pick(LOREM_WORDS, seed >> 24)
        ),
        "$randomLoremSentences" => format!(
            "{} {}. {} {}.",
            pick(LOREM_WORDS, seed),
            pick(LOREM_WORDS, seed >> 8),
            pick(LOREM_WORDS, seed >> 16),
            pick(LOREM_WORDS, seed >> 24)
        ),
        "$randomLoremText" | "$randomLoremParagraph" => format!(
            "{} {} {} {} {}.",
            pick(LOREM_WORDS, seed),
            pick(LOREM_WORDS, seed >> 8),
            pick(LOREM_WORDS, seed >> 16),
            pick(LOREM_WORDS, seed >> 24),
            pick(LOREM_WORDS, seed >> 32)
        ),
        "$randomLoremParagraphs" => format!(
            "{} {} {} {} {}.",
            pick(LOREM_WORDS, seed),
            pick(LOREM_WORDS, seed >> 8),
            pick(LOREM_WORDS, seed >> 16),
            pick(LOREM_WORDS, seed >> 24),
            pick(LOREM_WORDS, seed >> 32)
        ),
        "$randomLoremSlug" => format!("{}-{}", pick(LOREM_WORDS, seed), pick(LOREM_WORDS, seed >> 8)),
        "$randomLoremLines" => format!(
            "{} {}\n{} {}",
            pick(LOREM_WORDS, seed),
            pick(LOREM_WORDS, seed >> 8),
            pick(LOREM_WORDS, seed >> 16),
            pick(LOREM_WORDS, seed >> 24)
        ),
        _ => return None,
    };
    Some(value)
}

/// The `{{?name}}` prompt variables of a text, in order of first appearance
/// and deduplicated. As in the official app the name may contain inner
/// spaces, but may not start or end with one and may not contain braces;
/// `{{? name}}` with a space after the marker is not a prompt variable.
pub fn extract_prompt_variables(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for token in brace_tokens(text) {
        let Some(name) = token.strip_prefix('?') else {
            continue;
        };
        if is_prompt_name(name) && !out.iter().any(|seen| seen == name) {
            out.push(name.to_string());
        }
    }
    out
}

fn is_prompt_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(['{', '}', ' ', '\t'])
        && !name.ends_with(['{', '}', ' ', '\t'])
        && !name.contains(['{', '}'])
}

/// The `{{name}}` references of a text, first appearance first and
/// deduplicated. Prompt (`?`) and dynamic (`$`) variables are left out: the
/// prompts are asked per send and the `$` ones resolve at runtime.
pub fn extract_references(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for token in brace_tokens(text) {
        if token.starts_with(['?', '$']) {
            continue;
        }
        let name = token.trim();
        if name.is_empty() || name.contains("{{") {
            continue;
        }
        if !out.iter().any(|seen| seen == name) {
            out.push(name.to_string());
        }
    }
    out
}

/// The texts between `{{` and `}}` markers, left to right. An unterminated
/// marker yields nothing; nested braces read greedily, as in interpolation.
fn brace_tokens(text: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        match after.find("}}") {
            Some(end) => {
                tokens.push(&after[..end]);
                rest = &after[end + 2..];
            }
            None => break,
        }
    }
    tokens
}

/// The prompt variables a request asks for when it is sent: the URL, the
/// tables, the body, the auth fields and the variable values are scanned,
/// as in the official app's send path.
pub fn prompt_variables_of_request(request: &crate::model::Request) -> Vec<String> {
    let mut texts: Vec<&str> = vec![request.url.as_str(), request.body_text.as_str()];
    for rows in [
        &request.query,
        &request.path_params,
        &request.headers,
        &request.body_form,
        &request.auth_fields,
        &request.vars_pre,
        &request.vars_post,
        &request.asserts,
    ] {
        for row in rows {
            texts.push(row.key.as_str());
            texts.push(row.value.as_str());
        }
    }
    let mut extra_texts: Vec<&str> = Vec::new();
    for (_, fields) in &request.extra_auth {
        for row in fields {
            extra_texts.push(row.key.as_str());
            extra_texts.push(row.value.as_str());
        }
    }
    texts.extend(extra_texts);
    let mut out: Vec<String> = Vec::new();
    for text in texts {
        for name in extract_prompt_variables(text) {
            if !out.contains(&name) {
                out.push(name);
            }
        }
    }
    out
}

/// Replaces {{name}} placeholders until no known variable remains, leaving unknown ones intact.
pub fn interpolate(input: &str, vars: &Vars) -> String {
    interpolate_at(input, vars, 0, false)
}

/// The JSON-body interpolation of the official app: the values of dynamic
/// (`{{$...}}`) variables are escaped so generated newlines or quotes cannot
/// break the JSON string they land in.
pub fn interpolate_json(input: &str, vars: &Vars) -> String {
    interpolate_at(input, vars, 0, true)
}

fn escape_json_string(value: &str) -> String {
    if !value.contains(['\\', '\n', '\r', '\t', '"']) {
        return value.to_string();
    }
    let mut out = String::with_capacity(value.len() + 8);
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '"' => out.push_str("\\\""),
            _ => out.push(ch),
        }
    }
    out
}

fn interpolate_at(input: &str, vars: &Vars, depth: usize, escape_json: bool) -> String {
    if depth >= 10 || !input.contains("{{") {
        return input.to_string();
    }
    let mut current = input.to_string();
    for _ in 0..10 {
        let Some(next) = interpolate_once(&current, vars, depth, escape_json) else {
            return current;
        };
        if next == current {
            return current;
        }
        current = next;
    }
    current
}

fn interpolate_once(input: &str, vars: &Vars, depth: usize, escape_json: bool) -> Option<String> {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    let mut replaced = false;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            out.push_str(&rest[start..]);
            return Some(out);
        };
        let name = &after[..end];
        match vars.resolve_one(name) {
            Some(value) => {
                let is_dynamic =
                    name.trim().starts_with('$') && !vars.values.contains_key(name.trim());
                let value = if escape_json && is_dynamic {
                    escape_json_string(&value)
                } else {
                    value
                };
                // A cycle such as a = "{{b}}", b = "{{a}}" would recurse
                // forever; stop at the same depth budget the passes use.
                if depth + 1 < 10 {
                    out.push_str(&interpolate_at(&value, vars, depth + 1, escape_json));
                } else {
                    out.push_str(&value);
                }
                replaced = true;
            }
            None => {
                out.push_str("{{");
                out.push_str(name);
                out.push_str("}}");
            }
        }
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    if replaced {
        Some(out)
    } else {
        None
    }
}

/// Resolves a value expression such as $res.body.token or res.body.id.
pub fn json_path<'a>(value: &'a serde_json::Value, path: &[&str]) -> Option<&'a serde_json::Value> {
    let mut current = value;
    for part in path {
        current = match current {
            serde_json::Value::Object(map) => map.get(*part)?,
            serde_json::Value::Array(items) => {
                // Negative indices count from the end, as in the official
                // lodash-style access.
                let index = match part.parse::<i64>() {
                    Ok(index) if index < 0 => {
                        let index = items.len() as i64 + index;
                        if index < 0 {
                            None
                        } else {
                            Some(index as usize)
                        }
                    }
                    Ok(index) => Some(index as usize),
                    Err(_) => None,
                }?;
                items.get(index)?
            }
            _ => return None,
        };
    }
    Some(current)
}

/// Splits a lookup path into segments, so `items[0].id`, `a["b.c"]` and
/// `items[-1]` resolve like the official lodash-style paths.
pub fn split_json_path(path: &str) -> Vec<String> {
    let mut segments = Vec::new();
    let mut current = String::new();
    let mut chars = path.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '.' => {
                if !current.is_empty() {
                    segments.push(std::mem::take(&mut current));
                }
            }
            '[' => {
                if !current.is_empty() {
                    segments.push(std::mem::take(&mut current));
                }
                // Skip leading spaces so `[ "key" ]` is read as a quoted key.
                let mut inner = chars.peek().copied();
                while inner.is_some_and(char::is_whitespace) {
                    chars.next();
                    inner = chars.peek().copied();
                }
                let quote = inner.filter(|ch| *ch == '"' || *ch == '\'');
                let key = if let Some(quote) = quote {
                    chars.next();
                    let mut quoted = String::new();
                    let mut escaped = false;
                    for ch in chars.by_ref() {
                        if escaped {
                            quoted.push(ch);
                            escaped = false;
                        } else if ch == '\\' {
                            escaped = true;
                        } else if ch == quote {
                            break;
                        } else {
                            quoted.push(ch);
                        }
                    }
                    // Consume the closing bracket.
                    for ch in chars.by_ref() {
                        if ch == ']' {
                            break;
                        }
                    }
                    quoted
                } else {
                    let mut bracket = String::new();
                    for inner in chars.by_ref() {
                        if inner == ']' {
                            break;
                        }
                        bracket.push(inner);
                    }
                    bracket.trim().to_string()
                };
                if !key.is_empty() {
                    segments.push(key);
                }
            }
            _ => current.push(ch),
        }
    }
    if !current.is_empty() {
        segments.push(current);
    }
    segments
}

pub fn value_to_string(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Null => String::new(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_quoted_and_escaped_bracket_keys() {
        assert_eq!(
            split_json_path(r#"items[0]["a.b"]"#),
            vec!["items", "0", "a.b"]
        );
        assert_eq!(split_json_path(r#"root["a]b"]"#), vec!["root", "a]b"]);
        assert_eq!(
            split_json_path(r#"root["a\"b\\c"]"#),
            vec!["root", "a\"b\\c"]
        );
        assert_eq!(split_json_path("items[-1].id"), vec!["items", "-1", "id"]);
    }

    #[test]
    fn interpolates_recursively() {
        let mut vars = Vars::new();
        vars.insert("host", "https://example.com");
        vars.insert("url", "{{host}}/api");
        assert_eq!(
            interpolate("{{url}}/users", &vars),
            "https://example.com/api/users"
        );
    }

    #[test]
    fn keeps_unknown_vars() {
        let vars = Vars::new();
        assert_eq!(interpolate("{{unknown}}", &vars), "{{unknown}}");
    }

    #[test]
    fn resolves_object_members_with_dot_and_bracket_paths() {
        let mut vars = Vars::new();
        vars.insert("cfg", r#"{"nested":{"host":"local"},"arr":[1,2]}"#);
        assert_eq!(
            interpolate("{{cfg.nested.host}}/{{cfg.arr[1]}}", &vars),
            "local/2"
        );
        // A literal dotted name still wins over path navigation.
        vars.insert("cfg.nested.host", "literal");
        assert_eq!(interpolate("{{cfg.nested.host}}", &vars), "literal");
    }

    #[test]
    fn json_interpolation_escapes_dynamic_values() {
        let mut vars = Vars::new();
        vars.insert("lines", "{{$randomLoremLines}}");
        let text = interpolate_json(r#"{"text":"{{lines}}","id":"{{$randomUUID}}"}"#, &vars);
        let parsed: serde_json::Value =
            serde_json::from_str(&text).expect("the interpolated JSON stays valid");
        assert!(parsed["text"]
            .as_str()
            .is_some_and(|text| text.contains('\n')));
        assert!(parsed["id"].as_str().is_some_and(|id| id.len() == 36));
        // Dynamic variables outside JSON are spliced verbatim.
        let plain = interpolate(r#"{"text":"{{lines}}"}"#, &vars);
        assert!(plain.contains('\n'));
    }

    #[test]
    fn reads_environment_flags() {
        let vars = Vars::new();
        let value = interpolate("{{process.env.PATH}}", &vars);
        assert!(!value.starts_with("{{"));
    }

    #[test]
    fn dotenv_pairs_feed_process_env_before_the_system() {
        let mut values = HashMap::new();
        values.insert("APICAT_DOTENV_TEST".to_string(), "from .env".to_string());
        set_dotenv(values);
        let vars = Vars::new();
        assert_eq!(
            interpolate("{{process.env.APICAT_DOTENV_TEST}}", &vars),
            "from .env"
        );
        // Leave the global table empty for the other tests.
        set_dotenv(HashMap::new());
    }

    #[test]
    fn extracts_prompt_variables_deduplicated() {
        let text = "{{?token}}/x/{{?user name}}?t={{?token}}";
        assert_eq!(
            extract_prompt_variables(text),
            vec!["token".to_string(), "user name".to_string()]
        );
        // A space after the marker or inside braces is not a prompt variable.
        assert!(extract_prompt_variables("{{? token}}").is_empty());
        assert!(extract_prompt_variables("{{?}}").is_empty());
        assert_eq!(extract_references(text), Vec::<String>::new());
    }

    #[test]
    fn extracts_references_without_prompts_and_dynamics() {
        let text = "{{host}}/{{?ask}}/{{$timestamp}}/{{ base }}";
        assert_eq!(
            extract_references(text),
            vec!["host".to_string(), "base".to_string()]
        );
    }

    #[test]
    fn finds_the_prompts_a_request_asks_for() {
        use crate::model::{KeyValue, Request};
        let mut request = Request::new("r", "GET");
        request.url = "{{base}}/{{?path}}".to_string();
        request.query.push(KeyValue::new("t", "{{?token}}"));
        request.query.push(KeyValue::new("plain", "1"));
        assert_eq!(
            prompt_variables_of_request(&request),
            vec!["path".to_string(), "token".to_string()]
        );
    }
}
