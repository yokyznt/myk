mod audio;
mod sistema;

use audio::{Fuente, Motor, Origen};
use serde::{Deserialize, Serialize};
use std::sync::atomic::Ordering;
use std::sync::Mutex;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, State, WindowEvent};

#[derive(Serialize, Deserialize, Clone)]
pub struct ProgCfg {
    pub exe: String,
    pub nombre: String,
    pub vol: f32,
    #[serde(default)]
    pub hwnd: isize,
    #[serde(default)]
    pub titulo: String,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Cfg {
    pub mic: String,
    pub mic_vol: f32,
    pub programas: Vec<ProgCfg>,
    pub salida: String,
    pub predeterminado: bool,
    pub activo: bool,
    pub anterior: String,
    pub con_windows: bool,
}

impl Default for Cfg {
    fn default() -> Self {
        Cfg { mic: String::new(), mic_vol: 1.0, programas: vec![], salida: String::new(), predeterminado: true, activo: false, anterior: String::new(), con_windows: false }
    }
}

struct App {
    cfg: Cfg,
    motor: Option<Motor>,
}

type Est<'a> = State<'a, Mutex<App>>;

fn ruta_cfg() -> std::path::PathBuf {
    let d = std::path::PathBuf::from(std::env::var("MYK_DATOS").or_else(|_| std::env::var("APPDATA").map(|a| a + "\\Myk")).unwrap_or_default());
    let _ = std::fs::create_dir_all(&d);
    d.join("config.json")
}

fn cargar() -> Cfg {
    let mut c: Cfg = std::fs::read(ruta_cfg()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let cab = sistema::cable();
    if c.salida.is_empty() {
        c.salida = cab.entrada.as_ref().map(|d| d.id.clone()).unwrap_or_default();
    }
    if c.mic.is_empty() {
        let def = sistema::predeterminado(true);
        let mics = sistema::dispositivos(true);
        let es_cable = |id: &str| cab.salida.as_ref().map(|d| d.id == id).unwrap_or(false);
        c.mic = if !def.is_empty() && !es_cable(&def) {
            def
        } else {
            mics.iter().filter(|d| d.activo && !es_cable(&d.id)).max_by_key(|d| d.nombre.contains("Voicemod")).map(|d| d.id.clone()).unwrap_or_default()
        };
    }
    c
}

fn guardar_cfg(c: &Cfg) {
    let _ = std::fs::write(ruta_cfg(), serde_json::to_vec_pretty(c).unwrap_or_default());
}

fn nombre_disp(id: &str, captura: bool) -> String {
    sistema::dispositivos(captura).into_iter().find(|d| d.id == id).map(|d| d.nombre).unwrap_or_else(|| "Micrófono".into())
}

fn arrancar(a: &mut App) {
    if let Some(m) = a.motor.take() {
        m.detener();
    }
    let c = &a.cfg;
    let mut o = Vec::new();
    if !c.mic.is_empty() {
        o.push((Origen::Mic(c.mic.clone()), Fuente::nueva("mic", &nombre_disp(&c.mic, true), c.mic_vol)));
    }
    for p in &c.programas {
        o.push((Origen::Programa(p.exe.clone(), p.hwnd), Fuente::nueva(&p.exe, &p.nombre, p.vol)));
    }
    let m = Motor::iniciar(o, c.salida.clone());
    callar(&m, c.activo);
    a.motor = Some(m);
    let cab = sistema::cable();
    if let (Some(e), Some(s)) = (cab.entrada, cab.salida) {
        let def = sistema::predeterminado(true);
        if a.cfg.predeterminado && e.id == a.cfg.salida && def != s.id {
            a.cfg.anterior = def;
            sistema::poner_predeterminado(&s.id);
        } else if !a.cfg.predeterminado {
            regresar(a);
        }
    }
}

fn callar(m: &Motor, activo: bool) {
    for f in m.fuentes.iter().filter(|f| f.id != "mic") {
        f.callar(!activo);
    }
}

fn regresar(a: &mut App) {
    if let Some(s) = sistema::cable().salida {
        if !a.cfg.anterior.is_empty() && sistema::predeterminado(true) == s.id {
            sistema::poner_predeterminado(&a.cfg.anterior);
        }
    }
}

fn parar(a: &mut App) {
    if let Some(m) = a.motor.take() {
        m.detener();
    }
    regresar(a);
}

#[derive(Serialize)]
struct Datos {
    cfg: Cfg,
    mics: Vec<sistema::Disp>,
    salidas: Vec<sistema::Disp>,
    cable_entrada: Option<sistema::Disp>,
    cable_salida: Option<sistema::Disp>,
    version: String,
}

#[tauri::command]
fn datos(app: AppHandle, st: Est) -> Datos {
    let cab = sistema::cable();
    let sal = cab.salida.as_ref().map(|s| s.id.clone()).unwrap_or_default();
    Datos {
        cfg: st.lock().unwrap().cfg.clone(),
        mics: sistema::dispositivos(true).into_iter().filter(|d| d.id != sal && d.activo).collect(),
        salidas: sistema::dispositivos(false).into_iter().filter(|d| d.activo).collect(),
        cable_entrada: cab.entrada,
        cable_salida: cab.salida,
        version: app.package_info().version.to_string(),
    }
}

#[tauri::command]
async fn programas() -> Vec<sistema::Prog> {
    tauri::async_runtime::spawn_blocking(sistema::ventanas).await.unwrap_or_default()
}

#[derive(Serialize)]
struct FuenteEst {
    id: String,
    nombre: String,
    pico: f32,
    estado: u8,
}

#[derive(Serialize)]
struct Estado {
    activo: bool,
    fuentes: Vec<FuenteEst>,
    salida: f32,
    salida_estado: u8,
}

#[tauri::command]
fn estado(st: Est) -> Estado {
    let a = st.lock().unwrap();
    match &a.motor {
        Some(m) => Estado {
            activo: a.cfg.activo,
            fuentes: m.fuentes.iter().map(|f| FuenteEst { id: f.id.clone(), nombre: f.nombre.clone(), pico: f.tomar_pico(), estado: f.estado.load(Ordering::Relaxed) }).collect(),
            salida: m.salida.tomar_pico(),
            salida_estado: m.salida.estado.load(Ordering::Relaxed),
        },
        None => Estado { activo: false, fuentes: vec![], salida: 0.0, salida_estado: 0 },
    }
}

#[tauri::command]
fn guardar(cfg: Cfg, st: Est) {
    let mut a = st.lock().unwrap();
    a.cfg = Cfg { activo: a.cfg.activo, anterior: a.cfg.anterior.clone(), con_windows: a.cfg.con_windows, ..cfg };
    arrancar(&mut a);
    guardar_cfg(&a.cfg);
}

#[tauri::command]
fn encender(si: bool, st: Est) -> bool {
    let mut a = st.lock().unwrap();
    a.cfg.activo = si;
    match &a.motor {
        Some(m) => callar(m, si),
        None => arrancar(&mut a),
    }
    guardar_cfg(&a.cfg);
    si
}

#[tauri::command]
fn volumen(id: String, v: f32, st: Est) {
    let mut a = st.lock().unwrap();
    if let Some(m) = &a.motor {
        if let Some(f) = m.fuentes.iter().find(|f| f.id == id) {
            f.poner_gan(v);
        }
    }
    if id == "mic" {
        a.cfg.mic_vol = v;
    } else if let Some(p) = a.cfg.programas.iter_mut().find(|p| p.exe == id) {
        p.vol = v;
    }
    guardar_cfg(&a.cfg);
}

#[tauri::command]
fn activar_cable() -> bool {
    let c = sistema::cable();
    let mut ok = true;
    for d in [c.entrada, c.salida].into_iter().flatten() {
        if !d.activo {
            ok &= sistema::activar(&d.id);
        }
    }
    ok
}

#[tauri::command]
async fn instalar_cable() -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let ps = "$ErrorActionPreference='Stop';$d=Join-Path $env:TEMP 'myk-cable';New-Item -ItemType Directory -Force $d|Out-Null;$z=Join-Path $d 'cable.zip';Invoke-WebRequest 'https://download.vb-audio.com/Download_CABLE/VBCABLE_Driver_Pack45.zip' -OutFile $z -UseBasicParsing;Expand-Archive $z $d -Force;Start-Process (Join-Path $d 'VBCABLE_Setup_x64.exe') -ArgumentList '-i','-h' -Verb RunAs -Wait";
    let st = tauri::async_runtime::spawn_blocking(move || std::process::Command::new("powershell").args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", ps]).creation_flags(0x08000000).status())
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    if st.success() {
        Ok(())
    } else {
        Err("No se pudo instalar".into())
    }
}

#[tauri::command]
fn con_windows(si: bool, st: Est) -> bool {
    use std::os::windows::process::CommandExt;
    let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
    let clave = "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    let mut c = std::process::Command::new("reg");
    if si {
        c.args(["add", clave, "/v", "Myk", "/t", "REG_SZ", "/d", &format!("\"{}\" --oculto", exe), "/f"]);
    } else {
        c.args(["delete", clave, "/v", "Myk", "/f"]);
    }
    let _ = c.creation_flags(0x08000000).status();
    let mut a = st.lock().unwrap();
    a.cfg.con_windows = si;
    guardar_cfg(&a.cfg);
    si
}

#[tauri::command]
fn salir_app(app: AppHandle) {
    salir(&app);
}

fn mostrar(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn soltar(app: &AppHandle) {
    if let Some(st) = app.try_state::<Mutex<App>>() {
        if let Ok(mut a) = st.lock() {
            parar(&mut a);
        }
    }
}

fn salir(app: &AppHandle) {
    soltar(app);
    app.exit(0);
}

async fn actualizar(app: AppHandle) {
    use tauri_plugin_updater::UpdaterExt;
    let Ok(u) = app.updater() else { return };
    loop {
        if let Ok(Some(n)) = u.check().await {
            if let Ok(b) = n.download(|_, _| {}, || {}).await {
                reabrir();
                soltar(&app);
                if n.install(b).is_ok() {
                    app.restart();
                }
            }
        }
        dormir(1800).await;
    }
}

async fn dormir(seg: u64) {
    let _ = tauri::async_runtime::spawn_blocking(move || std::thread::sleep(std::time::Duration::from_secs(seg))).await;
}

fn reabrir() {
    use std::os::windows::process::CommandExt;
    let Ok(exe) = std::env::current_exe() else { return };
    let ps = format!("Start-Sleep 5; while (Get-Process | ? {{ $_.Name -like '*setup*' -and $_.Path -like '*Temp*' }}) {{ Start-Sleep 1 }}; Start-Sleep 2; if (-not (Get-Process myk -ErrorAction SilentlyContinue)) {{ Start-Process '{}' '--oculto' }}", exe.display());
    let _ = std::process::Command::new("powershell").args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps]).creation_flags(0x08000000 | 0x00000008).spawn();
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let oculto = std::env::args().any(|a| a == "--oculto");
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| mostrar(app)))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .setup(move |app| {
            let mut a = App { cfg: cargar(), motor: None };
            arrancar(&mut a);
            guardar_cfg(&a.cfg);
            app.manage(Mutex::new(a));
            let abrir = MenuItem::with_id(app, "abrir", "Abrir Myk", true, None::<&str>)?;
            let cerrar = MenuItem::with_id(app, "salir", "Salir", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&abrir, &cerrar])?;
            TrayIconBuilder::with_id("myk")
                .icon(app.default_window_icon().cloned().unwrap())
                .tooltip("Myk")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, e| match e.id.as_ref() {
                    "abrir" => mostrar(app),
                    "salir" => salir(app),
                    _ => {}
                })
                .on_tray_icon_event(|t, e| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                        mostrar(t.app_handle());
                    }
                })
                .build(app)?;
            if !oculto {
                mostrar(app.handle());
            }
            if std::env::var("MYK_SIN_UPDATE").is_err() {
                tauri::async_runtime::spawn(actualizar(app.handle().clone()));
            }
            Ok(())
        })
        .on_window_event(|w, e| {
            if let WindowEvent::CloseRequested { api, .. } = e {
                api.prevent_close();
                let _ = w.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![datos, programas, estado, guardar, encender, volumen, activar_cable, instalar_cable, con_windows, salir_app])
        .build(tauri::generate_context!())
        .expect("myk")
        .run(|app, e| {
            if let tauri::RunEvent::Exit = e {
                soltar(app);
            }
        });
}


