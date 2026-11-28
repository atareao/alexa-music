/// Selects the music backend used by the bridge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MusicProviderKind {
    Navidrome,
    Jellyfin,
}

/// Runtime configuration loaded from environment variables.
#[derive(Debug, Clone)]
pub struct Config {
    pub music_provider: MusicProviderKind,
    pub navidrome_url: String,
    pub navidrome_user: String,
    pub navidrome_password: String,
    pub jellyfin_url: Option<String>,
    pub jellyfin_user: Option<String>,
    pub jellyfin_password: Option<String>,
    pub public_base_url: Option<String>,
    pub alexa_skill_id: Option<String>,
    pub port: u16,
    pub skip_signature_verification: bool,
}

/// Errors produced while loading the runtime configuration.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("missing env var: {0}")]
    Missing(&'static str),
    #[error("invalid PORT: {0}")]
    InvalidPort(String),
    #[error("invalid boolean value: {0}")]
    InvalidBool(String),
    #[error("invalid music provider: {0}")]
    InvalidProvider(String),
    #[error("PUBLIC_BASE_URL must be an absolute HTTPS URL: {0}")]
    InvalidPublicBaseUrl(String),
}

/// Validates the public HTTPS bridge URL without credentials or extra parts.
fn valid_public_base_url(raw: &str) -> bool {
    let Some(authority) = raw.strip_prefix("https://") else {
        return false;
    };
    // `Url::parse` accepts `https:///stream` as host `stream`; reject the
    // empty authority explicitly instead.
    if authority.is_empty() || authority.starts_with('/') {
        return false;
    }
    reqwest::Url::parse(raw).is_ok_and(|url| {
        url.scheme() == "https"
            && url.host_str().is_some_and(|host| !host.is_empty())
            && url.path() == "/"
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
    })
}

impl Config {
    /// Loads the configuration from the environment, applying defaults for
    /// optional variables (`PORT` = 3000, no Alexa skill ID, signature checks on).
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError`] for missing required variables or malformed
    /// optional values.
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_env_source(|key| std::env::var(key).ok())
    }

    /// Loads the configuration from an injected source of environment values.
    ///
    /// This keeps configuration tests deterministic without mutating process
    /// environment variables.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError`] for missing required variables or malformed
    /// optional values.
    pub fn from_env_source(getter: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let music_provider = match getter("MUSIC_PROVIDER") {
            None => MusicProviderKind::Navidrome,
            Some(raw) => match raw.trim().to_ascii_lowercase().as_str() {
                "navidrome" => MusicProviderKind::Navidrome,
                "jellyfin" => MusicProviderKind::Jellyfin,
                other => return Err(ConfigError::InvalidProvider(other.to_owned())),
            },
        };

        let (
            navidrome_url,
            navidrome_user,
            navidrome_password,
            jellyfin_url,
            jellyfin_user,
            jellyfin_password,
            public_base_url,
        ) = match music_provider {
            MusicProviderKind::Navidrome => (
                getter("NAVIDROME_URL").ok_or(ConfigError::Missing("NAVIDROME_URL"))?,
                getter("NAVIDROME_USER").ok_or(ConfigError::Missing("NAVIDROME_USER"))?,
                getter("NAVIDROME_PASSWORD").ok_or(ConfigError::Missing("NAVIDROME_PASSWORD"))?,
                None,
                None,
                None,
                None,
            ),
            MusicProviderKind::Jellyfin => {
                let jellyfin_url =
                    getter("JELLYFIN_URL").ok_or(ConfigError::Missing("JELLYFIN_URL"))?;
                let jellyfin_user =
                    getter("JELLYFIN_USER").ok_or(ConfigError::Missing("JELLYFIN_USER"))?;
                let jellyfin_password =
                    getter("JELLYFIN_PASSWORD").ok_or(ConfigError::Missing("JELLYFIN_PASSWORD"))?;
                let public_base_url =
                    getter("PUBLIC_BASE_URL").ok_or(ConfigError::Missing("PUBLIC_BASE_URL"))?;
                if !valid_public_base_url(&public_base_url) {
                    // Never echo the raw value: it may embed userinfo credentials.
                    return Err(ConfigError::InvalidPublicBaseUrl("<redacted>".into()));
                }
                (
                    String::new(),
                    String::new(),
                    String::new(),
                    Some(jellyfin_url),
                    Some(jellyfin_user),
                    Some(jellyfin_password),
                    Some(public_base_url),
                )
            }
        };

        let port = match getter("PORT") {
            None => 3000,
            Some(raw) => raw
                .parse::<u16>()
                .map_err(|_| ConfigError::InvalidPort(raw))?,
        };
        let skip_signature_verification = match getter("SKIP_SIGNATURE_VERIFICATION") {
            None => false,
            Some(raw) => parse_bool(&raw)?,
        };

        Ok(Self {
            music_provider,
            navidrome_url,
            navidrome_user,
            navidrome_password,
            jellyfin_url,
            jellyfin_user,
            jellyfin_password,
            public_base_url,
            alexa_skill_id: getter("ALEXA_SKILL_ID"),
            port,
            skip_signature_verification,
        })
    }
}

/// Parses the boolean spellings accepted for optional environment flags.
fn parse_bool(value: &str) -> Result<bool, ConfigError> {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" => Ok(true),
        "false" | "0" | "no" => Ok(false),
        other => Err(ConfigError::InvalidBool(other.to_owned())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn source(entries: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = entries
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect();
        move |key: &str| map.get(key).cloned()
    }

    fn required() -> [(&'static str, &'static str); 3] {
        [
            ("NAVIDROME_URL", "https://n.example"),
            ("NAVIDROME_USER", "u"),
            ("NAVIDROME_PASSWORD", "p"),
        ]
    }

    #[test]
    fn defaults_applied() {
        let config = Config::from_env_source(source(&required())).unwrap();

        assert_eq!(config.port, 3000);
        assert_eq!(config.alexa_skill_id, None);
        assert!(!config.skip_signature_verification);
    }

    #[test]
    fn optional_values_are_loaded() {
        let config = Config::from_env_source(source(&[
            ("NAVIDROME_URL", "https://n.example"),
            ("NAVIDROME_USER", "u"),
            ("NAVIDROME_PASSWORD", "p"),
            ("ALEXA_SKILL_ID", "amzn1.ask.skill.1"),
            ("PORT", "8080"),
            ("SKIP_SIGNATURE_VERIFICATION", "yes"),
        ]))
        .unwrap();

        assert_eq!(config.port, 8080);
        assert_eq!(config.alexa_skill_id.as_deref(), Some("amzn1.ask.skill.1"));
        assert!(config.skip_signature_verification);
    }

    #[test]
    fn missing_required_variable_is_an_error() {
        let config = Config::from_env_source(source(&[
            ("NAVIDROME_URL", "https://n.example"),
            ("NAVIDROME_USER", "u"),
        ]));

        assert!(matches!(
            config,
            Err(ConfigError::Missing("NAVIDROME_PASSWORD"))
        ));
    }

    #[test]
    fn invalid_port_is_an_error() {
        let mut entries = required().to_vec();
        entries.push(("PORT", "not-a-port"));

        let config = Config::from_env_source(source(&entries));

        assert!(matches!(config, Err(ConfigError::InvalidPort(_))));
    }

    #[test]
    fn out_of_range_port_is_an_error() {
        let mut entries = required().to_vec();
        entries.push(("PORT", "65536"));

        let config = Config::from_env_source(source(&entries));

        assert!(matches!(config, Err(ConfigError::InvalidPort(_))));
    }

    #[test]
    fn boolean_values_are_case_insensitive() {
        for value in ["true", "TRUE", "1", "Yes"] {
            assert!(parse_bool(value).unwrap(), "value: {value}");
        }
        for value in ["false", "FALSE", "0", "No"] {
            assert!(!parse_bool(value).unwrap(), "value: {value}");
        }
    }

    #[test]
    fn invalid_boolean_is_an_error() {
        let mut entries = required().to_vec();
        entries.push(("SKIP_SIGNATURE_VERIFICATION", "maybe"));

        let config = Config::from_env_source(source(&entries));

        assert!(matches!(config, Err(ConfigError::InvalidBool(_))));
    }

    fn jellyfin_required() -> [(&'static str, &'static str); 5] {
        [
            ("MUSIC_PROVIDER", "jellyfin"),
            ("JELLYFIN_URL", "https://jf.example"),
            ("JELLYFIN_USER", "u"),
            ("JELLYFIN_PASSWORD", "p"),
            ("PUBLIC_BASE_URL", "https://alexa.example"),
        ]
    }

    #[test]
    fn default_provider_is_navidrome_and_keeps_current_defaults() {
        let config = Config::from_env_source(source(&required())).unwrap();

        assert_eq!(config.music_provider, MusicProviderKind::Navidrome);
        assert_eq!(config.navidrome_url, "https://n.example");
        assert_eq!(config.navidrome_user, "u");
        assert_eq!(config.navidrome_password, "p");
        assert_eq!(config.jellyfin_url, None);
        assert_eq!(config.jellyfin_user, None);
        assert_eq!(config.jellyfin_password, None);
        assert_eq!(config.public_base_url, None);
        assert_eq!(config.port, 3000);
        assert_eq!(config.alexa_skill_id, None);
        assert!(!config.skip_signature_verification);
    }

    #[test]
    fn explicit_navidrome_provider_is_accepted() {
        let mut entries = required().to_vec();
        entries.push(("MUSIC_PROVIDER", "navidrome"));

        let config = Config::from_env_source(source(&entries)).unwrap();

        assert_eq!(config.music_provider, MusicProviderKind::Navidrome);
    }

    #[test]
    fn jellyfin_provider_is_case_insensitive_and_does_not_require_navidrome() {
        let mut entries = jellyfin_required().to_vec();
        entries[0] = ("MUSIC_PROVIDER", "Jellyfin");

        let config = Config::from_env_source(source(&entries)).unwrap();

        assert_eq!(config.music_provider, MusicProviderKind::Jellyfin);
        assert_eq!(config.jellyfin_url.as_deref(), Some("https://jf.example"));
        assert_eq!(config.jellyfin_user.as_deref(), Some("u"));
        assert_eq!(config.jellyfin_password.as_deref(), Some("p"));
        assert_eq!(
            config.public_base_url.as_deref(),
            Some("https://alexa.example")
        );
    }

    #[test]
    fn jellyfin_without_password_is_an_error() {
        let entries: Vec<_> = jellyfin_required()
            .into_iter()
            .filter(|(key, _)| *key != "JELLYFIN_PASSWORD")
            .collect();

        let config = Config::from_env_source(source(&entries));

        assert!(matches!(
            config,
            Err(ConfigError::Missing("JELLYFIN_PASSWORD"))
        ));
    }

    #[test]
    fn jellyfin_without_public_base_url_is_an_error() {
        let entries: Vec<_> = jellyfin_required()
            .into_iter()
            .filter(|(key, _)| *key != "PUBLIC_BASE_URL")
            .collect();

        let config = Config::from_env_source(source(&entries));

        assert!(matches!(
            config,
            Err(ConfigError::Missing("PUBLIC_BASE_URL"))
        ));
    }

    #[test]
    fn jellyfin_with_non_https_public_base_url_is_an_error() {
        let mut entries = jellyfin_required().to_vec();
        entries[4] = ("PUBLIC_BASE_URL", "http://alexa.example");

        let config = Config::from_env_source(source(&entries));

        assert!(matches!(config, Err(ConfigError::InvalidPublicBaseUrl(_))));
    }

    #[test]
    fn unknown_provider_is_an_error() {
        let config = Config::from_env_source(source(&[("MUSIC_PROVIDER", "spotify")]));

        assert!(matches!(config, Err(ConfigError::InvalidProvider(_))));
    }

    #[test]
    fn public_base_url_with_userinfo_is_rejected_and_redacted() {
        let mut entries = jellyfin_required().to_vec();
        entries[4] = ("PUBLIC_BASE_URL", "https://user:secret@alexa.example");

        let config = Config::from_env_source(source(&entries));

        match config {
            Err(ConfigError::InvalidPublicBaseUrl(value)) => {
                assert!(!value.contains("secret"));
                assert!(!value.contains("user"));
                assert!(!value.contains("alexa.example"));
            }
            other => panic!("unexpected config: {other:?}"),
        }
    }

    #[test]
    fn public_base_url_with_a_path_is_rejected_and_redacted() {
        let mut entries = jellyfin_required().to_vec();
        entries[4] = ("PUBLIC_BASE_URL", "https://host.example/prefix");

        let config = Config::from_env_source(source(&entries));

        match config {
            Err(ConfigError::InvalidPublicBaseUrl(value)) => {
                assert!(!value.contains("host.example"));
                assert!(!value.contains("prefix"));
            }
            other => panic!("unexpected config: {other:?}"),
        }
    }

    #[test]
    fn public_base_url_with_query_fragment_or_no_host_is_rejected() {
        for raw in [
            "https://alexa.example/?api_key=abc",
            "https://alexa.example/#fragment",
            "https:///stream",
        ] {
            let mut entries = jellyfin_required().to_vec();
            entries[4] = ("PUBLIC_BASE_URL", raw);

            let config = Config::from_env_source(source(&entries));

            assert!(
                matches!(config, Err(ConfigError::InvalidPublicBaseUrl(_))),
                "accepted {raw}"
            );
        }
    }
}
