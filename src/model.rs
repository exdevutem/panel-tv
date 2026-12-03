use serde::Serialize;

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Event {
    pub title: Option<String>,
    pub start: String,
    pub end: String,
    pub all_day: bool,
    pub location: Option<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Music {
    pub state: Option<String>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub art: Option<String>,
    pub live: bool,
    pub duration: Option<f64>,
    pub position: Option<f64>,
    pub position_at: Option<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Birthday {
    pub name: String,
    pub month: u32,
    pub day: u32,
    pub days: i64,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Member {
    pub name: String,
    pub role: String,
    pub joined: Option<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Room {
    pub count: i64,
    pub ts: Option<String>,
}

/// Resultado de una fuente: apagada (sin configurar), con datos o con error.
#[derive(Clone, Debug)]
pub enum Source<T> {
    Off,
    Ok(T),
    Error(String),
}

impl<T> Source<T> {
    pub fn status(&self) -> &'static str {
        match self {
            Source::Off => "off",
            Source::Ok(_) => "ok",
            Source::Error(_) => "error",
        }
    }
    pub fn data(&self) -> Option<&T> {
        match self {
            Source::Ok(v) => Some(v),
            _ => None,
        }
    }
}

/// Ordena por inicio, quita duplicados (título + inicio) y deja los 12 primeros.
pub fn finish_events(mut v: Vec<Event>, tz: &chrono_tz::Tz) -> Vec<Event> {
    use chrono::{DateTime, NaiveDate, NaiveDateTime, TimeZone};
    let key = |e: &Event| -> i64 {
        if let Ok(d) = DateTime::parse_from_rfc3339(&e.start) {
            return d.timestamp();
        }
        if let Ok(d) = NaiveDateTime::parse_from_str(&e.start, "%Y-%m-%dT%H:%M:%S") {
            return tz.from_local_datetime(&d).earliest().map(|x| x.timestamp()).unwrap_or(0);
        }
        NaiveDate::parse_from_str(&e.start, "%Y-%m-%d")
            .ok()
            .and_then(|d| tz.from_local_datetime(&d.and_hms_opt(0, 0, 0).unwrap()).earliest())
            .map(|x| x.timestamp())
            .unwrap_or(0)
    };
    v.sort_by_key(|e| key(e));
    let mut seen = std::collections::HashSet::new();
    v.retain(|e| seen.insert((e.title.clone(), e.start.clone())));
    v.truncate(12);
    v
}
