#![allow(non_snake_case)]
use base64::Engine;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use wasapi::{Direction, DeviceEnumerator};
use windows::core::{BOOL, GUID, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, STILL_ACTIVE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[windows::core::interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: windows::core::IUnknown {
    fn r0(&self) -> HRESULT;
    fn r1(&self) -> HRESULT;
    fn r2(&self) -> HRESULT;
    fn r3(&self) -> HRESULT;
    fn r4(&self) -> HRESULT;
    fn r5(&self) -> HRESULT;
    fn r6(&self) -> HRESULT;
    fn r7(&self) -> HRESULT;
    fn r8(&self) -> HRESULT;
    fn r9(&self) -> HRESULT;
    fn SetDefaultEndpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
    fn SetEndpointVisibility(&self, id: PCWSTR, visible: i32) -> HRESULT;
}

const CLSID_POLICY: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

#[derive(Serialize, Clone)]
pub struct Disp {
    pub id: String,
    pub nombre: String,
    pub activo: bool,
}

#[derive(Serialize, Clone)]
pub struct Prog {
    pub exe: String,
    pub nombre: String,
    pub titulo: String,
    pub hwnd: isize,
    pub icono: String,
    pub suena: bool,
    pub activa: bool,
}

pub fn com() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

fn enumerador() -> Option<IMMDeviceEnumerator> {
    com();
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok() }
}

pub fn dispositivos(captura: bool) -> Vec<Disp> {
    let mut v = Vec::new();
    let Some(e) = enumerador() else { return v };
    let flujo = if captura { eCapture } else { eRender };
    unsafe {
        let Ok(col) = e.EnumAudioEndpoints(flujo, DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_DISABLED.0)) else { return v };
        for i in 0..col.GetCount().unwrap_or(0) {
            let Ok(d) = col.Item(i) else { continue };
            let estado = d.GetState().unwrap_or(DEVICE_STATE(0));
            if let Ok(w) = wasapi::Device::from_immdevice(d) {
                v.push(Disp { id: w.get_id().unwrap_or_default(), nombre: w.get_friendlyname().unwrap_or_default(), activo: estado == DEVICE_STATE_ACTIVE });
            }
        }
    }
    v.sort_by(|a, b| b.activo.cmp(&a.activo).then(a.nombre.cmp(&b.nombre)));
    v
}

pub fn predeterminado(captura: bool) -> String {
    let Some(e) = enumerador() else { return String::new() };
    unsafe {
        e.GetDefaultAudioEndpoint(if captura { eCapture } else { eRender }, eConsole)
            .ok()
            .and_then(|d| wasapi::Device::from_immdevice(d).ok())
            .and_then(|d| d.get_id().ok())
            .unwrap_or_default()
    }
}

fn politica() -> Option<IPolicyConfig> {
    com();
    unsafe { CoCreateInstance(&CLSID_POLICY, None, CLSCTX_ALL).ok() }
}

fn ancho(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn poner_predeterminado(id: &str) -> bool {
    let Some(p) = politica() else { return false };
    let w = ancho(id);
    unsafe { [eConsole, eMultimedia, eCommunications].iter().all(|r| p.SetDefaultEndpoint(PCWSTR(w.as_ptr()), *r).is_ok()) }
}

pub fn activar(id: &str) -> bool {
    let Some(p) = politica() else { return false };
    let w = ancho(id);
    unsafe { p.SetEndpointVisibility(PCWSTR(w.as_ptr()), 1).is_ok() }
}

pub struct Cable {
    pub entrada: Option<Disp>,
    pub salida: Option<Disp>,
}

pub fn cable() -> Cable {
    let es = |d: &Disp| d.nombre.contains("VB-Audio Virtual Cable") && !d.nombre.contains("16 Ch");
    let mejor = |v: Vec<Disp>, t: &str| {
        let v: Vec<Disp> = v.into_iter().filter(es).collect();
        v.iter().find(|d| d.nombre.contains(t)).or(v.first()).cloned()
    };
    Cable { entrada: mejor(dispositivos(false), "CABLE Input"), salida: mejor(dispositivos(true), "CABLE Output") }
}

pub fn arbol() -> HashMap<u32, (u32, String)> {
    let mut m = HashMap::new();
    unsafe {
        let Ok(h) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return m };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        if Process32FirstW(h, &mut e).is_ok() {
            loop {
                let n = String::from_utf16_lossy(&e.szExeFile[..e.szExeFile.iter().position(|c| *c == 0).unwrap_or(260)]).to_lowercase();
                m.insert(e.th32ProcessID, (e.th32ParentProcessID, n));
                if Process32NextW(h, &mut e).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(h);
    }
    m
}

pub fn raiz(pid: u32, a: &HashMap<u32, (u32, String)>) -> u32 {
    let mut p = pid;
    for _ in 0..64 {
        let Some((padre, exe)) = a.get(&p) else { break };
        match a.get(padre) {
            Some((_, e2)) if (e2 == exe || exe == "msedgewebview2.exe") && *padre != p => p = *padre,
            _ => break,
        }
    }
    p
}

pub fn pid_audio(r: u32, a: &HashMap<u32, (u32, String)>) -> u32 {
    let mut mejor: Option<(u32, f32)> = None;
    if let Ok(e) = DeviceEnumerator::new() {
        if let Ok(col) = e.get_device_collection(Direction::Render) {
            for i in 0..col.get_nbr_devices().unwrap_or(0) {
                let Ok(d) = col.get_device_at_index(i) else { continue };
                let Ok(sm) = d.get_iaudiosessionmanager() else { continue };
                let Ok(en) = sm.get_audiosessionenumerator() else { continue };
                for j in 0..en.get_count().unwrap_or(0) {
                    let Ok(s) = en.get_session(j) else { continue };
                    let pid = s.get_process_id().unwrap_or(0);
                    if pid == 0 || raiz(pid, a) != r {
                        continue;
                    }
                    let pico = s.get_audiometerinformation().and_then(|m| m.get_peak_value()).unwrap_or(0.0);
                    let mut p = pid;
                    while let Some((padre, exe)) = a.get(&p) {
                        match a.get(padre) {
                            Some((_, e2)) if e2 == exe && *padre != p => p = *padre,
                            _ => break,
                        }
                    }
                    if mejor.map(|(_, k)| pico > k).unwrap_or(true) {
                        mejor = Some((p, pico));
                    }
                }
            }
        }
    }
    mejor.map(|(p, _)| p).unwrap_or(r)
}

pub fn pid_de(exe: &str, a: &HashMap<u32, (u32, String)>) -> Option<u32> {
    let exe = exe.to_lowercase();
    let mut raices: Vec<u32> = a.iter().filter(|(_, (_, e))| *e == exe).map(|(p, _)| raiz(*p, a)).collect();
    raices.sort();
    raices.dedup();
    raices.into_iter().next()
}

pub fn vivo(pid: u32) -> bool {
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let mut c = 0u32;
        let ok = windows::Win32::System::Threading::GetExitCodeProcess(h, &mut c).is_ok() && c == STILL_ACTIVE.0 as u32;
        let _ = CloseHandle(h);
        ok
    }
}

fn ruta(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut b = [0u16; 1024];
        let mut n = b.len() as u32;
        let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n);
        let _ = CloseHandle(h);
        r.ok()?;
        Some(String::from_utf16_lossy(&b[..n as usize]))
    }
}

fn descripcion(ruta: &str) -> Option<String> {
    unsafe {
        let w = ancho(ruta);
        let t = GetFileVersionInfoSizeW(PCWSTR(w.as_ptr()), None);
        if t == 0 {
            return None;
        }
        let mut b = vec![0u8; t as usize];
        GetFileVersionInfoW(PCWSTR(w.as_ptr()), None, t, b.as_mut_ptr() as _).ok()?;
        let mut p: *mut std::ffi::c_void = std::ptr::null_mut();
        let mut n = 0u32;
        let q = ancho("\\VarFileInfo\\Translation");
        if !VerQueryValueW(b.as_ptr() as _, PCWSTR(q.as_ptr()), &mut p, &mut n).as_bool() || n < 4 {
            return None;
        }
        let tr = *(p as *const [u16; 2]);
        let q = ancho(&format!("\\StringFileInfo\\{:04x}{:04x}\\FileDescription", tr[0], tr[1]));
        if !VerQueryValueW(b.as_ptr() as _, PCWSTR(q.as_ptr()), &mut p, &mut n).as_bool() || n == 0 {
            return None;
        }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(p as *const u16, n as usize)).trim_end_matches('\0').trim().to_string();
        (!s.is_empty()).then_some(s)
    }
}

fn icono(ruta: &str) -> String {
    static CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    let c = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(s) = c.lock().unwrap().get(ruta) {
        return s.clone();
    }
    let s = unsafe { icono_png(ruta) }.map(|b| format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(b))).unwrap_or_default();
    c.lock().unwrap().insert(ruta.to_string(), s.clone());
    s
}

unsafe fn icono_png(ruta: &str) -> Option<Vec<u8>> {
    let w = ancho(ruta);
    let mut fi = SHFILEINFOW::default();
    if SHGetFileInfoW(PCWSTR(w.as_ptr()), FILE_FLAGS_AND_ATTRIBUTES(0), Some(&mut fi), std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_LARGEICON) == 0 || fi.hIcon.is_invalid() {
        return None;
    }
    let mut ii = ICONINFO::default();
    let ok = GetIconInfo(fi.hIcon, &mut ii).is_ok();
    let _ = DestroyIcon(fi.hIcon);
    if !ok {
        return None;
    }
    let mut bm = BITMAP::default();
    GetObjectW(ii.hbmColor.into(), std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as _));
    let (an, al) = (bm.bmWidth.max(1), bm.bmHeight.max(1));
    let mut bi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: an, biHeight: -al, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
        ..Default::default()
    };
    let mut px = vec![0u8; (an * al * 4) as usize];
    let dc = GetDC(None);
    let n = GetDIBits(dc, ii.hbmColor, 0, al as u32, Some(px.as_mut_ptr() as _), &mut bi, DIB_RGB_COLORS);
    ReleaseDC(None, dc);
    let _ = DeleteObject(ii.hbmColor.into());
    let _ = DeleteObject(ii.hbmMask.into());
    if n == 0 {
        return None;
    }
    let sin_alfa = px.chunks(4).all(|p| p[3] == 0);
    for p in px.chunks_mut(4) {
        p.swap(0, 2);
        if sin_alfa {
            p[3] = 255;
        }
    }
    let mut out = Vec::new();
    {
        let mut e = png::Encoder::new(&mut out, an as u32, al as u32);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        let mut wr = e.write_header().ok()?;
        wr.write_image_data(&px).ok()?;
    }
    Some(out)
}

unsafe extern "system" fn ventana_cb(h: HWND, l: LPARAM) -> BOOL {
    let v = &mut *(l.0 as *mut Vec<(isize, u32, String)>);
    if IsWindowVisible(h).as_bool() && GetWindow(h, GW_OWNER).map(|o| o.is_invalid()).unwrap_or(true) && (GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0) == 0 {
        let n = GetWindowTextLengthW(h);
        if n > 0 {
            let mut b = vec![0u16; n as usize + 1];
            let k = GetWindowTextW(h, &mut b);
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, Some(&mut pid));
            v.push((h.0 as isize, pid, String::from_utf16_lossy(&b[..k as usize])));
        }
    }
    BOOL(1)
}

const OCULTOS: &[&str] = &["explorer.exe", "applicationframehost.exe", "textinputhost.exe", "shellexperiencehost.exe", "searchhost.exe", "startmenuexperiencehost.exe", "systemsettings.exe", "myk.exe", "lockapp.exe", "audiodg.exe"];

pub fn pid_ventana(hwnd: isize) -> Option<u32> {
    unsafe {
        let h = HWND(hwnd as *mut _);
        if hwnd == 0 || !IsWindow(Some(h)).as_bool() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        (pid != 0).then_some(pid)
    }
}

pub fn ventanas() -> Vec<Prog> {
    com();
    let a = arbol();
    let mut sonando: HashSet<u32> = HashSet::new();
    let mut sesiones: Vec<u32> = Vec::new();
    if let Ok(e) = DeviceEnumerator::new() {
        if let Ok(col) = e.get_device_collection(Direction::Render) {
            for i in 0..col.get_nbr_devices().unwrap_or(0) {
                let Ok(d) = col.get_device_at_index(i) else { continue };
                let Ok(sm) = d.get_iaudiosessionmanager() else { continue };
                let Ok(en) = sm.get_audiosessionenumerator() else { continue };
                for j in 0..en.get_count().unwrap_or(0) {
                    let Ok(s) = en.get_session(j) else { continue };
                    let pid = s.get_process_id().unwrap_or(0);
                    let pico = s.get_audiometerinformation().and_then(|m| m.get_peak_value()).unwrap_or(0.0);
                    if pid == 0 {
                        continue;
                    }
                    let r = raiz(pid, &a);
                    if !sesiones.contains(&r) {
                        sesiones.push(r);
                    }
                    if pico > 0.0005 {
                        sonando.insert(r);
                    }
                }
            }
        }
    }
    let mut vs: Vec<(isize, u32, String)> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(ventana_cb), LPARAM(&mut vs as *mut _ as isize));
    }
    let mut out = Vec::new();
    let mut primera = true;
    for (h, pid, titulo) in vs {
        let r = raiz(pid, &a);
        let Some((_, exe)) = a.get(&r) else { continue };
        if OCULTOS.contains(&exe.as_str()) || titulo.trim().is_empty() {
            continue;
        }
        let ruta_exe = ruta(r).unwrap_or_default();
        let nombre = descripcion(&ruta_exe).unwrap_or_else(|| bonito(exe));
        let ic = if ruta_exe.is_empty() { String::new() } else { icono(&ruta_exe) };
        out.push(Prog { exe: exe.clone(), nombre, titulo, hwnd: h, icono: ic, suena: sonando.contains(&r), activa: primera });
        primera = false;
    }
    for r in sesiones {
        let Some((_, exe)) = a.get(&r) else { continue };
        if OCULTOS.contains(&exe.as_str()) || out.iter().any(|p| &p.exe == exe) {
            continue;
        }
        let ruta_exe = ruta(r).unwrap_or_default();
        let nombre = descripcion(&ruta_exe).unwrap_or_else(|| bonito(exe));
        let ic = if ruta_exe.is_empty() { String::new() } else { icono(&ruta_exe) };
        out.push(Prog { exe: exe.clone(), titulo: nombre.clone(), nombre: "En segundo plano".into(), hwnd: 0, icono: ic, suena: sonando.contains(&r), activa: false });
    }
    out
}

pub fn bonito(exe: &str) -> String {
    let s = exe.trim_end_matches(".exe");
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}
