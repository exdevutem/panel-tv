/* UI de /admin. Los miembros habilitados ven solo "Widgets"; el administrador ve también grupos y Google. */
const TITLES = { music: 'Música en vivo', room: 'En la sala', events: 'Próximos eventos', birthdays: 'Próximos cumpleaños', members: 'Últimos miembros' };
const $ = s => document.querySelector(s);
const el = (tag, attrs = {}, ...kids) => {
  const n = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) if (v == null || v === false) continue; else k.startsWith('on') ? n.addEventListener(k.slice(2), v) : k === 'class' ? (n.className = v) : n.setAttribute(k, v);
  n.append(...kids.flat().filter(x => x != null));
  return n;
};
let toastTimer;
function toast(msg, isErr = false) {
  const t = $('#toast'); t.textContent = msg; t.className = 'on' + (isErr ? ' err' : '');
  clearTimeout(toastTimer); toastTimer = setTimeout(() => (t.className = ''), 2600);
}
async function api(path, body) {
  const r = await fetch(path, body === undefined ? {} : { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
  if (r.status === 401) { location.href = '/auth/login'; throw new Error('sin sesión'); }
  const j = await r.json().catch(() => ({}));
  if (!r.ok) throw new Error(j.error || r.statusText);
  return j;
}
async function act(label, fn) {
  try { await fn(); toast(label); } catch (e) { toast(e.message, true); }
  await load();
}

function switchEl(checked, onChange, label) {
  const i = el('input', { type: 'checkbox', 'aria-label': label });
  i.checked = checked; i.addEventListener('change', () => onChange(i.checked));
  return el('label', { class: 'switch' }, i, el('span'));
}

function widgetsCard(s) {
  const list = [...s.widgets].sort((a, b) => a.order - b.order);
  const save = ws => act('Widgets guardados', () => api('/admin/api/widgets', { widgets: ws.map((w, i) => ({ ...w, order: i })) }));
  const move = (i, d) => { const ws = [...list]; [ws[i], ws[i + d]] = [ws[i + d], ws[i]]; save(ws); };
  return el('section', { class: 'card' },
    el('h2', {}, 'Widgets del panel'),
    el('p', { class: 'hint' }, 'Elige qué se muestra en la TV y en qué orden. El orden se reparte de izquierda a derecha: 2 en la primera columna, 1 en la central y 2 en la última.'),
    list.map((w, i) => el('div', { class: 'row' },
      el('span', { class: 'name' }, TITLES[w.id] || w.id),
      el('button', { class: 'btn icon', 'aria-label': 'Subir', ...(i === 0 ? { disabled: '' } : {}), onclick: () => move(i, -1) }, '↑'),
      el('button', { class: 'btn icon', 'aria-label': 'Bajar', ...(i === list.length - 1 ? { disabled: '' } : {}), onclick: () => move(i, 1) }, '↓'),
      switchEl(w.visible, v => save(list.map(x => (x.id === w.id ? { ...x, visible: v } : x))), 'Mostrar ' + (TITLES[w.id] || w.id)))));
}

function groupsCard(s) {
  return el('section', { class: 'card' },
    el('h2', {}, 'Acceso por rol'),
    el('p', { class: 'hint' }, 'Las personas con uno de estos roles en el Directorio de Notion («Puesto de trabajo») pueden entrar a /admin con su cuenta de Google cuando el rol está activado. Se comparan por correo y se actualizan cada 10 minutos. Quienes figuran como «Inactivo» nunca tienen acceso.'),
    s.groups.length ? s.groups.map(g => el('div', { class: 'row' },
      el('span', { class: 'name' }, g.name),
      el('span', { class: 'pill' + (g.enabled ? ' ok' : '') }, g.enabled ? 'Con acceso' : 'Sin acceso'),
      switchEl(g.enabled, v => act(v ? `${g.name}: acceso permitido` : `${g.name}: acceso desactivado`, () => api('/admin/api/groups/' + encodeURIComponent(g.name), { enabled: v })), 'Permitir acceso a ' + g.name)))
      : el('p', { class: 'muted' }, 'Aún no hay roles. Configura NOTION_TOKEN para leer el Directorio.'),
    el('div', { class: 'actions' }, el('button', { class: 'btn ghost', disabled: s.notion.configured ? null : '', onclick: () => act('Miembros actualizados desde Notion', () => api('/admin/api/refresh-members', {})) }, 'Actualizar desde Notion ahora')));
}

function googleCard(s) {
  const st = s.google.status;
  const pill = { connected: ['Conectado', 'ok'], disconnected: ['Sin conectar', ''], revoked: ['Acceso revocado', 'warn'] }[st];
  const cals = s.calendars.length ? el('div', {},
    el('h2', { style: 'margin-top:18px' }, 'Calendarios a mostrar'),
    s.calendars.map(c => el('div', { class: 'row' }, el('span', { class: 'name' }, c.name),
      switchEl(c.selected, v => act('Calendarios guardados', () => api('/admin/api/calendars', {
        selected: s.calendars.filter(x => (x.id === c.id ? v : x.selected)).map(x => x.id) })), 'Mostrar ' + c.name)))) : null;
  return el('section', { class: 'card' },
    el('h2', {}, 'Conexión con Google'),
    el('p', { class: 'hint' }, 'El panel lee el calendario con la cuenta del club (exdev@utem.cl). Si no está conectado, el calendario viene de Home Assistant.'),
    el('div', { class: 'row' }, el('span', { class: 'name' }, s.google.account || 'Cuenta del club'), el('span', { class: 'pill ' + pill[1] }, pill[0])),
    el('div', { class: 'actions' },
      el('form', { method: 'post', action: '/admin/connect' }, el('button', { class: 'btn', type: 'submit' }, st === 'connected' ? 'Volver a conectar' : 'Conectar panel con Google')),
      st === 'disconnected' ? null : el('button', { class: 'btn danger', onclick: () => confirm('¿Desconectar el panel de Google?') && act('Panel desconectado', () => api('/admin/api/disconnect', {})) }, 'Desconectar')),
    cals);
}

async function load() {
  const s = await api('/admin/api/state');
  $('#who').textContent = `${s.email} · ${s.role === 'admin' ? 'Administrador' : 'Miembro'}`;
  const app = $('#app'); app.replaceChildren(widgetsCard(s));
  if (s.role === 'admin') app.append(googleCard(s), groupsCard(s));
}
load().catch(e => ($('#app').textContent = e.message));
