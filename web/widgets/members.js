import { CONFIG, esc, head, initials, ago } from '../util.js';

function render(data, el) {
  const list = data.members, src = data.sources.notion;
  const pill = src === 'error' ? '<span class="pill off">Sin conexión</span>' : '';
  const items = (list || []).slice(0, CONFIG.maxMembers);
  if (!items.length) {
    el.innerHTML = head('userplus', 'Últimos miembros', pill) +
      `<div class="empty"><div>${src === 'off' ? 'Notion no configurado' : src === 'error' ? 'No se pudo leer Notion' : 'Aún no hay miembros para mostrar'}</div></div>`;
    return;
  }
  el.innerHTML = head('userplus', 'Últimos miembros', pill) + '<div class="rows">' + items.map(m => `
    <div class="row">
      <div class="av">${esc(initials(m.name))}</div>
      <div class="n"><b>${esc(m.name)}</b><span>Se unió ${esc(ago(m.joined))}</span></div>
      <div class="tag">${esc(m.role || 'Miembro')}</div></div>`).join('') + '</div>';
}

export default { id: 'members', title: 'Últimos miembros', cls: 'mb', render };
