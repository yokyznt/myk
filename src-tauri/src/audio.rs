use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use wasapi::{AudioClient, Direction, DeviceEnumerator, SampleType, StreamMode, WaveFormat};

const TASA: usize = 48000;
const PREVIO: usize = TASA / 50 * 2;
const TOPE: usize = TASA / 10 * 2;

pub struct Fuente {
    pub id: String,
    pub nombre: String,
    cola: Mutex<VecDeque<f32>>,
    listo: AtomicBool,
    gan: AtomicU32,
    pico: AtomicU32,
    pub estado: AtomicU8,
    callado: AtomicBool,
}

impl Fuente {
    pub fn nueva(id: &str, nombre: &str, gan: f32) -> Arc<Fuente> {
        Arc::new(Fuente { id: id.into(), nombre: nombre.into(), cola: Mutex::new(VecDeque::new()), listo: AtomicBool::new(false), gan: AtomicU32::new(gan.to_bits()), pico: AtomicU32::new(0), estado: AtomicU8::new(0), callado: AtomicBool::new(false) })
    }
    pub fn gan(&self) -> f32 {
        f32::from_bits(self.gan.load(Ordering::Relaxed))
    }
    pub fn poner_gan(&self, g: f32) {
        self.gan.store(g.clamp(0.0, 2.0).to_bits(), Ordering::Relaxed)
    }
    pub fn callar(&self, si: bool) {
        self.callado.store(si, Ordering::Relaxed)
    }
    pub fn tomar_pico(&self) -> f32 {
        f32::from_bits(self.pico.swap(0, Ordering::Relaxed))
    }
    fn marcar(&self, p: f32) {
        self.pico.fetch_max(p.min(1.0).to_bits(), Ordering::Relaxed);
    }
    fn empujar(&self, s: &[f32]) {
        let g = self.gan();
        self.marcar(s.iter().fold(0f32, |m, x| m.max(x.abs())) * g);
        let mut c = self.cola.lock().unwrap();
        c.extend(s.iter().copied());
        if c.len() > TOPE {
            let sobra = c.len() - PREVIO * 2;
            c.drain(..sobra);
        }
    }
    fn mezclar(&self, out: &mut [f32]) {
        let mut c = self.cola.lock().unwrap();
        if !self.listo.load(Ordering::Relaxed) {
            if c.len() < PREVIO {
                return;
            }
            self.listo.store(true, Ordering::Relaxed);
        }
        let g = if self.callado.load(Ordering::Relaxed) { 0.0 } else { self.gan() };
        let n = out.len().min(c.len());
        for (o, x) in out.iter_mut().zip(c.drain(..n)) {
            *o += x * g;
        }
        if n < out.len() {
            self.listo.store(false, Ordering::Relaxed);
        }
    }
    fn vaciar(&self) {
        self.cola.lock().unwrap().clear();
        self.listo.store(false, Ordering::Relaxed);
    }
}

pub enum Origen {
    Mic(String),
    Programa(String, isize),
}

pub struct Motor {
    parar: Arc<AtomicBool>,
    pub fuentes: Vec<Arc<Fuente>>,
    pub salida: Arc<Fuente>,
    hilos: Vec<JoinHandle<()>>,
}

fn formato() -> WaveFormat {
    WaveFormat::new(32, 32, SampleType::Float, TASA, 2, None)
}

fn modo(ms: i64) -> StreamMode {
    StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: ms * 10_000 }
}

fn capturar(mut cliente: AudioClient, f: &Fuente, parar: &AtomicBool, sigue: &dyn Fn() -> bool) -> Result<(), Box<dyn std::error::Error>> {
    cliente.initialize_client(&formato(), Direction::Capture, modo(20), None)?;
    let ev = cliente.set_get_eventhandle()?;
    let cap = cliente.get_audiocaptureclient()?;
    cliente.start_stream()?;
    f.estado.store(1, Ordering::Relaxed);
    let mut buf = vec![0u8; TASA * 8];
    let mut s: Vec<f32> = Vec::with_capacity(TASA * 2);
    let mut vuelta = 0u32;
    while !parar.load(Ordering::Relaxed) {
        let _ = ev.wait_for_event(100);
        while let Some(n) = cap.get_next_packet_size()? {
            if n == 0 {
                break;
            }
            let bytes = (n as usize * 8).min(buf.len());
            let (leidos, info) = cap.read_from_device(&mut buf[..bytes])?;
            s.clear();
            if info.flags.silent {
                s.resize(leidos as usize * 2, 0.0);
            } else {
                s.extend(buf[..leidos as usize * 8].chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])));
            }
            f.empujar(&s);
        }
        vuelta += 1;
        if vuelta % 20 == 0 && !sigue() {
            break;
        }
    }
    let _ = cliente.stop_stream();
    Ok(())
}

fn hilo_mic(id: String, f: Arc<Fuente>, parar: Arc<AtomicBool>) -> JoinHandle<()> {
    thread::spawn(move || {
        let _ = wasapi::initialize_mta();
        while !parar.load(Ordering::Relaxed) {
            let r = DeviceEnumerator::new().and_then(|e| e.get_device(&id)).and_then(|d| d.get_iaudioclient());
            match r {
                Ok(c) => {
                    if capturar(c, &f, &parar, &|| true).is_err() {
                        f.estado.store(2, Ordering::Relaxed);
                    }
                }
                Err(_) => f.estado.store(2, Ordering::Relaxed),
            }
            f.vaciar();
            espera(&parar, 1000);
        }
    })
}

fn hilo_programa(exe: String, hwnd: isize, f: Arc<Fuente>, parar: Arc<AtomicBool>) -> JoinHandle<()> {
    thread::spawn(move || {
        let _ = wasapi::initialize_mta();
        while !parar.load(Ordering::Relaxed) {
            let a = crate::sistema::arbol();
            let raiz = crate::sistema::pid_ventana(hwnd).map(|p| crate::sistema::raiz(p, &a)).filter(|p| a.get(p).map(|x| x.1 == exe).unwrap_or(false)).or_else(|| crate::sistema::pid_de(&exe, &a));
            match raiz {
                Some(r) => match AudioClient::new_application_loopback_client(crate::sistema::pid_audio(r, &a), true) {
                    Ok(c) => {
                        let pid = crate::sistema::pid_audio(r, &a);
                        let revisado = std::cell::Cell::new(std::time::Instant::now());
                        let sigue = || {
                            if !crate::sistema::vivo(r) {
                                return false;
                            }
                            if revisado.get().elapsed().as_secs() < 2 {
                                return true;
                            }
                            revisado.set(std::time::Instant::now());
                            crate::sistema::pid_audio(r, &crate::sistema::arbol()) == pid
                        };
                        if capturar(c, &f, &parar, &sigue).is_err() {
                            f.estado.store(2, Ordering::Relaxed);
                        } else {
                            f.estado.store(0, Ordering::Relaxed);
                        }
                    }
                    Err(_) => f.estado.store(2, Ordering::Relaxed),
                },
                None => f.estado.store(0, Ordering::Relaxed),
            }
            f.vaciar();
            espera(&parar, 1500);
        }
    })
}

fn espera(parar: &AtomicBool, ms: u64) {
    let mut t = 0;
    while t < ms && !parar.load(Ordering::Relaxed) {
        thread::sleep(Duration::from_millis(50));
        t += 50;
    }
}

fn reproducir(id: &str, fuentes: &[Arc<Fuente>], salida: &Fuente, parar: &AtomicBool) -> Result<(), Box<dyn std::error::Error>> {
    let mut cliente = DeviceEnumerator::new()?.get_device(id)?.get_iaudioclient()?;
    cliente.initialize_client(&formato(), Direction::Render, modo(30), None)?;
    let ev = cliente.set_get_eventhandle()?;
    let rend = cliente.get_audiorenderclient()?;
    cliente.start_stream()?;
    salida.estado.store(1, Ordering::Relaxed);
    let mut mezcla: Vec<f32> = Vec::new();
    let mut bytes: Vec<u8> = Vec::new();
    while !parar.load(Ordering::Relaxed) {
        let _ = ev.wait_for_event(100);
        let libres = cliente.get_available_space_in_frames()? as usize;
        if libres == 0 {
            continue;
        }
        mezcla.clear();
        mezcla.resize(libres * 2, 0.0);
        for f in fuentes {
            f.mezclar(&mut mezcla);
        }
        let mut p = 0f32;
        bytes.clear();
        for x in mezcla.iter() {
            let y = x.clamp(-1.0, 1.0);
            p = p.max(y.abs());
            bytes.extend_from_slice(&y.to_le_bytes());
        }
        salida.marcar(p);
        rend.write_to_device(&bytes, None)?;
    }
    let _ = cliente.stop_stream();
    Ok(())
}

impl Motor {
    pub fn iniciar(origenes: Vec<(Origen, Arc<Fuente>)>, salida_id: String) -> Motor {
        let parar = Arc::new(AtomicBool::new(false));
        let mut hilos = Vec::new();
        let mut fuentes = Vec::new();
        for (o, f) in origenes {
            hilos.push(match o {
                Origen::Mic(id) => hilo_mic(id, f.clone(), parar.clone()),
                Origen::Programa(exe, hwnd) => hilo_programa(exe, hwnd, f.clone(), parar.clone()),
            });
            fuentes.push(f);
        }
        let salida = Fuente::nueva("salida", "Salida", 1.0);
        {
            let (fs, s, p) = (fuentes.clone(), salida.clone(), parar.clone());
            hilos.push(thread::spawn(move || {
                let _ = wasapi::initialize_mta();
                while !p.load(Ordering::Relaxed) {
                    if reproducir(&salida_id, &fs, &s, &p).is_err() {
                        s.estado.store(2, Ordering::Relaxed);
                    }
                    espera(&p, 1000);
                }
            }));
        }
        Motor { parar, fuentes, salida, hilos }
    }

    pub fn detener(self) {
        self.parar.store(true, Ordering::Relaxed);
        for h in self.hilos {
            let _ = h.join();
        }
    }
}
