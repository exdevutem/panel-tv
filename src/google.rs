use crate::auth::{authorize_url, exchange_code, userinfo};
use crate::config::{Config, ADMIN_EMAIL};
use crate::model::{finish_events, Event, Source};
use crate::panel::{CalendarSource, HaCalendar};
use crate::store::{GroupRow, Store};
use anyhow::{anyhow, Result};
use async_trait::async_trait;
use chrono::{Duration as Dur, NaiveDate, Utc};
use serde::Serialize;
use serde_json::Value;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const GROUP_NAMES: [&str; 3] = ["Miembro Activo", "Trainee", "Veterano"];
const SCOPES: &str = "openid email https://www.googleapis.com/auth/calendar.readonly https://www.googleapis.com/auth/contacts.readonly";
const K_REFRESH: &str = "google_refresh_token";
const K_REVOKED: &str = "google_revoked";
const K_CALS: &str = "google_calendars";
const K_EMAIL: &str = "google_email";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum GStatus {
    Connected,
    Disconnected,
    Revoked,
}

#[derive(Debug, Clone, Serialize)]
pub struct CalInfo {
    pub id: String,
    pub name: String,
    pub selected: bool,
}

pub struct Google {
    cfg: Arc<Config>,
    store: Arc<Store>,
    http: reqwest::Client,
    token: Mutex<Option<(String, Instant)>>,
}

#[derive(Debug)]
struct Revoked;
impl std::fmt::Display for Revoked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "el acceso de Google fue revocado")
    }
}
impl std::error::Error for Revoked {}

impl Google {
    pub fn new(cfg: Arc<Config>, store: Arc<Store>, http: reqwest::Client) -> Google {
        Google { cfg, store, http, token: Mutex::new(None) }
    }

    pub fn status(&self) -> GStatus {
        if self.store.kv_get(K_REFRESH).is_none() {
            GStatus::Disconnected
        } else if self.store.kv_get(K_REVOKED).is_some() {
            GStatus::Revoked
        } else {
            GStatus::Connected
        }
    }

    pub fn account(&self) -> Option<String> {
        self.store.kv_get(K_EMAIL)
    }

    pub fn connect_url(&self, state: &str) -> String {
        authorize_url(&self.cfg, SCOPES, state, &[("access_type", "offline"), ("prompt", "consent"), ("login_hint", ADMIN_EMAIL)])
    }

    /// Solo `exdev@utem.cl` puede conectar el panel. Conserva el refresh token anterior si Google no envía uno nuevo.
    pub async fn finish_connect(&self, code: &str) -> Result<String> {
        let tok = exchange_code(&self.cfg, &self.http, code).await?;
        let info = userinfo(&self.cfg, &self.http, &tok.access_token).await?;
        if !info.email_verified || !info.email.eq_ignore_ascii_case(ADMIN_EMAIL) {
            return Err(anyhow!("solo {ADMIN_EMAIL} puede conectar el panel"));
        }
        match tok.refresh_token {
            Some(r) => self.store.kv_set(K_REFRESH, &r)?,
            None if self.store.kv_get(K_REFRESH).is_some() => {}
            None => return Err(anyhow!("Google no entregó un refresh token; vuelve a conectar")),
        }
        self.store.kv_del(K_REVOKED)?;
        self.store.kv_set(K_EMAIL, &info.email.to_lowercase())?;
        let ttl = tok.expires_in.unwrap_or(3000).saturating_sub(60);
        *self.token.lock().unwrap() = Some((tok.access_token, Instant::now() + Duration::from_secs(ttl)));
        Ok(info.email.to_lowercase())
    }

    pub fn disconnect(&self) -> Result<()> {
        for k in [K_REFRESH, K_REVOKED, K_CALS, K_EMAIL] {
            self.store.kv_del(k)?;
        }
        *self.token.lock().unwrap() = None;
        Ok(())
    }

    async fn access_token(&self) -> Result<String> {
        if let Some((t, exp)) = &*self.token.lock().unwrap() {
            if *exp > Instant::now() {
                return Ok(t.clone());
            }
        }
        let refresh = self.store.kv_get(K_REFRESH).ok_or_else(|| anyhow!("panel no conectado"))?;
        let r = self
            .http
            .post(&self.cfg.google_token_url)
            .form(&[
                ("client_id", self.cfg.google_client_id.as_str()),
                ("client_secret", self.cfg.google_client_secret.as_str()),
                ("refresh_token", refresh.as_str()),
                ("grant_type", "refresh_token"),
            ])
            .send()
            .await?;
        if r.status() == reqwest::StatusCode::BAD_REQUEST || r.status() == reqwest::StatusCode::UNAUTHORIZED {
            let body: Value = r.json().await.unwrap_or_default();
            if body["error"] == "invalid_grant" {
                self.store.kv_set(K_REVOKED, "1")?;
                *self.token.lock().unwrap() = None;
                return Err(Revoked.into());
            }
            return Err(anyhow!("Google rechazó la renovación: {body}"));
        }
        let v: Value = r.error_for_status()?.json().await?;
        let t = v["access_token"].as_str().ok_or_else(|| anyhow!("respuesta sin access_token"))?.to_string();
        let ttl = v["expires_in"].as_u64().unwrap_or(3000).saturating_sub(60);
        *self.token.lock().unwrap() = Some((t.clone(), Instant::now() + Duration::from_secs(ttl)));
        Ok(t)
    }

    async fn get(&self, url: &str) -> Result<Value> {
        let t = self.access_token().await?;
        Ok(self.http.get(url).bearer_auth(t).send().await?.error_for_status()?.json().await?)
    }

    fn selected_ids(&self) -> Vec<String> {
        self.store.kv_get(K_CALS).and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default()
    }

    pub fn set_selected_calendars(&self, ids: &[String]) -> Result<()> {
        self.store.kv_set(K_CALS, &serde_json::to_string(ids)?)
    }

    pub async fn calendars(&self) -> Result<Vec<CalInfo>> {
        let v = self.get(&format!("{}/users/me/calendarList", self.cfg.google_calendar_url)).await?;
        let sel = self.selected_ids();
        Ok(v["items"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|c| {
                        let id = c["id"].as_str()?.to_string();
                        let primary = c["primary"].as_bool() == Some(true);
                        Some(CalInfo {
                            name: c["summaryOverride"].as_str().or(c["summary"].as_str()).unwrap_or(&id).to_string(),
                            selected: sel.contains(&id) || (sel.is_empty() && primary),
                            id,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    pub async fn events(&self) -> Result<Vec<Event>> {
        let mut ids = self.selected_ids();
        if ids.is_empty() {
            ids.push("primary".into());
        }
        let now = Utc::now();
        let q = format!(
            "timeMin={}&timeMax={}&singleEvents=true&orderBy=startTime&maxResults=25",
            urlencoding::encode(&now.to_rfc3339()),
            urlencoding::encode(&(now + Dur::days(45)).to_rfc3339())
        );
        let (mut out, mut failed) = (Vec::new(), 0);
        for id in &ids {
            let url = format!("{}/calendars/{}/events?{}", self.cfg.google_calendar_url, urlencoding::encode(id), q);
            match self.get(&url).await {
                Ok(v) => out.extend(v["items"].as_array().into_iter().flatten().filter(|e| e["status"] != "cancelled").map(google_event)),
                Err(e) if e.is::<Revoked>() => return Err(e),
                Err(_) => failed += 1,
            }
        }
        if failed == ids.len() {
            return Err(anyhow!("no se pudo leer ningún calendario de Google"));
        }
        Ok(finish_events(out, &self.cfg.tz))
    }

    /// Lee las etiquetas "Miembro Activo", "Trainee" y "Veterano" y los correos de sus contactos.
    pub async fn sync_contacts(&self) -> Result<()> {
        let base = &self.cfg.google_people_url;
        let g = self.get(&format!("{base}/contactGroups?pageSize=200")).await?;
        let groups: Vec<GroupRow> = g["contactGroups"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|x| {
                let name = x["name"].as_str()?;
                let canon = GROUP_NAMES.iter().find(|n| n.eq_ignore_ascii_case(name))?;
                Some(GroupRow { name: canon.to_string(), resource: x["resourceName"].as_str()?.to_string(), enabled: false })
            })
            .collect();

        let mut members = Vec::new();
        let mut page: Option<String> = None;
        loop {
            let mut url = format!("{base}/people/me/connections?personFields=emailAddresses,memberships&pageSize=1000");
            if let Some(t) = &page {
                url += &format!("&pageToken={}", urlencoding::encode(t));
            }
            let v = self.get(&url).await?;
            for p in v["connections"].as_array().into_iter().flatten() {
                let emails: Vec<&str> = p["emailAddresses"].as_array().into_iter().flatten().filter_map(|e| e["value"].as_str()).collect();
                if emails.is_empty() {
                    continue;
                }
                for m in p["memberships"].as_array().into_iter().flatten() {
                    let res = m["contactGroupMembership"]["contactGroupResourceName"].as_str();
                    if let Some(grp) = groups.iter().find(|g| Some(g.resource.as_str()) == res) {
                        members.extend(emails.iter().map(|e| (e.to_lowercase(), grp.name.clone())));
                    }
                }
            }
            page = v["nextPageToken"].as_str().map(String::from);
            if page.is_none() {
                break;
            }
        }
        self.store.upsert_groups(&groups)?;
        self.store.replace_members(&members)?;
        Ok(())
    }
}

fn google_event(e: &Value) -> Event {
    let (st, en) = (&e["start"], &e["end"]);
    let all_day = st.get("date").is_some();
    let start = st["dateTime"].as_str().or(st["date"].as_str()).unwrap_or_default().to_string();
    let mut end = en["dateTime"].as_str().or(en["date"].as_str()).unwrap_or(&start).to_string();
    if all_day {
        if let Ok(d) = NaiveDate::parse_from_str(&end, "%Y-%m-%d") {
            end = (d - Dur::days(1)).to_string(); // en Google el fin de un evento de día completo es exclusivo
        }
    }
    let s = |v: &Value| v.as_str().filter(|x| !x.is_empty()).map(String::from);
    Event { title: s(&e["summary"]), start, end, all_day, location: s(&e["location"]) }
}

/// Google si el panel está conectado; Home Assistant si no, o si el acceso fue revocado.
pub struct GoogleCalendar {
    pub google: Arc<Google>,
    pub fallback: HaCalendar,
}

#[async_trait]
impl CalendarSource for GoogleCalendar {
    async fn events(&self) -> Source<Vec<Event>> {
        if self.google.status() == GStatus::Connected {
            match self.google.events().await {
                Ok(v) => return Source::Ok(v),
                Err(e) if e.is::<Revoked>() => {} // cae a Home Assistant
                Err(e) => return Source::Error(e.to_string()),
            }
        }
        self.fallback.events().await
    }
}

/// Sincroniza contactos al iniciar y cada 10 minutos mientras el panel esté conectado.
pub fn spawn_contact_sync(google: Arc<Google>) {
    tokio::spawn(async move {
        loop {
            if google.status() == GStatus::Connected {
                if let Err(e) = google.sync_contacts().await {
                    tracing::warn!("no se pudieron sincronizar los contactos: {e}");
                }
            }
            tokio::time::sleep(Duration::from_secs(600)).await;
        }
    });
}
