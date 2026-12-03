import { CONFIG, esc, head, initials, relDays } from '../util.js';

const MESES = ['ene', 'feb', 'mar', 'abr', 'may', 'jun', 'jul', 'ago', 'sep', 'oct', 'nov', 'dic'];

function render(data, el) {
  const list = data.birthdays, src = data.sources.notion;
  const pill = src === 'error' ? '<span class="pill off">Sin conexión</span>' : '';
  const items = (list || []).slice(0, CONFIG.maxBirthdays);
  if (!items.length) {
    el.innerHTML = head('cake', 'Próximos cumpleaños', pill) +
      `<div class="empty"><div>${src === 'off' ? 'Notion no configurado' : src === 'error' ? 'No se pudo leer Notion' : 'No hay cumpleaños próximos'}</div></div>`;
    return;
  }
  el.innerHTML = head('cake', 'Próximos cumpleaños', pill) + '<div class="rows">' + items.map(b => `
    <div class="row ${b.days === 0 ? 'today' : ''}">
      <div class="av">${esc(initials(b.name))}</div>
      <div class="n"><b>${esc(b.name)}</b><span>${b.day} de ${MESES[b.month - 1]}</span></div>
      <div class="tag">${b.days === 0 ? '¡Hoy!' : esc(relDays(b.days))}</div></div>`).join('') + '</div>';
}

export default { id: 'birthdays', title: 'Próximos cumpleaños', cls: 'bd', render };
