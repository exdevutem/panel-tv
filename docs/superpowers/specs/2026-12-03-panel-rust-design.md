# Panel TV ExDev: reescritura en Rust, widgets, admin con Google

## Intención
El panel se aloja en una VM y se ve solo dentro del club (TV). Hoy son `bridge.py`
(Python) y `panel.html` (monolito). Se quiere un servidor en Rust, un frontend
modular, un `/admin` con Google SSO y un "Conectar panel" para leer el calendario
y los contactos directamente desde la cuenta del club.

## Objetivos
- Misma funcionalidad actual: música (Home Assistant), contador de sala
  (`POST /api/room` + `PANEL_KEY`, o entidad HA), calendario, cumpleaños y últimos
  miembros (Notion), `/api/art`. Mismas variables de entorno, mismo JSON `/api/panel`
  (se amplía, no se rompe).
- Frontend en HTML/JS sin paso de build, un módulo por widget.
- Google SSO en `/admin`; "Conectar panel" con `exdev@utem.cl`.
- Calendario desde Google Calendar cuando el panel está conectado; si no, el
  de Home Assistant como hasta ahora.

## No objetivos
- No hay login en la vista de TV (`/`): es de red interna. Solo `/admin` exige sesión.
- No se gestionan usuarios fuera de Google Contacts.
- No se cambia Notion ni Home Assistant.

## Anti-objetivos
- Que reiniciar la VM obligue a reconectar Google.
- Que un cambio de etiqueta en Contactos requiera redeploy.
- Que RUT, teléfono u otros datos de Notion/Contactos lleguen al navegador
  (se mantiene la regla de privacidad actual; de Contactos solo se leen correo y etiquetas).

## Cambio posterior (decidido por el usuario)
Los roles y el acceso salen del **Directorio de Notion** (propiedad «Puesto de trabajo» + correo), no de
Google Contacts. La conexión con Google queda solo para Calendar (scope `calendar.readonly`); ya no se pide
`contacts.readonly`. Variables nuevas: `NOTION_EMAIL_PROPERTY` (por defecto `Correo`) y `ACCESS_ROLES`
(por defecto `Miembro Activo,Trainee,Veterano`). Quien figure como «Inactivo» nunca tiene acceso. El correo se
lee solo en el servidor para armar la lista de acceso y no se envía al navegador. Donde abajo dice
«Google Contacts», léase «Notion».

## Acceso (decidido por el usuario)
- `exdev@utem.cl` es administrador por defecto, fijo, no desactivable.
- Con esa cuenta se conecta el panel: scopes `calendar.readonly` y
  `contacts.readonly`, `access_type=offline`.
- Se leen los grupos de Google Contacts "Miembro Activo", "Trainee" y "Veterano" y los
  correos de cada contacto. En `/admin` hay un switch por grupo.
- Entra a `/admin` quien inicie sesión con Google y su correo esté en un grupo
  activado, o sea el administrador.
- Dos niveles: **administrador** gestiona switches de grupos, conexión con Google y
  calendarios; **miembro habilitado** gestiona widgets (mostrar/ocultar y orden).

## Enfoques considerados
1. **Rust monolítico (axum + tokio + reqwest/rustls + rusqlite), frontend estático
   con módulos ES.** Un binario, sin Node. *Elegido.*
2. Rust solo API + SPA con framework y build (Vite). Más pesado: añade Node al
   despliegue para un panel de TV.
3. Rust con plantillas server-side (Askama/Maud) para la vista. Las TV recargan datos
   por polling, así que JS en el cliente es más natural y mantiene los widgets independientes.

## Diseño
**Servidor** (`src/`): `main.rs`, `config.rs` (env), `store.rs` (SQLite), `google.rs`
(OAuth, Calendar, People), `ha.rs`, `notion.rs`, `panel.rs` (`/api/panel`), `admin.rs`
(rutas y sesión). Caché en memoria con "último valor conocido" como el actual.
Sesión: cookie firmada (HMAC con `SESSION_SECRET`), HttpOnly, SameSite=Lax, y
`state` en el flujo OAuth.

**SQLite** (`DATA_DIR`, por defecto `./data`): tabla `kv` (refresh token de Google,
calendarios elegidos), `groups` (nombre, resource name, habilitado), `members`
(correo, grupo), `widgets` (id, visible, orden). El archivo se crea con permisos 0600.

**Rutas**: `/` y `/static/*` (embebidos en el binario con `rust-embed`); `/api/panel`;
`/api/art`; `POST /api/room`; `/admin` (UI); `/auth/login`, `/auth/callback`,
`/auth/logout`; `/admin/api/*` (estado, grupos, widgets, calendarios, conectar,
desconectar, refrescar contactos). Contactos se refrescan cada 10 min y con un botón.

**Frontend** (`web/`): `index.html` carga `core.js` (reloj, polling, registro de widgets,
datos de ejemplo si no hay API) y `widgets/{music,room,events,birthdays,members}.js`,
cada uno exporta `{id, title, render(data), css}`. Agregar un widget es sumar un
archivo y registrarlo. `admin/` es otra página con su propio JS.

**Despliegue**: Dockerfile multi-etapa (cargo build → imagen mínima), volumen `/data`,
workflow ghcr.io actualizado. `bridge.py`, `pyproject.toml` y `uv.lock` se eliminan.

## Restricciones y supuestos (mis llamadas, a revisar)
- Google exige redirect HTTPS o `localhost`: `PUBLIC_URL` debe ser un dominio con TLS
  (proxy inverso en la VM) o se conecta por túnel a localhost. Se necesita crear
  un cliente OAuth en Google Cloud (tipo web) con ese redirect.
- Refresh token guardado en el SQLite sin cifrar, solo con permisos 0600 (VM interna).
- Los contactos deben tener el correo cargado; sin correo no se puede habilitar.
- Calendarios de Google: por defecto el principal; el administrador marca otros.
- Si Google no está conectado, el calendario sigue viniendo de Home Assistant.

## Lo que queda al implementador
Versiones exactas de crates, estilo visual de `/admin` (reutiliza el del panel),
pruebas (unitarias de parseo/permisos y un test de las rutas con mocks), manejo de
errores y logs.
