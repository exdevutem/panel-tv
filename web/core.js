/* Núcleo del panel: utilidades, registro de widgets, carga de datos y reloj.
   Cada widget vive en /widgets/<id>.js y exporta { id, title, render(data, el, ctx) }. */
import { CONFIG, $, fmtParts, dayKey, cap } from './util.js';
import demoData from './demo.js';
import music from './widgets/music.js';
import room from './widgets/room.js';
import events from './widgets/events.js';
import birthdays from './widgets/birthdays.js';
import members from './widgets/members.js';

/* Para sumar un widget: crear su archivo, importarlo aquí y agregarlo a esta lista
   (y su id en WIDGET_IDS del servidor, src/store.rs). */
const WIDGETS = [music, room, events, birthdays, members];

let DATA = null, DEMO = false, BRIDGE_OK = false;

function placeWidgets(layout) {
  // layout: [{id, visible, order}] desde el servidor; sin él, todos visibles en el orden por defecto
  const cfg = {};
  (layout || []).forEach(w => (cfg[w.id] = w));
  const ordered = [...WIDGETS].sort((a, b) => (cfg[a.id]?.order ?? 99) - (cfg[b.id]?.order ?? 99));
  const cols = [...document.querySelectorAll('main .col')];
  // El orden se reparte en posiciones fijas: 2 en la columna izquierda, 1 en la central y 2 en la derecha.
  const slots = [0, 0, 1, 2, 2];
  const want = cols.map(() => []);
  ordered.forEach((w, i) => {
    let el = $('w-' + w.id);
    if (!el) {
      el = document.createElement('section');
      el.id = 'w-' + w.id;
      el.className = 'card ' + (w.cls || w.id);
    }
    el.hidden = cfg[w.id]?.visible === false;
    want[slots[i]].push(el);
  });
  cols.forEach((col, c) => {
    const same = col.children.length === want[c].length && want[c].every((el, i) => col.children[i] === el);
    if (!same) want[c].forEach(el => col.appendChild(el)); // solo se mueve si cambió el orden (evita reiniciar animaciones)
  });
}

function renderStatus() {
  const s = (DATA && DATA.sources) || {};
  const item = (label, st) => `<span class="${st === 'ok' ? 'ok' : st === 'error' ? 'err' : ''}"><i></i>${label}</span>`;
  const bridge = DEMO ? '' : item('Puente', BRIDGE_OK ? 'ok' : 'error');
  $('status').innerHTML = bridge + item('Música', s.music) + item('Contador', s.room) + item('Calendario', s.calendar) + item('Notion', s.notion) +
    `<span>Actualizado ${fmtParts(new Date(), { hour: '2-digit', minute: '2-digit', second: '2-digit', hour12: false })}</span>`;
}

function render() {
  $('demoBadge').classList.toggle('on', DEMO);
  placeWidgets(DATA.widgets);
  for (const w of WIDGETS) {
    const el = $('w-' + w.id);
    if (!el || el.hidden) continue;
    try { w.render(DATA, el); } catch (e) { console.error('widget', w.id, e); } // un widget roto no afecta a los demás
  }
  renderStatus();
}

let loading = false;
async function load() {
  if (loading) return; // no apilar peticiones si el servidor responde lento
  loading = true;
  try {
    const r = await fetch(CONFIG.endpoint, { cache: 'no-store', signal: AbortSignal.timeout(15000) });
    if (!r.ok) throw new Error(r.status);
    DATA = await r.json(); DEMO = false; BRIDGE_OK = true;
  } catch (e) {
    BRIDGE_OK = false;
    if (!DATA || DEMO) { DATA = demoData(); DEMO = true; } // sin puente: ejemplo; con puente caído: se conserva lo último
  }
  loading = false;
  render();
}

function sessionStorageFlag() {
  try {
    if (sessionStorage.getItem('rl') === dayKey(new Date())) return true;
    sessionStorage.setItem('rl', dayKey(new Date()));
  } catch (e) {}
  return false;
}

function tickClock() {
  const n = new Date();
  $('time').textContent = fmtParts(n, { hour: '2-digit', minute: '2-digit', hour12: false });
  $('date').textContent = cap(fmtParts(n, { weekday: 'long', day: 'numeric', month: 'long' }));
  if (DATA) for (const w of WIDGETS) w.tick?.(DATA);
  const hm = fmtParts(n, { hour: '2-digit', minute: '2-digit', hour12: false });
  if (hm === CONFIG.reloadAt && !sessionStorageFlag()) location.reload();
}

let shift = [0, 0];
function fit() {
  const s = Math.min(innerWidth / 1920, innerHeight / 1080);
  $('stage').style.transform = `translate(${(innerWidth - 1920 * s) / 2 + shift[0] * s}px,${(innerHeight - 1080 * s) / 2 + shift[1] * s}px) scale(${s})`;
}
addEventListener('resize', fit); fit();
// Desplazamiento mínimo cada 5 min para cuidar paneles OLED
setInterval(() => { shift = [Math.round(Math.random() * 6 - 3), Math.round(Math.random() * 6 - 3)]; fit(); }, 300000);
addEventListener('keydown', e => {
  if (e.key === 'f' || e.key === 'F') { try { document.fullscreenElement ? document.exitFullscreen() : document.documentElement.requestFullscreen(); } catch (_) {} }
});

tickClock(); setInterval(tickClock, 1000);
load(); setInterval(load, CONFIG.pollMs);
