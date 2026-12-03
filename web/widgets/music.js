import { $, esc, head, ISO_LOGO, mmss } from '../util.js';

let current = null;

function render(data, el) {
  const m = data.music, src = data.sources.music;
  current = m;
  const playing = m && m.state === 'playing', paused = m && m.state === 'paused';
  // Directo: el servidor lo marca; si no, se deduce de una duración absurda (> 12 h)
  const live = !!m && (m.live === true || +m.duration > 43200);
  let pill = '<span class="pill off">Sin música</span>';
  if (playing) pill = `<span class="pill live">${live ? 'En vivo' : 'Sonando'}</span>`;
  else if (paused) pill = '<span class="pill">En pausa</span>';
  if (src === 'error') pill = '<span class="pill off">Sin conexión</span>';
  if (!m || !(playing || paused) || !m.title) {
    el.innerHTML = head('music', 'Música en vivo', pill) +
      `<div class="empty"><img src="${ISO_LOGO}" alt=""><div>${src === 'off' ? 'Música no configurada' : src === 'error' ? 'No se pudo consultar Home Assistant' : 'No hay nada sonando en la sala'}</div></div>`;
    return;
  }
  const art = m.art ? `<img class="cover" src="${esc(m.art)}" alt="" onerror="this.remove()">` : '';
  el.innerHTML = head('music', 'Música en vivo', pill) + `
    <div class="music-body">
      <div class="art"><img class="iso" src="${ISO_LOGO}" alt="">${art}</div>
      <div class="meta">
        <div class="track">${esc(m.title)}</div>
        ${m.artist ? `<div class="artist">${esc(m.artist)}</div>` : ''}
        ${m.album ? `<div class="album">${esc(m.album)}</div>` : ''}
        <div class="eq ${playing ? 'on' : ''}"><i></i><i></i><i></i><i></i><i></i></div>
      </div>
    </div>
    ${live
      ? '<div class="prog livebar"><span class="dot"></span><span>Transmisión en vivo</span></div>'
      : '<div class="prog"><span id="pPos">0:00</span><div class="bar"><i id="pBar"></i></div><span id="pDur">0:00</span></div>'}`;
  tick();
}

function tick() {
  const m = current;
  if (!m || !$('pBar')) return;
  const dur = +m.duration || 0;
  let pos = +m.position || 0;
  if (m.state === 'playing' && m.position_at) pos += (Date.now() - new Date(m.position_at).getTime()) / 1000;
  if (dur) pos = Math.min(pos, dur);
  $('pPos').textContent = mmss(pos);
  $('pDur').textContent = dur ? mmss(dur) : '--:--';
  $('pBar').style.width = dur ? (100 * pos / dur).toFixed(1) + '%' : '0%';
}

export default { id: 'music', title: 'Música en vivo', render, tick };
