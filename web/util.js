/* Utilidades compartidas por el núcleo y los widgets. */
export const CONFIG = {
  endpoint: '/api/panel',
  pollMs: 5000,             // cada cuánto se consulta el servidor
  tz: 'America/Santiago',   // zona horaria que se muestra
  locale: 'es-CL',
  capacity: 12,             // puntos del indicador de ocupación (solo visual)
  roomStaleSec: 90,         // tras estos segundos sin dato, "sin señal" en el contador
  maxEvents: 6,
  maxBirthdays: 5,
  maxMembers: 4,
  reloadAt: '04:00'         // recarga diaria para mantener el equipo estable
};

export const ISO_LOGO = '/img/iso.svg';
export const $ = id => document.getElementById(id);
export const esc = s => String(s ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
export const ICONS = {
  music:'<svg viewBox="0 0 24 24"><path d="M9 18V5l12-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/></svg>',
  users:'<svg viewBox="0 0 24 24"><path d="M17 21v-2a4 4 0 0 0-4-4H5a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/><path d="M23 21v-2a4 4 0 0 0-3-3.87"/><path d="M16 3.13a4 4 0 0 1 0 7.75"/></svg>',
  cal:'<svg viewBox="0 0 24 24"><rect x="3" y="4" width="18" height="18" rx="3"/><path d="M16 2v4M8 2v4M3 10h18"/></svg>',
  cake:'<svg viewBox="0 0 24 24"><path d="M20 21v-8a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8"/><path d="M4 16s1.5-1 4-1 3.5 2 6 2 4-1 6-1"/><path d="M2 21h20"/><path d="M12 11V8"/><path d="M12 4c-.8.9-.8 1.9 0 2.5.8-.6.8-1.6 0-2.5z"/></svg>',
  userplus:'<svg viewBox="0 0 24 24"><path d="M16 21v-2a4 4 0 0 0-4-4H5a4 4 0 0 0-4 4v2"/><circle cx="8.5" cy="7" r="4"/><path d="M20 8v6M23 11h-6"/></svg>'
};export const head = (icon, title, extra = '') => `<div class="card-h"><div class="ico">${ICONS[icon]}</div><h2>${title}</h2>${extra}</div>`;
export const fmtParts = (d, opts) => new Intl.DateTimeFormat(CONFIG.locale, { timeZone: CONFIG.tz, ...opts }).format(d);
export const dayKey = d => new Intl.DateTimeFormat('en-CA', { timeZone: CONFIG.tz }).format(d); // YYYY-MM-DD
export const dayDiff = (d, now = new Date()) => Math.round((Date.UTC(...dayKey(d).split('-').map((v, i) => i === 1 ? v - 1 : +v)) - Date.UTC(...dayKey(now).split('-').map((v, i) => i === 1 ? v - 1 : +v))) / 864e5);
export const cap = s => s.charAt(0).toUpperCase() + s.slice(1);
export const mmss = s => { s = Math.max(0, Math.floor(s || 0)); return Math.floor(s / 60) + ':' + String(s % 60).padStart(2, '0'); };
export const initials = n => { const p = String(n || '?').trim().split(/\s+/); return ((p[0] || '?')[0] + (p.length > 1 ? p[p.length - 1][0] : '')).toUpperCase(); };
export const relDays = n => n === 0 ? 'Hoy' : n === 1 ? 'Mañana' : n > 1 ? `En ${n} días` : `Hace ${-n} días`;
export const ago = iso => {
  const s = (Date.now() - new Date(iso).getTime()) / 1000;
  if (s < 3600) return `hace ${Math.max(1, Math.round(s / 60))} min`;
  if (s < 86400) return `hace ${Math.round(s / 3600)} h`;
  const d = Math.floor(s / 86400);
  if (d < 31) return d === 1 ? 'hace 1 día' : `hace ${d} días`;
  const m = Math.floor(d / 30);
  return m < 12 ? (m === 1 ? 'hace 1 mes' : `hace ${m} meses`) : (Math.floor(m / 12) === 1 ? 'hace 1 año' : `hace ${Math.floor(m / 12)} años`);
};
