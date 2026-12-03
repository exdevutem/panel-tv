use crate::config::Config;
use crate::model::{Birthday, Member};
use anyhow::Result;
use chrono::{Datelike, NaiveDate};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

const NOTION_ORG: &str = "✨ ExDev ✨";

pub struct Notion {
    cfg: Arc<Config>,
    http: reqwest::Client,
}

impl Notion {
    pub fn new(cfg: Arc<Config>) -> Notion {
        let http = reqwest::Client::builder().timeout(Duration::from_secs(15)).build().unwrap();
        Notion { cfg, http }
    }

    pub async fn query(&self) -> Result<Vec<Value>> {
        let url = format!("{}/v1/data_sources/{}/query", self.cfg.notion_url, self.cfg.notion_ds);
        let (mut rows, mut cursor) = (Vec::new(), None::<String>);
        loop {
            let mut body = json!({"page_size": 100,
                "filter": {"property": "Organización", "multi_select": {"contains": NOTION_ORG}}});
            if let Some(c) = &cursor {
                body["start_cursor"] = json!(c);
            }
            let page: Value = self
                .http
                .post(&url)
                .bearer_auth(&self.cfg.notion_token)
                .header("Notion-Version", "2025-09-03")
                .json(&body)
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
            rows.extend(page["results"].as_array().cloned().unwrap_or_default());
            if page["has_more"].as_bool() != Some(true) {
                return Ok(rows);
            }
            cursor = page["next_cursor"].as_str().map(String::from);
            if cursor.is_none() {
                return Ok(rows);
            }
        }
    }
}

/// Nombre + apellido paterno: 'Nicolás Leonardo Soto Mardones' -> 'Nicolás Soto'.
pub fn short_name(full: &str) -> String {
    let t: Vec<&str> = full.split_whitespace().collect();
    if t.len() <= 2 {
        t.join(" ")
    } else {
        format!("{} {}", t[0], t[t.len() - 2])
    }
}

fn with_year(b: NaiveDate, year: i32) -> NaiveDate {
    b.with_year(year).unwrap_or_else(|| NaiveDate::from_ymd_opt(year, 2, 28).unwrap())
}

pub fn parse_notion(rows: &[Value], today: NaiveDate) -> (Vec<Birthday>, Vec<Member>) {
    let (mut birthdays, mut members) = (Vec::new(), Vec::new());
    for p in rows {
        let pr = &p["properties"];
        let title: String = pr["Nombre"]["title"]
            .as_array()
            .map(|a| a.iter().filter_map(|x| x["plain_text"].as_str()).collect())
            .unwrap_or_default();
        let roles: Vec<String> = pr["Puesto de trabajo"]["multi_select"]
            .as_array()
            .map(|a| a.iter().filter_map(|o| o["name"].as_str().map(String::from)).collect())
            .unwrap_or_default();
        if title.is_empty() || roles.iter().any(|r| r == "Inactivo") {
            continue;
        }
        let name = short_name(&title);
        if let Some(b) = pr["Cumpleaños"]["date"]["start"]
            .as_str()
            .and_then(|s| s.get(..10))
            .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
        {
            let mut nxt = with_year(b, today.year());
            if nxt < today {
                nxt = with_year(b, today.year() + 1);
            }
            birthdays.push(Birthday { name: name.clone(), month: b.month(), day: b.day(), days: (nxt - today).num_days() });
        }
        members.push(Member {
            name,
            role: roles.first().cloned().unwrap_or_else(|| "Miembro".into()),
            joined: p["created_time"].as_str().map(String::from),
        });
    }
    birthdays.sort_by_key(|b| b.days);
    members.sort_by(|a, b| b.joined.cmp(&a.joined));
    birthdays.truncate(8);
    members.truncate(8);
    (birthdays, members)
}
