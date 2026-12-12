use std::fmt;
use std::path::{Path, PathBuf};

const DEFAULT_BIND_ADDR: &str = "0.0.0.0:8080";
const DEFAULT_MAGMA_BASE_URL: &str = "https://vsi.esdm.go.id/data";
const DEFAULT_PACK_DIR: &str = "./data/packs";
const WORKSPACE_PACK_DIR: &str = "./backend/data/packs";
const TEST_PACK_DIR: &str = "./nonexistent-test-packs";
const DEFAULT_CAP_POLL_SECS: u64 = 90;
const DEFAULT_FAST_POLL_SECS: u64 = 300;
const DEFAULT_MEDIUM_POLL_SECS: u64 = 900;
const DEFAULT_SLOW_POLL_SECS: u64 = 1800;

#[derive(Clone)]
pub struct AppConfig {
    pub production: bool,
    pub bind_addr: String,
    pub magma_base_url: String,
    pub magma_app_id: Option<String>,
    pub magma_secret_key: Option<String>,
    pub report_admin_token: Option<String>,
    pub database_url: Option<String>,
    pub redis_url: Option<String>,
    pub pack_dir: PathBuf,
    pub cap_poll_secs: u64,
    pub fast_poll_secs: u64,
    pub medium_poll_secs: u64,
    pub slow_poll_secs: u64,
}

impl AppConfig {
    pub fn from_env() -> Self {
        // Cargo keeps the caller's working directory when using --manifest-path.
        // Support launches from the workspace root as well as from backend/.
        if matches!(
            dotenvy::dotenv(),
            Err(dotenvy::Error::Io(ref err)) if err.kind() == std::io::ErrorKind::NotFound
        ) {
            let _ = dotenvy::from_path("backend/.env");
        }

        Self {
            production: opt_env("SIGAP_ENV")
                .is_some_and(|value| value.eq_ignore_ascii_case("production")),
            bind_addr: opt_env("BIND_ADDR").unwrap_or_else(|| DEFAULT_BIND_ADDR.to_owned()),
            magma_base_url: normalize_base_url(opt_env("MAGMA_BASE_URL").as_deref()),
            magma_app_id: opt_env("MAGMA_APP_ID"),
            magma_secret_key: opt_env("MAGMA_SECRET_KEY"),
            report_admin_token: opt_env("REPORT_ADMIN_TOKEN"),
            database_url: opt_env("DATABASE_URL"),
            redis_url: opt_env("REDIS_URL"),
            pack_dir: resolve_pack_dir(opt_env("REGION_PACK_DIR")),
            cap_poll_secs: DEFAULT_CAP_POLL_SECS,
            fast_poll_secs: DEFAULT_FAST_POLL_SECS,
            medium_poll_secs: DEFAULT_MEDIUM_POLL_SECS,
            slow_poll_secs: DEFAULT_SLOW_POLL_SECS,
        }
    }

    pub fn has_magma_credentials(&self) -> bool {
        let has_value = |v: &Option<String>| v.as_deref().is_some_and(|s| !s.trim().is_empty());
        has_value(&self.magma_app_id) && has_value(&self.magma_secret_key)
    }

    pub fn default_for_tests() -> Self {
        Self {
            production: false,
            bind_addr: DEFAULT_BIND_ADDR.to_owned(),
            magma_base_url: DEFAULT_MAGMA_BASE_URL.to_owned(),
            magma_app_id: None,
            magma_secret_key: None,
            report_admin_token: None,
            database_url: None,
            redis_url: None,
            pack_dir: PathBuf::from(TEST_PACK_DIR),
            cap_poll_secs: DEFAULT_CAP_POLL_SECS,
            fast_poll_secs: DEFAULT_FAST_POLL_SECS,
            medium_poll_secs: DEFAULT_MEDIUM_POLL_SECS,
            slow_poll_secs: DEFAULT_SLOW_POLL_SECS,
        }
    }
}

impl fmt::Debug for AppConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AppConfig")
            .field("production", &self.production)
            .field("bind_addr", &self.bind_addr)
            .field("magma_base_url", &self.magma_base_url)
            .field("magma_app_id", &self.magma_app_id)
            .field("magma_secret_key", &redact_opt(&self.magma_secret_key))
            .field("report_admin_token", &redact_opt(&self.report_admin_token))
            .field("database_url", &redact_opt(&self.database_url))
            .field("redis_url", &redact_opt(&self.redis_url))
            .field("pack_dir", &self.pack_dir)
            .field("cap_poll_secs", &self.cap_poll_secs)
            .field("fast_poll_secs", &self.fast_poll_secs)
            .field("medium_poll_secs", &self.medium_poll_secs)
            .field("slow_poll_secs", &self.slow_poll_secs)
            .finish()
    }
}

fn resolve_pack_dir(configured: Option<String>) -> PathBuf {
    if let Some(path) = configured {
        return PathBuf::from(path);
    }
    if Path::new(DEFAULT_PACK_DIR).is_dir() || !Path::new(WORKSPACE_PACK_DIR).is_dir() {
        PathBuf::from(DEFAULT_PACK_DIR)
    } else {
        PathBuf::from(WORKSPACE_PACK_DIR)
    }
}

fn redact_opt(value: &Option<String>) -> Option<&'static str> {
    value.as_ref().map(|_| "[REDACTED]")
}

fn opt_env(key: &str) -> Option<String> {
    normalize_opt(std::env::var(key).ok().as_deref())
}

fn normalize_opt(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn normalize_base_url(raw: Option<&str>) -> String {
    raw.map(|s| s.trim().trim_end_matches('/'))
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_MAGMA_BASE_URL)
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_for_tests_uses_expected_prd_defaults() {
        let cfg = AppConfig::default_for_tests();

        assert_eq!(cfg.bind_addr, "0.0.0.0:8080");
        assert_eq!(cfg.magma_base_url, "https://vsi.esdm.go.id/data");
        assert!(cfg.magma_app_id.is_none());
        assert!(cfg.magma_secret_key.is_none());
        assert!(cfg.report_admin_token.is_none());
        assert!(cfg.database_url.is_none());
        assert!(cfg.redis_url.is_none());
        assert_eq!(cfg.pack_dir, PathBuf::from("./nonexistent-test-packs"));
        assert_eq!(cfg.cap_poll_secs, 90);
        assert_eq!(cfg.fast_poll_secs, 300);
        assert_eq!(cfg.medium_poll_secs, 900);
        assert_eq!(cfg.slow_poll_secs, 1800);
        assert!(!cfg.has_magma_credentials());
    }

    #[test]
    fn has_magma_credentials_requires_both_non_empty_credentials() {
        let mut cfg = AppConfig::default_for_tests();
        assert!(!cfg.has_magma_credentials());

        cfg.magma_app_id = Some("app-id".to_owned());
        assert!(!cfg.has_magma_credentials());

        cfg.magma_secret_key = Some("   ".to_owned());
        assert!(!cfg.has_magma_credentials());

        cfg.magma_app_id = Some("".to_owned());
        cfg.magma_secret_key = Some("secret".to_owned());
        assert!(!cfg.has_magma_credentials());

        cfg.magma_app_id = Some("  app-id  ".to_owned());
        cfg.magma_secret_key = Some("  secret  ".to_owned());
        assert!(cfg.has_magma_credentials());
    }

    #[test]
    fn normalize_opt_trims_and_rejects_blank_values() {
        assert_eq!(normalize_opt(None), None);
        assert_eq!(normalize_opt(Some("")), None);
        assert_eq!(normalize_opt(Some("  \t\n  ")), None);
        assert_eq!(
            normalize_opt(Some("  postgres://localhost/sigap  ")),
            Some("postgres://localhost/sigap".to_owned())
        );
    }

    #[test]
    fn normalize_base_url_trims_trailing_slashes_and_falls_back() {
        assert_eq!(normalize_base_url(None), "https://vsi.esdm.go.id/data");
        assert_eq!(normalize_base_url(Some("")), "https://vsi.esdm.go.id/data");
        assert_eq!(
            normalize_base_url(Some("   ///  ")),
            "https://vsi.esdm.go.id/data"
        );
        assert_eq!(
            normalize_base_url(Some("https://vsi.esdm.go.id/data/")),
            "https://vsi.esdm.go.id/data"
        );
        assert_eq!(
            normalize_base_url(Some("  https://example.org/magma///  ")),
            "https://example.org/magma"
        );
    }

    #[test]
    fn debug_redacts_secrets_and_connection_urls() {
        let mut cfg = AppConfig::default_for_tests();
        let default_debug = format!("{cfg:?}");
        assert!(default_debug.contains("magma_secret_key: None"));
        assert!(default_debug.contains("database_url: None"));
        assert!(default_debug.contains("redis_url: None"));
        assert!(default_debug.contains("pack_dir: \"./nonexistent-test-packs\""));
        assert!(default_debug.contains("0.0.0.0:8080"));

        cfg.magma_app_id = Some("public-app-id".to_owned());
        cfg.magma_secret_key = Some("top-secret-magma-key".to_owned());
        cfg.report_admin_token = Some("top-secret-admin-token".to_owned());
        cfg.database_url = Some("postgres://admin:db_secret_pw@db.internal:5432/sigap".to_owned());
        cfg.redis_url = Some("redis://:redis_secret_pw@cache.internal:6379/0".to_owned());

        let populated_debug = format!("{cfg:?}");
        assert!(!populated_debug.contains("top-secret-magma-key"));
        assert!(!populated_debug.contains("top-secret-admin-token"));
        assert!(!populated_debug.contains("db_secret_pw"));
        assert!(!populated_debug.contains("redis_secret_pw"));
        assert!(!populated_debug.contains("db.internal"));
        assert!(!populated_debug.contains("cache.internal"));
        assert!(populated_debug.contains("magma_app_id: Some(\"public-app-id\")"));
        assert!(populated_debug.contains("magma_secret_key: Some(\"[REDACTED]\")"));
        assert!(populated_debug.contains("report_admin_token: Some(\"[REDACTED]\")"));
        assert!(populated_debug.contains("database_url: Some(\"[REDACTED]\")"));
        assert!(populated_debug.contains("redis_url: Some(\"[REDACTED]\")"));
        assert!(populated_debug.contains("pack_dir: \"./nonexistent-test-packs\""));
    }

    #[test]
    fn resolve_pack_dir_prefers_explicit_override_and_falls_back_cleanly() {
        assert_eq!(
            resolve_pack_dir(Some("/var/sigap/packs".to_owned())),
            PathBuf::from("/var/sigap/packs")
        );

        let fallback = resolve_pack_dir(None);
        assert!(
            fallback == Path::new(DEFAULT_PACK_DIR) || fallback == Path::new(WORKSPACE_PACK_DIR),
            "unexpected fallback pack_dir: {fallback:?}"
        );
    }
}
