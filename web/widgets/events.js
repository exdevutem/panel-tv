import { CONFIG, esc, head, ISO_LOGO, fmtParts, dayDiff, relDays } from '../util.js';

function render(data, el) {
  const list = data.events, src = data.sources.calendar;
  const pill = src === 'error' ? '<span class="pill off">Sin conexión</span>' : '';
  const evs = (list || []).slice(0, CONFIG.maxEvents);
  if (!evs.length) {
    el.innerHTML = head('cal', 'Próximos eventos', pill) +
      `<div class="empty"><img src="${ISO_LOGO}" alt=""><div>${src === 'off' ? 'Calendario no configurado' : src === 'error' ? 'No se pudo leer el calendario' : 'No hay eventos programados por ahora'}</div></div>`;
    return;
  }
  el.innerHTML = head('cal', 'Próximos eventos', pill) + '<div class="ev-list">' + evs.map((e, i) => {
    // Los eventos de día completo llegan como "YYYY-MM-DD": se fijan a mediodía UTC para que no cambien de día al mostrarse
    const s = new Date(e.all_day ? e.start + 'T12:00:00Z' : e.start), en = e.end ? new Date(e.all_day ? e.end + 'T12:00:00Z' : e.end) : null;
    const diff = dayDiff(s);
    let hora = 'Todo el día';
    if (!e.all_day) {
      hora = fmtParts(s, { hour: '2-digit', minute: '2-digit', hour12: false });
      if (en) hora += ' – ' + fmtParts(en, { hour: '2-digit', minute: '2-digit', hour12: false });
    }
    const meta = [hora, e.location].filter(Boolean).map(esc).join(' · ');
    return `<div class="ev ${i === 0 ? 'next' : ''}">
      <div class="d"><b>${fmtParts(s, { day: 'numeric' })}</b><span>${esc(fmtParts(s, { month: 'short' }).replace('.', ''))}</span></div>
      <div class="t"><h3>${esc(e.title || 'Evento')}</h3><p>${meta}</p></div>
      <div class="when">${esc(relDays(diff))}</div></div>`;
  }).join('') + '</div>';
}

export default { id: 'events', title: 'Próximos eventos', render };
