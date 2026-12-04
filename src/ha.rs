use crate::config::Config;
use crate::model::{Event, Music, Room};
use anyhow::{anyhow, Result};
use chrono::{DateTime, Duration as Dur, NaiveDate, Utc};
use chrono_tz::Tz;
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;

pub struct Ha {
    cfg: Arc<Config>,
    http: reqwest::Client,
}

fn s(v: &Value) -> Option<String> {
    v.as_str().filter(|x| !x.is_empty()).map(String::from)
}

pub fn music_from_state(st: &Value, live_min: u64) -> Music {
    let a = &st["attributes"];
    let art = match a["entity_picture"].as_str().filter(|p| !p.is_empty()) {
        None => None,
        Some(p) if p.starts_with("http://") || p.starts_with("https://") => Some(p.to_string()),
        Some(_) => Some(format!("/api/art?v={}", urlencoding::encode(a["media_title"].as_str().unwrap_or("")))),
    };
    let (mut duration, mut position) = (a["media_duration"].as_f64(), a["media_position"].as_f64());
    let live = duration.is_some_and(|d| d > live_min as f64);
    if live {
        duration = None;
        position = None;
    }
    Music {
        state: s(&st["state"]),
        title: s(&a["media_title"]),
        artist: s(&a["media_artist"]).or_else(|| s(&a["media_album_artist"])),
        album: s(&a["media_album_name"]),
        art,
        live,
        duration,
        position,
        position_at: s(&a["media_position_updated_at"]),
    }
}

/// En HA el fin de un evento de día completo es exclusivo; aquí se vuelve inclusivo.
pub fn normalize_ha_event(e: &Value) -> Event {
    let (st, en) = (&e["start"], &e["end"]);
    let all_day = st.get("date").is_some();
    let start = st["dateTime"].as_str().or(st["date"].as_str()).unwrap_or_default().to_string();
    let mut end = en["dateTime"].as_str().or(en["date"].as_str()).unwrap_or(&start).to_string();
    if all_day {
        if let Ok(d) = NaiveDate::parse_from_str(&end, "%Y-%m-%d") {
            end = (d - Dur::days(1)).to_string();
        }
    }
    Event { title: s(&e["summary"]), start, end, all_day, location: s(&e["location"]) }
}

impl Ha {
    pub fn new(cfg: Arc<Config>) -> Ha {
        let mut b = reqwest::Client::builder().timeout(Duration::from_secs(8));
        if cfg.ha_insecure_tls {
            // Solo este cliente (Home Assistant): Google y Notion siguen verificando el certificado.
            tracing::warn!("HA_INSECURE_TLS activo: no se verifica el certificado TLS de Home Assistant");
            b = b.danger_accept_invalid_certs(true);
        }
        Ha { cfg, http: b.build().unwrap() }
    }

    fn req(&self, path: &str) -> reqwest::RequestBuilder {
        self.http.get(format!("{}{}", self.cfg.ha_url, path)).bearer_auth(&self.cfg.ha_token)
    }

    async fn get_json(&self, path: &str) -> Result<Value> {
        Ok(self.req(path).send().await?.error_for_status()?.json().await?)
    }

    pub async fn music(&self) -> Result<Music> {
        let st = self.get_json(&format!("/api/states/{}", urlencoding::encode(&self.cfg.ha_media_player))).await?;
        Ok(music_from_state(&st, self.cfg.live_min_seconds))
    }

    pub async fn room(&self) -> Result<Room> {
        let st = self.get_json(&format!("/api/states/{}", urlencoding::encode(&self.cfg.ha_room_entity))).await?;
        let count = st["state"].as_str().and_then(|x| x.parse::<f64>().ok()).ok_or_else(|| anyhow!("estado no numérico"))?;
        Ok(Room { count: count as i64, ts: s(&st["last_updated"]) })
    }

    /// Imagen del reproductor servida por el puente (rutas locales de HA).
    pub async fn art(&self) -> Result<(Vec<u8>, String)> {
        let st = self.get_json(&format!("/api/states/{}", urlencoding::encode(&self.cfg.ha_media_player))).await?;
        let pic = st["attributes"]["entity_picture"].as_str().ok_or_else(|| anyhow!("sin imagen"))?;
        let path = if pic.starts_with('/') { pic.to_string() } else { reqwest::Url::parse(pic)?.path().to_string() };
        let r = self.req(&path).send().await?.error_for_status()?;
        let ctype = r.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("application/octet-stream").to_string();
        Ok((r.bytes().await?.to_vec(), ctype))
    }

    pub async fn events(&self, tz: &Tz) -> Result<Vec<Event>> {
        let now: DateTime<Utc> = Utc::now();
        let q = format!(
            "start={}&end={}",
            urlencoding::encode(&now.with_timezone(tz).to_rfc3339()),
            urlencoding::encode(&(now + Dur::days(45)).with_timezone(tz).to_rfc3339())
        );
        let (mut out, mut failed) = (Vec::new(), 0);
        for cal in &self.cfg.ha_calendars {
            match self.get_json(&format!("/api/calendars/{}?{}", urlencoding::encode(cal), q)).await {
                Ok(Value::Array(a)) => out.extend(a.iter().map(normalize_ha_event)),
                Ok(other) => {
                    tracing::error!("calendario HA {cal}: respuesta inesperada (se esperaba una lista): {}", other.to_string().chars().take(200).collect::<String>());
                    failed += 1;
                }
                Err(e) => {
                    tracing::error!("calendario HA {cal}: {e:#}");
                    failed += 1;
                }
            }
        }
        if failed == self.cfg.ha_calendars.len() {
            tracing::error!("calendario HA: fallaron los {failed} calendarios configurados");
            return Err(anyhow!("no se pudo leer ningún calendario"));
        }
        Ok(crate::model::finish_events(out, tz))
    }
}
