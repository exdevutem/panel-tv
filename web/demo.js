/* Datos de ejemplo cuando el servidor no responde. */
function demoData(){
  const now = new Date(), iso = (days, h, m) => { const d = new Date(now); d.setDate(d.getDate()+days); d.setHours(h, m, 0, 0); return d.toISOString(); };
  const bd = (name, days) => { const d = new Date(now); d.setDate(d.getDate()+days); return {name, month:d.getMonth()+1, day:d.getDate(), days}; };
  return {
    ts: now.toISOString(), demo: true,
    sources: {music:'ok', calendar:'ok', notion:'ok', room:'ok'},
    music: {state:'playing', title:'Título de la canción en reproducción', artist:'Artista de ejemplo', album:'Álbum de ejemplo',
            art:null, duration:214, position:73, position_at:now.toISOString()},
    room: {count:4, ts:now.toISOString()},
    events: [
      {title:'Taller de electrónica básica', start:iso(0,18,30), end:iso(0,20,0), all_day:false, location:'Sala ExDev'},
      {title:'Reunión general del club', start:iso(2,17,0), end:iso(2,18,30), all_day:false, location:'Sala ExDev'},
      {title:'Charla: infraestructura y redes', start:iso(5,16,0), end:iso(5,17,30), all_day:false, location:'Auditorio Facultad de Ingeniería'},
      {title:'Jornada de bienvenida a trainees', start:iso(9,15,0), end:iso(9,17,0), all_day:false, location:'Sala ExDev'},
      {title:'Hackatón interno', start:iso(14,9,0).slice(0,10), end:iso(15,18,0).slice(0,10), all_day:true, location:'Laboratorio'},
      {title:'Cierre de semestre', start:iso(21,19,0), end:iso(21,21,0), all_day:false, location:'Por confirmar'}
    ],
    birthdays: [bd('Camila Rojas',0), bd('Matías Soto',3), bd('Valentina Pérez',9), bd('Ignacio Muñoz',17), bd('Javiera Díaz',26)],
    members: [
      {name:'Sofía Contreras', role:'Trainee', joined:iso(-3,12,0)},
      {name:'Benjamín Araya', role:'Trainee', joined:iso(-9,12,0)},
      {name:'Antonia Vega', role:'Miembro Activo', joined:iso(-24,12,0)},
      {name:'Felipe Sandoval', role:'Miembro Activo', joined:iso(-50,12,0)}
    ]
  };
}
export default demoData;
