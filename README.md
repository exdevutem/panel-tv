# Panel TV · ExDev

Panel para la TV del club (Club de Desarrollo Experimental UTEM). Un servidor en Rust entrega el panel
(`/`) y un administrador (`/admin`) con inicio de sesión de Google. Pensado para una VM en la red interna.

## Qué muestra
Cada recuadro es un *widget* (`web/widgets/*.js`): música (Home Assistant), personas en la sala,
próximos eventos (Google Calendar o Home Assistant), cumpleaños y últimos miembros (Notion).
Para agregar uno: crear `web/widgets/<id>.js` (`export default { id, title, render(data, el) }`),
importarlo en `web/core.js` y agregar su id a `WIDGET_IDS` en `src/store.rs`.

## Variables de entorno
Ver `.env.example`. Las de Home Assistant, Notion, `PANEL_KEY` y `POST /api/room` funcionan igual que antes.

| Variable | Para qué |
|---|---|
| `LOG_LEVEL` | `error` (por defecto), `warn`, `info`, `debug`, `trace` u `off`. Con `error` se registra la causa de cada fallo de calendario, Home Assistant o Notion |
| `HA_INSECURE_TLS` | `true` para no verificar el certificado TLS de Home Assistant (autofirmado). Solo afecta a HA |
| `PUBLIC_URL` | URL con la que se accede al panel (`https://panel.club.cl`); define el redirect de Google |
| `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET` | Cliente OAuth de Google |
| `SESSION_SECRET` | Firma de cookies de sesión (si falta, se genera y guarda en `DATA_DIR`) |
| `DATA_DIR` | Carpeta de la base SQLite (token de Google, roles, widgets). Persistir como volumen |
| `NOTION_EMAIL_PROPERTY` | Propiedad del Directorio con el correo (por defecto `Correo`) |
| `ACCESS_ROLES` | Roles de «Puesto de trabajo» que pueden dar acceso (por defecto `Miembro Activo,Trainee,Veterano`) |

## Google (una sola vez)
1. En Google Cloud: crear un cliente OAuth tipo *Aplicación web*, activar **Google Calendar API**.
2. URI de redirección autorizado: `PUBLIC_URL/auth/callback`. Google exige **HTTPS** (o `http://localhost`):
   pon un proxy inverso con TLS delante de la VM, o entra por un túnel a `localhost`.
3. Iniciar sesión en `/admin` con `exdev@utem.cl` y pulsar **Conectar panel con Google**. El panel
   guarda el permiso (solo lectura de calendario) y sigue funcionando tras reiniciar.

## Acceso a /admin
- `exdev@utem.cl` es administrador fijo: conecta/desconecta Google, elige calendarios y activa roles.
- Las personas del Directorio de Notion con un rol activado (y un correo registrado) entran como
  *miembros*: solo pueden mostrar/ocultar y reordenar widgets. «Inactivo» nunca tiene acceso.
- Los roles se leen de Notion cada 10 minutos (o con «Actualizar desde Notion ahora»). Los correos solo
  se usan en el servidor.

## Ejecutar
```bash
cp .env.example .env   # completar
cargo run --release
```
Docker: `docker build -t panel-tv . && docker run -p 8080:8080 -v panel-data:/data --env-file .env panel-tv`.
Pruebas: `cargo test`.

## Instalar como servicio (Debian/Ubuntu con systemd)
Compila (`cargo build --release`), copia `target/release/panel-tv` a la VM y, como root:
```bash
sudo ./panel-tv install-service [--env-file /ruta/.env] [--user nombre]
```
Copia el binario a `/usr/local/bin`, crea el usuario `panel-tv`, guarda los datos en `/var/lib/panel-tv`,
las variables en `/etc/panel-tv/panel-tv.env` (si ya existe no se toca; sin `--env-file` usa `./.env`),
registra la unidad systemd, la activa al arranque y la inicia. Reinstalar actualiza el binario.
Todo en un paso (compila e instala/actualiza): `./scripts/deploy.sh [--env-file /ruta/.env]`.
Logs: `journalctl -u panel-tv -f`. Quitar: `sudo panel-tv uninstall-service [--purge]`.
