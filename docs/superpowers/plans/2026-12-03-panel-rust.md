# Panel TV en Rust Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Reemplazar `bridge.py` + `panel.html` por un servidor Rust con frontend modular por widgets, `/admin` con Google SSO y "Conectar panel" (Calendar + Contactos).

**Architecture:** Un binario axum/tokio. `/api/panel` agrega HA, Notion y Google con caché de último valor conocido. SQLite (`DATA_DIR`) guarda el refresh token, grupos/miembros y configuración de widgets. Frontend estático embebido (`rust-embed`), módulos ES sin build.

**Tech Stack:** Rust (edition 2021), axum, tokio, reqwest (rustls), rusqlite (bundled), serde, chrono + chrono-tz, hmac/sha2, rust-embed, tower-http; tests con `cargo test` y `wiremock`.

**Spec:** `docs/superpowers/specs/2026-12-03-panel-rust-design.md`

## Global Constraints
- Mismas variables de entorno que `bridge.py` (`HA_URL`, `HA_TOKEN`, `HA_MEDIA_PLAYER`, `HA_CALENDARS`, `HA_ROOM_ENTITY`, `NOTION_TOKEN`, `NOTION_DATA_SOURCE`, `PANEL_KEY`, `LIVE_MIN_SECONDS`, `PORT`, `TZ_NAME`) más `PUBLIC_URL`, `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET`, `SESSION_SECRET`, `DATA_DIR` (por defecto `./data`).
- `/api/panel` conserva sus claves actuales (`music`, `room`, `events`, `birthdays`, `members`, `sources`, `ts`) y solo agrega `widgets`.
- Administrador fijo: `exdev@utem.cl`. Grupos: "Miembro Activo", "Trainee", "Veterano".
- Scopes de conexión: `calendar.readonly`, `contacts.readonly`, `access_type=offline`. Login normal: `openid email`.
- De Notion solo Nombre, Cumpleaños, Puesto de trabajo, Organización, fecha de creación. De Contactos solo correo y etiquetas.
- `/` y `/api/*` públicos (red interna); solo `/admin` y `/auth/*` usan sesión.
- Cookie de sesión HttpOnly, SameSite=Lax, firmada con HMAC-SHA256 de `SESSION_SECRET`. SQLite con permisos 0600.
- Sin Node ni paso de build para el frontend. Textos de interfaz en español.

> **Cambio (pedido del usuario durante la ejecución):** los roles/acceso se leen de Notion
> (`Notion::sync_access`, `parse_access`) en lugar de `Google::sync_contacts`; se elimina el scope de contactos.
> Ver la sección «Cambio posterior» de la spec.

## Review Focus
- Correo de sesión con otra capitalización que el del contacto: debe coincidir (comparación en minúsculas).
- Google devuelve `email_verified=false`: se rechaza el login.
- Refresh token revocado (`invalid_grant`): el panel cae a Home Assistant y `/admin` muestra "desconectado", sin 500.
- Reconexión sin `refresh_token` en la respuesta: se conserva el anterior.
- Contacto en varios grupos y uno desactivado: entra si cualquiera de sus grupos está activo.
- Evento de día completo con fin exclusivo y calendario sin eventos.
- POST de admin desde otro origen: se rechaza (comprobación de `Origin`).
- Cookie manipulada o vencida: se trata como sin sesión.
- 29 de febrero como cumpleaños en año no bisiesto.

---

### Task 1: Esqueleto, configuración y archivos estáticos
**Files:**
- Create: `Cargo.toml`, `src/main.rs`, `src/config.rs`, `src/web.rs`, `web/index.html` (placeholder), `tests/static_test.rs`
- Modify: `.gitignore` (`target/`, `data/`), `.env.example` (variables nuevas)

**Interfaces:**
- Produces: `Config::from_env() -> Config` (campos: todas las variables de Global Constraints, `tz: chrono_tz::Tz`, `ha_calendars: Vec<String>`); `Config::from_map(&HashMap<String,String>) -> Config` para tests; `AppState { cfg: Arc<Config>, ... }`; `pub fn app(state: AppState) -> axum::Router` en `main.rs` (lib + bin: `src/lib.rs` reexporta módulos).

- [ ] **Step 1:** Test `config_defaults_and_split` (`from_map` vacío → `port==8080`, `tz` America/Santiago, `live_min_seconds==43200`; `HA_CALENDARS="a, b"` → `["a","b"]`) y test `serves_index_at_root` (GET `/` → 200 `text/html`; GET `/nope` → 404) en `tests/static_test.rs` usando `tower::ServiceExt::oneshot`.
- [ ] **Step 2:** `cargo test` falla (no compila).
- [ ] **Step 3:** Implementar `config.rs` y `web.rs` (handler con `rust-embed` sobre `web/`, `/` → `index.html`, tipos MIME por extensión).
- [ ] **Step 4:** `cargo test` pasa.
- [ ] **Step 5:** Commit `feat: esqueleto axum, config y estáticos`.

### Task 2: Almacenamiento SQLite
**Files:** Create `src/store.rs`, `tests/store_test.rs`

**Interfaces:**
- Produces: `Store::open(dir: &Path) -> Result<Store>` (crea archivo 0600 y tablas `kv`, `groups`, `members`, `widgets`); `kv_get(&self,&str)->Option<String>`, `kv_set`, `kv_del`; `upsert_groups(&[GroupRow])`, `set_group_enabled(name:&str, bool)`, `groups() -> Vec<GroupRow{name,resource,enabled}>`; `replace_members(&[(String /*email lowercase*/, String /*group*/)])`; `is_member_enabled(email:&str) -> bool`; `widgets() -> Vec<WidgetCfg{id,visible,order}>`, `set_widgets(&[WidgetCfg])`.
- Consumes: nada.

- [ ] **Step 1:** Tests: `group_toggle_controls_membership` (miembro en grupo desactivado → false; activarlo → true; en dos grupos, uno activo → true), `email_match_is_case_insensitive`, `kv_roundtrip_and_delete`, `db_file_mode_is_0600`, `widgets_default_order_when_empty` (devuelve los 5 ids `music,room,events,birthdays,members` visibles y en ese orden).
- [ ] **Step 2:** Verificar que fallan.
- [ ] **Step 3:** Implementar con `rusqlite` (`Mutex<Connection>`); los grupos nuevos entran desactivados.
- [ ] **Step 4:** Pasan.
- [ ] **Step 5:** Commit.

### Task 3: Lógica pura portada (Notion, música, eventos HA)
**Files:** Create `src/notion.rs`, `src/ha.rs`, `tests/parse_test.rs`

**Interfaces:**
- Produces: `short_name(&str)->String`; `parse_notion(rows:&[serde_json::Value], today:NaiveDate) -> (Vec<Birthday>, Vec<Member>)` (máx. 8 cada uno; mismos campos que Python: `name,month,day,days` / `name,role,joined`); `Notion::query(&self)->Result<Vec<Value>>` (paginado, filtro Organización "✨ ExDev ✨", Notion-Version 2025-09-03); `music_from_state(&Value, live_min:u64)->Music`; `Ha::{music(), room(), events(cals,&Tz)}`; `Event{title,start,end,all_day,location}` con `normalize_ha_event(&Value)->Event` (fin de día completo menos un día).
- Consumes: `Config` (Task 1).

- [ ] **Step 1:** Tests portando la lógica de `bridge.py`: `short_name_drops_middle_names` ("Nicolás Leonardo Soto Mardones"→"Nicolás Soto"), `inactive_members_are_skipped`, `birthday_feb29_non_leap_uses_feb28`, `birthdays_sorted_by_days_until`, `live_stream_clears_duration_and_position` (duración 99999>43200), `remote_art_url_passthrough_local_art_uses_api_art`, `ha_all_day_end_is_inclusive`.
- [ ] **Step 2:** Fallan.
- [ ] **Step 3:** Implementar; las llamadas HTTP con `reqwest` y timeout 8 s (HA) / 15 s (Notion). Test de HTTP con `wiremock` para `Notion::query` paginando 2 páginas.
- [ ] **Step 4:** Pasan.
- [ ] **Step 5:** Commit.

### Task 4: `/api/panel`, `/api/art`, `/api/room` y caché
**Files:** Create `src/cache.rs`, `src/panel.rs`, `tests/panel_test.rs`; Modify `src/main.rs` (rutas)

**Interfaces:**
- Produces: `Cache::get_or_refresh<T: Clone>(key, ttl, fut) -> Result<T>` que ante error devuelve el último valor conocido; `GET /api/panel` → JSON con las claves de Global Constraints y `widgets: [{id,visible,order}]`; `POST /api/room` (`X-Panel-Key` si `PANEL_KEY`, `count` 0–999 → 200, si no 400/401); `GET /api/art`.
- Consumes: `Ha`, `Notion`, `Store::widgets()`, y un trait `CalendarSource { async fn events(&self) -> SourceResult<Vec<Event>> }` (impl HA aquí; Task 7 agrega la de Google y elige).

- [ ] **Step 1:** Tests con wiremock como HA: `panel_reports_off_without_tokens` (`sources.* == "off"`), `room_post_requires_key_when_set` (401 sin clave, 200 con clave, 400 con `count: 1000`), `cache_serves_last_good_on_error`, `panel_json_has_widgets_key`.
- [ ] **Step 2:** Fallan.
- [ ] **Step 3:** Implementar (TTL: eventos 60 s, Notion 600 s).
- [ ] **Step 4:** Pasan.
- [ ] **Step 5:** Commit.

### Task 5: Frontend modular de la TV
**Files:** Create `web/index.html`, `web/core.js`, `web/style.css`, `web/widgets/{music,room,events,birthdays,members}.js`, `web/demo.js`; Modify `tests/static_test.rs`

**Interfaces:**
- Produces: contrato de widget `export default { id, title, render(data, el) }`; `core.js` registra widgets, hace polling de `/api/panel` (mismo intervalo que `panel.html`), aplica `data.widgets` (visibilidad y orden) y usa `demo.js` si la API no responde ("Datos de ejemplo").
- Consumes: JSON de Task 4.

- [ ] **Step 1:** Test Rust `embeds_all_widget_files` (GET de cada archivo de `web/widgets/*.js` → 200 `text/javascript`) y `index_has_no_inline_script`.
- [ ] **Step 2:** Falla.
- [ ] **Step 3:** Portar `panel.html` (HTML/CSS/JS actual, 487 líneas) a esos archivos sin cambiar el aspecto; un widget por archivo; el reloj queda en `core.js`.
- [ ] **Step 4:** Pasa. Verificar a mano con Playwright (screenshot `deviceScaleFactor:1`) contra el servidor con datos de ejemplo y contra `panel.html` original; deben verse iguales.
- [ ] **Step 5:** Commit.

### Task 6: Sesión, login con Google y autorización
**Files:** Create `src/session.rs`, `src/auth.rs`, `tests/auth_test.rs`

**Interfaces:**
- Produces: `Session::sign(email,&secret,expires)->String` / `Session::verify(&str,&secret,now)->Option<Session{email}>`; `enum Role { Admin, Member }`; `role_for(store:&Store, email:&str) -> Option<Role>` (`exdev@utem.cl` → Admin siempre); rutas `/auth/login` (redirige a Google con `state` aleatorio guardado en cookie), `/auth/callback`, `/auth/logout`; extractores `RequireMember` y `RequireAdmin`; middleware que rechaza POST/PUT/DELETE con `Origin` distinto de `PUBLIC_URL`.
- Consumes: `Store::is_member_enabled`, `Config`.

- [ ] **Step 1:** Tests: `tampered_cookie_is_rejected`, `expired_cookie_is_rejected`, `admin_is_fixed_even_with_all_groups_off`, `member_in_disabled_group_is_denied`, `email_case_insensitive_role`, `callback_rejects_state_mismatch`, `callback_rejects_unverified_email` (Google mockeado con wiremock: token endpoint + userinfo), `post_with_foreign_origin_is_403`.
- [ ] **Step 2:** Fallan.
- [ ] **Step 3:** Implementar el flujo code con `reqwest` a `oauth2.googleapis.com/token` y `openidconnect/v1/userinfo` (URLs base configurables para tests).
- [ ] **Step 4:** Pasan.
- [ ] **Step 5:** Commit.

### Task 7: Conectar panel: Calendar y Contactos
**Files:** Create `src/google.rs`, `tests/google_test.rs`; Modify `src/panel.rs` (elegir fuente de calendario), `src/main.rs` (tarea de refresco cada 10 min)

**Interfaces:**
- Produces: `Google::connect_url(state)->String`, `Google::finish_connect(code)->Result<()>` (solo acepta si el correo autenticado es `exdev@utem.cl`; guarda `refresh_token` en `kv`, conservando el anterior si no llega uno nuevo); `Google::disconnect()`; `Google::status()->Connected|Disconnected|Revoked`; `Google::calendars()->Vec<CalInfo{id,name,selected}>`; `Google::events()->Result<Vec<Event>>` (calendarios elegidos, por defecto `primary`, próximos 45 días, máx. 12, sin duplicados); `Google::sync_contacts()->Result<()>` (contactGroups → nombres "Miembro Activo"/"Trainee"/"Veterano", `people.connections` con `emailAddresses,memberships`; `upsert_groups` + `replace_members`); impl de `CalendarSource` que usa Google si está conectado y, si no o si falla con `invalid_grant`, Home Assistant.
- Consumes: `Store`, `Event`, `CalendarSource`.

- [ ] **Step 1:** Tests con wiremock: `finish_connect_rejects_other_account`, `reconnect_without_refresh_token_keeps_old`, `invalid_grant_marks_revoked_and_falls_back_to_ha`, `contacts_in_two_groups_map_both`, `contacts_without_email_are_skipped`, `all_day_event_end_is_inclusive`, `empty_calendar_returns_empty_list`, `ignores_labels_outside_the_three_groups`.
- [ ] **Step 2:** Fallan.
- [ ] **Step 3:** Implementar; access token en memoria con renovación al vencer.
- [ ] **Step 4:** Pasan.
- [ ] **Step 5:** Commit.

### Task 8: API y UI de `/admin`
**Files:** Create `src/admin.rs`, `web/admin/index.html`, `web/admin/admin.js`, `tests/admin_test.rs`

**Interfaces:**
- Produces: `GET /admin` (sin sesión → redirige a `/auth/login`; sesión sin rol → 403 con mensaje); `GET /admin/api/state` (`{email, role, google:{status}, groups, calendars, widgets}`, las secciones de admin solo para Admin); `POST /admin/api/widgets` (Member+); `POST /admin/api/groups/{name}` `{enabled}`, `POST /admin/api/calendars` `{selected:[id]}`, `POST /admin/connect` (redirige a Google), `POST /admin/api/disconnect`, `POST /admin/api/refresh-contacts` (solo Admin).
- Consumes: `RequireMember`, `RequireAdmin`, `Store`, `Google`.

- [ ] **Step 1:** Tests: `member_can_edit_widgets_not_groups` (403 en grupos), `admin_toggles_group_and_access_changes` (activar "Trainee" permite entrar a un trainee en la siguiente petición), `state_hides_admin_sections_from_members`, `no_session_redirects_to_login`.
- [ ] **Step 2:** Fallan.
- [ ] **Step 3:** Implementar rutas y la UI (lista de widgets con mostrar/ocultar y subir/bajar; para admin, switches de grupos, estado y botón Conectar/Desconectar, selección de calendarios). Reutilizar `style.css`.
- [ ] **Step 4:** Pasan. Probar en Playwright el flujo con Google mockeado (URLs base apuntando a un servidor local) y capturar pantalla de `/admin`.
- [ ] **Step 5:** Commit.

### Task 9: Despliegue y limpieza
**Files:** Rewrite `Dockerfile`, `.github/workflows/docker.yml`, `.dockerignore`; Create `README.md`; Delete `bridge.py`, `panel.html`, `pyproject.toml`, `uv.lock`

- [ ] **Step 1:** Dockerfile multi-etapa (builder `rust:1` → `debian:stable-slim` con `ca-certificates` y `tzdata`), usuario no root, `VOLUME /data`, `DATA_DIR=/data`, `HEALTHCHECK` contra `/`.
- [ ] **Step 2:** Ajustar workflow (mismo registro ghcr.io, ejecutar `cargo test` antes de publicar).
- [ ] **Step 3:** README: variables, crear el cliente OAuth en Google Cloud (redirect `PUBLIC_URL/auth/callback`, activar Calendar API y People API), proxy HTTPS en la VM, flujo "Conectar panel".
- [ ] **Step 4:** Eliminar los archivos de Python. `docker build .` termina sin error y el contenedor responde 200 en `/`.
- [ ] **Step 5:** Commit.

---
## Self-review
- Cobertura de la spec: funcionalidad actual (T3–T5), widgets (T5), SSO y dos niveles (T6, T8), Conectar panel y fallback a HA (T7), persistencia (T2), despliegue y borrado de Python (T9).
- Tipos: `Event`, `CalendarSource`, `Store::is_member_enabled`, `Role` se definen antes de usarse.
