import { CONFIG, head, ISO_LOGO, ago } from '../util.js';

function render(data, el) {
  const r = data.room, src = data.sources.room;
  if (!r || src === 'off' || src === 'error') {
    el.innerHTML = head('users', 'En la sala', `<span class="pill off">${src === 'off' ? 'Sin configurar' : 'Sin conexión'}</span>`) +
      `<div class="empty"><img src="${ISO_LOGO}" alt=""><div>${src === 'off' ? 'El contador de personas aún no está conectado' : 'No se pudo leer el contador'}</div></div>`;
    return;
  }
  const age = (Date.now() - new Date(r.ts).getTime()) / 1000, stale = !(age <= CONFIG.roomStaleSec);
  const n = Math.max(0, parseInt(r.count) || 0);
  const dots = Array.from({ length: CONFIG.capacity }, (_, i) => `<i class="${!stale && i < n ? 'on' : ''}"></i>`).join('');
  el.innerHTML = head('users', 'En la sala', stale ? '<span class="pill off">Sin señal</span>' : '<span class="pill live">En vivo</span>') + `
    <div class="room-body">
      <div class="count ${stale ? 'stale' : ''}">${stale ? '–' : n}</div>
      <div class="count-label">${stale ? 'sin señal del contador' : n === 1 ? 'persona en la sala' : 'personas en la sala'}</div>
      <div class="dots">${dots}</div>
      <div class="updated">${stale ? 'Último dato ' + ago(r.ts) : 'Actualizado hace ' + Math.max(1, Math.round(age)) + ' s'}</div>
    </div>`;
}

export default { id: 'room', title: 'En la sala', render };
