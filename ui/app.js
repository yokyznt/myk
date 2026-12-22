const T = window.__TAURI__
const inv = T.core.invoke
const win = T.window.getCurrentWindow()
const $ = (s) => document.querySelector(s)
const N = 18
let D = null
let cfg = null
let progsVivos = []
let timer = null

const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c])

function medidor(el) {
  if (el.children.length) return
  el.innerHTML = Array.from({ length: N }, (_, i) => `<i class="${i >= N - 3 ? 'rojo' : ''}"></i>`).join('')
}

function pintar(el, p) {
  if (!el) return
  medidor(el)
  const db = p > 0 ? 20 * Math.log10(p) : -100
  const n = Math.max(0, Math.min(N, Math.round(((db + 54) / 54) * N)))
  const prev = Number(el.dataset.n || 0)
  const v = n >= prev ? n : Math.max(n, prev - 1)
  el.dataset.n = v
  Array.from(el.children).forEach((d, i) => d.classList.toggle('on', i < v))
}

function ico(p) {
  return p.icono ? `<img src="${p.icono}" alt="">` : `<span class="ico">${esc((p.nombre || '?')[0])}</span>`
}

function opciones(sel, lista, actual) {
  sel.innerHTML = lista.map((d) => `<option value="${esc(d.id)}">${esc(d.nombre)}</option>`).join('')
  if (actual && !lista.some((d) => d.id === actual)) sel.insertAdjacentHTML('afterbegin', `<option value="${esc(actual)}">Desconectado</option>`)
  sel.value = actual || ''
}

function vivo(c) {
  return progsVivos.find((x) => x.exe === c.exe && (x.hwnd === c.hwnd || !c.hwnd || !x.hwnd)) || null
}

function iconoDe(exe) {
  const p = progsVivos.find((x) => x.exe === exe)
  return p ? p.icono : ''
}

function render() {
  $('#ver').textContent = 'v' + D.version
  opciones($('#mic'), D.mics, cfg.mic)
  opciones($('#salida'), D.salidas, cfg.salida)
  $('[data-vol="mic"]').value = Math.round(cfg.mic_vol * 100)
  $('#pred').checked = cfg.predeterminado
  $('#conWin').checked = cfg.con_windows
  $('#progs').innerHTML = cfg.programas.map((p) => `
    <div class="prog" data-id="${esc(p.exe)}">
      ${ico({ icono: iconoDe(p.exe), nombre: p.nombre })}
      <div class="prog-nom"><b>${esc((vivo(p) || p).titulo || p.nombre)}</b><small data-est></small></div>
      <button class="quitar" data-quitar="${esc(p.exe)}" title="Quitar">×</button>
      <div class="medidor" data-med="${esc(p.exe)}"></div>
      <input type="range" min="0" max="200" step="1" value="${Math.round(p.vol * 100)}" data-vol="${esc(p.exe)}">
    </div>`).join('')
  $('#vacio').hidden = cfg.programas.length > 0
  document.querySelectorAll('.medidor').forEach(medidor)
  aviso()
  final()
}

function aviso() {
  const a = $('#aviso')
  const e = D.cable_entrada
  const s = D.cable_salida
  if (!e || !s) {
    a.hidden = false
    $('#avisoTxt').textContent = 'Falta el micrófono virtual (VB-CABLE, gratis). Myk lo instala por ti; Windows pedirá permiso.'
    $('#avisoBtn').textContent = 'INSTALAR'
    $('#avisoBtn').onclick = instalar
  } else if (!e.activo || !s.activo) {
    a.hidden = false
    $('#avisoTxt').textContent = 'El micrófono virtual está desactivado en Windows.'
    $('#avisoBtn').textContent = 'ACTIVAR'
    $('#avisoBtn').onclick = activar
  } else a.hidden = true
}

function final() {
  const s = D.cable_salida
  const usaCable = D.cable_entrada && cfg.salida === D.cable_entrada.id
  $('#final').innerHTML = usaCable && s
    ? (cfg.predeterminado ? 'Tu voz siempre pasa. El botón solo calla las ventanas. Windows usa <b>' + esc(s.nombre) + '</b> como micrófono; si Discord o el juego tiene otro elegido, pon ese.' : 'Tu voz siempre pasa. El botón solo calla las ventanas. En Discord o el juego elige <b>' + esc(s.nombre) + '</b>.')
    : 'Se manda a la salida elegida en Ajustes.'
}

async function cargar() {
  D = await inv('datos')
  cfg = D.cfg
  render()
  inv('programas').then((l) => { progsVivos = l; render() })
}

async function guardar() {
  await inv('guardar', { cfg })
  final()
}

async function instalar() {
  const b = $('#avisoBtn')
  b.disabled = true
  b.textContent = 'INSTALANDO…'
  try {
    await inv('instalar_cable')
    $('#avisoTxt').textContent = 'Listo. Si no aparece, reinicia la PC.'
  } catch {
    $('#avisoTxt').textContent = 'No se pudo instalar. Revisa tu internet y acepta el permiso de Windows.'
  }
  b.disabled = false
  await cargar()
}

async function activar() {
  const ok = await inv('activar_cable')
  if (!ok) $('#avisoTxt').textContent = 'Windows no dejó activarlo. Ábrelo en Sonido › Grabación › clic derecho › Habilitar.'
  await cargar()
}

function poder(on) {
  $('#power').setAttribute('aria-pressed', on)
  $('#powerTxt').textContent = on ? 'SE OYE' : 'CALLADO'
}

const textos = { 0: 'No está abierto', 1: '', 2: 'No se pudo escuchar' }

async function sondear() {
  if (document.hidden) return
  const e = await inv('estado').catch(() => null)
  if (!e) return
  poder(e.activo)
  pintar($('#medSalida'), e.salida)
  const vistos = new Set()
  for (const f of e.fuentes) {
    vistos.add(f.id)
    pintar(document.querySelector(`[data-med="${CSS.escape(f.id)}"]`), f.pico)
    const est = document.querySelector(`.prog[data-id="${CSS.escape(f.id)}"] [data-est]`)
    if (est) {
      est.textContent = textos[f.estado] ?? ''
      est.classList.toggle('err', f.estado === 2)
    }
  }
  document.querySelectorAll('.prog').forEach((p) => p.classList.toggle('callado', !e.activo))
}

async function abrirHoja() {
  $('#hoja').hidden = false
  $('#buscar').value = ''
  $('#lista').innerHTML = '<small class="vacio">Buscando…</small>'
  progsVivos = await inv('programas')
  lista()
  $('#buscar').focus()
}

function lista() {
  const q = $('#buscar').value.trim().toLowerCase()
  const l = progsVivos.filter((p) => !q || p.titulo.toLowerCase().includes(q) || p.nombre.toLowerCase().includes(q) || p.exe.includes(q))
  $('#lista').innerHTML = l.length ? l.map((p) => {
    const puesto = cfg.programas.some((x) => x.exe === p.exe && (x.hwnd === p.hwnd || !x.hwnd))
    const tag = puesto ? 'AGREGADA' : p.activa ? 'ACTIVA' : p.suena ? 'SONANDO' : ''
    return `<button class="item${puesto ? ' puesto' : ''}${p.activa ? ' activa' : ''}" data-h="${p.hwnd}">${ico(p)}<span class="item-txt"><b>${esc(p.titulo)}</b><small>${esc(p.nombre)}</small></span><small class="${p.suena || p.activa ? 'suena' : ''}">${tag}</small></button>`
  }).join('') : '<small class="vacio">Ninguna ventana con ese nombre.</small>'
}

$('#lista').addEventListener('click', async (ev) => {
  const b = ev.target.closest('[data-h]')
  if (!b) return
  const p = progsVivos.find((x) => String(x.hwnd) === b.dataset.h)
  const i = cfg.programas.findIndex((x) => x.exe === p.exe)
  const misma = i >= 0 && (cfg.programas[i].hwnd === p.hwnd || !cfg.programas[i].hwnd)
  if (misma) cfg.programas.splice(i, 1)
  else if (i >= 0) Object.assign(cfg.programas[i], { hwnd: p.hwnd, titulo: p.titulo, nombre: p.nombre })
  else cfg.programas.push({ exe: p.exe, nombre: p.nombre, titulo: p.titulo, hwnd: p.hwnd, vol: 1 })
  lista()
  render()
  await guardar()
})

$('#buscar').addEventListener('input', lista)
$('#hojaX').onclick = () => { $('#hoja').hidden = true }
$('#hoja').addEventListener('click', (e) => { if (e.target.id === 'hoja') $('#hoja').hidden = true })
$('#mas').onclick = abrirHoja

$('#progs').addEventListener('click', async (e) => {
  const b = e.target.closest('[data-quitar]')
  if (!b) return
  cfg.programas = cfg.programas.filter((p) => p.exe !== b.dataset.quitar)
  render()
  await guardar()
})

document.addEventListener('input', (e) => {
  const id = e.target.dataset && e.target.dataset.vol
  if (!id) return
  const v = e.target.value / 100
  if (id === 'mic') cfg.mic_vol = v
  else { const p = cfg.programas.find((x) => x.exe === id); if (p) p.vol = v }
  inv('volumen', { id, v })
})

$('#mic').onchange = (e) => { cfg.mic = e.target.value; guardar() }
$('#salida').onchange = (e) => { cfg.salida = e.target.value; guardar() }
$('#pred').onchange = (e) => { cfg.predeterminado = e.target.checked; guardar() }
$('#conWin').onchange = (e) => inv('con_windows', { si: e.target.checked })
$('#salir').onclick = () => inv('salir_app')
$('#ajTit').onclick = () => { const a = $('#ajustes'); a.hidden = !a.hidden; $('#ajSigno').textContent = a.hidden ? '+' : '−' }

$('#power').onclick = async () => {
  const on = $('#power').getAttribute('aria-pressed') !== 'true'
  poder(on)
  await inv('encender', { si: on })
  D = await inv('datos')
  final()
}

document.querySelectorAll('[data-v]').forEach((b) => {
  b.onclick = () => {
    const v = b.dataset.v
    if (v === 'min') win.minimize()
    else if (v === 'max') win.toggleMaximize()
    else win.hide()
  }
})

document.addEventListener('visibilitychange', () => { if (!document.hidden) cargar() })
cargar()
timer = setInterval(sondear, 70)
