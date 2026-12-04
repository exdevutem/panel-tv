use chrono_tz::Tz;
use std::collections::HashMap;
use std::path::PathBuf;

pub const ADMIN_EMAIL: &str = "exdev@utem.cl";

#[derive(Clone, Debug)]
pub struct Config {
    pub ha_url: String,
    pub ha_token: String,
    /// No verificar el certificado TLS de Home Assistant (certificados autofirmados). Solo afecta a HA.
    pub ha_insecure_tls: bool,
    pub ha_media_player: String,
    pub ha_calendars: Vec<String>,
    pub ha_room_entity: String,
    pub notion_token: String,
    pub notion_ds: String,
    pub panel_key: String,
    pub live_min_seconds: u64,
    pub port: u16,
    pub tz: Tz,
    pub public_url: String,
    pub google_client_id: String,
    pub google_client_secret: String,
    pub session_secret: String,
    pub data_dir: PathBuf,
    /// Base URLs de Google (sobrescribibles en tests).
    pub google_auth_url: String,
    pub google_token_url: String,
    pub google_userinfo_url: String,
    pub google_calendar_url: String,
    pub notion_url: String,
    /// Propiedad del Directorio con el correo (solo servidor; nunca se envía al navegador).
    pub notion_email_property: String,
    /// Roles de "Puesto de trabajo" que pueden dar acceso a /admin.
    pub access_roles: Vec<String>,
}

impl Config {
    /// Carga `./.env` (si existe) sin pisar variables ya definidas en el entorno.
    pub fn load_dotenv() {
        if let Ok(text) = std::fs::read_to_string(".env") {
            for (k, v) in parse_dotenv(&text) {
                if std::env::var_os(&k).is_none() {
                    std::env::set_var(k, v);
                }
            }
        }
    }

    pub fn from_env() -> Config {
        Config::from_map(&std::env::vars().collect())
    }

    pub fn from_map(m: &HashMap<String, String>) -> Config {
        let get = |k: &str, d: &str| m.get(k).cloned().unwrap_or_else(|| d.to_string());
        Config {
            ha_url: get("HA_URL", "http://homeassistant.local:8123").trim_end_matches('/').to_string(),
            ha_token: get("HA_TOKEN", ""),
            ha_insecure_tls: parse_bool(&get("HA_INSECURE_TLS", "")),
            ha_media_player: get("HA_MEDIA_PLAYER", ""),
            ha_calendars: get("HA_CALENDARS", "")
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect(),
            ha_room_entity: get("HA_ROOM_ENTITY", ""),
            notion_token: get("NOTION_TOKEN", ""),
            notion_ds: get("NOTION_DATA_SOURCE", "0484b0f2-9ac5-4edb-ab1c-bbfffaced2c8"),
            panel_key: get("PANEL_KEY", ""),
            live_min_seconds: get("LIVE_MIN_SECONDS", "43200").parse().unwrap_or(43200),
            port: get("PORT", "8080").parse().unwrap_or(8080),
            tz: get("TZ_NAME", "America/Santiago").parse().unwrap_or(chrono_tz::America::Santiago),
            public_url: get("PUBLIC_URL", "http://localhost:8080").trim_end_matches('/').to_string(),
            google_client_id: get("GOOGLE_CLIENT_ID", ""),
            google_client_secret: get("GOOGLE_CLIENT_SECRET", ""),
            session_secret: get("SESSION_SECRET", ""),
            data_dir: PathBuf::from(get("DATA_DIR", "./data")),
            google_auth_url: get("GOOGLE_AUTH_URL", "https://accounts.google.com/o/oauth2/v2/auth"),
            google_token_url: get("GOOGLE_TOKEN_URL", "https://oauth2.googleapis.com/token"),
            google_userinfo_url: get("GOOGLE_USERINFO_URL", "https://openidconnect.googleapis.com/v1/userinfo"),
            google_calendar_url: get("GOOGLE_CALENDAR_URL", "https://www.googleapis.com/calendar/v3"),
            notion_url: get("NOTION_URL", "https://api.notion.com"),
            notion_email_property: get("NOTION_EMAIL_PROPERTY", "Correo"),
            access_roles: get("ACCESS_ROLES", "Miembro Activo,Trainee,Veterano")
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect(),
        }
    }
}

/// `1`, `true`, `yes`, `on`, `si`, `sí` (sin distinguir mayúsculas) son verdadero; todo lo demás, falso.
pub fn parse_bool(s: &str) -> bool {
    matches!(s.trim().to_lowercase().as_str(), "1" | "true" | "yes" | "on" | "si" | "sí")
}

/// Parsea líneas `CLAVE=valor` (admite `export `, comillas y comentarios `#`).
pub fn parse_dotenv(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                return None;
            }
            let line = line.strip_prefix("export ").unwrap_or(line);
            let (k, v) = line.split_once('=')?;
            let k = k.trim();
            if k.is_empty() {
                return None;
            }
            let v = v.trim();
            let v = match v.chars().next() {
                Some(q @ ('"' | '\'')) => v[1..].split(q).next().unwrap_or("").to_string(),
                _ => v.split(" #").next().unwrap_or("").trim().to_string(),
            };
            Some((k.to_string(), v))
        })
        .collect()
}

#[cfg(test)]
mod dotenv_tests {
    use super::{parse_bool, parse_dotenv, Config};
    use std::collections::HashMap;

    #[test]
    fn ha_insecure_tls_flag() {
        let cfg = |v: Option<&str>| {
            let m: HashMap<String, String> = v.map(|v| ("HA_INSECURE_TLS".to_string(), v.to_string())).into_iter().collect();
            Config::from_map(&m).ha_insecure_tls
        };
        assert!(!cfg(None));
        assert!(!cfg(Some("")));
        assert!(!cfg(Some("false")));
        assert!(cfg(Some("true")) && cfg(Some("1")) && cfg(Some(" Yes ")));
        assert!(!parse_bool("0") && !parse_bool("no"));
    }

    #[test]
    fn parses_basic_forms() {
        let got = parse_dotenv("# c\nA=1\nexport B=\"x y\"\nC='z' \nD=v # nota\nE=\n\nsin_igual\n");
        let got: Vec<(&str, &str)> = got.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        assert_eq!(got, vec![("A", "1"), ("B", "x y"), ("C", "z"), ("D", "v"), ("E", "")]);
    }
}
