//! Pequenas chamadas do Windows (unidades, espaco livre, administrador,
//! preferencia de GPU). Fora do Windows viram versoes vazias, para os testes.

use std::path::{Path, PathBuf};

/// `CREATE_NO_WINDOW`: inicia um programa de console sem abrir janela preta.
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Pastas do usuario onde jogos costumam ficar; vasculhadas primeiro.
pub fn user_folders() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        let home = PathBuf::from(home);
        for sub in ["Desktop", "Downloads", "Documents", "Games", "Jogos", "Área de Trabalho"] {
            let p = home.join(sub);
            if p.is_dir() {
                out.push(p);
            }
        }
        if let Some(od) = std::env::var_os("OneDrive") {
            for sub in ["Desktop", "Documents", "Área de Trabalho", "Documentos"] {
                let p = PathBuf::from(&od).join(sub);
                if p.is_dir() {
                    out.push(p);
                }
            }
        }
    }
    out
}

#[cfg(windows)]
pub fn drives() -> Vec<PathBuf> {
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    const DRIVE_REMOVABLE: u32 = 2;
    const DRIVE_FIXED: u32 = 3;
    let mask = unsafe { GetLogicalDrives() };
    let mut out = Vec::new();
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let letter = (b'A' + i as u8) as char;
        let root = format!("{letter}:\\");
        let wide: Vec<u16> = root.encode_utf16().chain(Some(0)).collect();
        let kind = unsafe { GetDriveTypeW(wide.as_ptr()) };
        if kind == DRIVE_FIXED || kind == DRIVE_REMOVABLE {
            out.push(PathBuf::from(root));
        }
    }
    out
}

#[cfg(not(windows))]
pub fn drives() -> Vec<PathBuf> {
    Vec::new()
}

#[cfg(windows)]
pub fn free_space(path: &Path) -> Option<u64> {
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let mut p = path.to_path_buf();
    while !p.exists() {
        p = p.parent()?.to_path_buf();
    }
    let wide: Vec<u16> = p.as_os_str().to_string_lossy().encode_utf16().chain(Some(0)).collect();
    let mut free: u64 = 0;
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
    if ok != 0 { Some(free) } else { None }
}

#[cfg(not(windows))]
pub fn free_space(_path: &Path) -> Option<u64> {
    None
}

/// Roda um programa como administrador (aparece o aviso do Windows) e espera
/// terminar. Devolve o codigo de saida.
#[cfg(windows)]
pub fn run_elevated(exe: &Path, args: &str) -> Result<u32, String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
    use windows_sys::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }
    let verb = w("runas");
    let file = w(&exe.to_string_lossy());
    let params = w(args);
    let dir = exe.parent().map(|d| w(&d.to_string_lossy()));
    unsafe {
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS;
        info.lpVerb = verb.as_ptr();
        info.lpFile = file.as_ptr();
        info.lpParameters = params.as_ptr();
        if let Some(d) = &dir {
            info.lpDirectory = d.as_ptr();
        }
        info.nShow = 0; // SW_HIDE: so o aviso do UAC aparece
        if ShellExecuteExW(&mut info) == 0 {
            return Err("O pedido de administrador foi cancelado.".into());
        }
        if info.hProcess.is_null() {
            return Err("O Windows não devolveu o processo.".into());
        }
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut code: u32 = 0;
        GetExitCodeProcess(info.hProcess, &mut code);
        CloseHandle(info.hProcess);
        Ok(code)
    }
}

#[cfg(not(windows))]
pub fn run_elevated(_exe: &Path, _args: &str) -> Result<u32, String> {
    Err("Só no Windows.".into())
}

#[cfg(windows)]
const GPU_PREF_KEY: &str = r"Software\Microsoft\DirectX\UserGpuPreferences";

/// Preferencia de GPU do Windows para um .exe (Configuracoes > Tela > Graficos):
/// `Some(2)` = alto desempenho.
#[cfg(windows)]
pub fn gpu_preference(exe: &Path) -> Option<u32> {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;
    let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey(GPU_PREF_KEY).ok()?;
    let v: String = key.get_value(exe.to_string_lossy().as_ref()).ok()?;
    v.split(';')
        .find_map(|p| p.trim().strip_prefix("GpuPreference="))
        .and_then(|n| n.parse().ok())
}

#[cfg(not(windows))]
pub fn gpu_preference(_exe: &Path) -> Option<u32> {
    None
}

#[cfg(windows)]
pub fn set_gpu_high_performance(exe: &Path) -> Result<(), String> {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(GPU_PREF_KEY).map_err(|e| e.to_string())?;
    key.set_value(exe.to_string_lossy().as_ref(), &"GpuPreference=2;").map_err(|e| e.to_string())
}

#[cfg(not(windows))]
pub fn set_gpu_high_performance(_exe: &Path) -> Result<(), String> {
    Err("Só no Windows.".into())
}

/// Abre uma pasta no Explorer ou um arquivo no programa padrao.
pub fn open_path(path: &Path) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer.exe").arg(path).spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("xdg-open").arg(path).spawn();
    }
}

pub fn open_url(url: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("cmd")
            .args(["/c", "start", "", url])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

pub fn open_in_notepad(path: &Path) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("notepad.exe").arg(path).spawn();
    }
    #[cfg(not(windows))]
    {
        open_path(path);
    }
}

/// Caixa de mensagem do Windows (para erros antes da janela abrir).
#[cfg(windows)]
pub fn message_box(title: &str, text: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
    let t: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    let m: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    unsafe {
        MessageBoxW(std::ptr::null_mut(), m.as_ptr(), t.as_ptr(), MB_OK | MB_ICONERROR);
    }
}

#[cfg(not(windows))]
pub fn message_box(title: &str, text: &str) {
    eprintln!("{title}: {text}");
}

/// Data e hora local para nomes de arquivo: "2026-12-08_02-31-05".
#[cfg(windows)]
pub fn local_stamp() -> String {
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    let mut t = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut t) };
    let t: windows_sys::Win32::Foundation::SYSTEMTIME = t;
    format!("{:04}-{:02}-{:02}_{:02}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

#[cfg(not(windows))]
pub fn local_stamp() -> String {
    // UTC (so para testes fora do Windows)
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let (days, rem) = ((secs / 86_400) as i64, secs % 86_400);
    // algoritmo civil_from_days (Howard Hinnant)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}_{:02}-{:02}-{:02}", rem / 3600, rem % 3600 / 60, rem % 60)
}

#[cfg(windows)]
fn known_folder(id: &windows_sys::core::GUID) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::SHGetKnownFolderPath;
    unsafe {
        let mut p: windows_sys::core::PWSTR = std::ptr::null_mut();
        if SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut p) != 0 || p.is_null() {
            return None;
        }
        let mut len = 0;
        while *p.add(len) != 0 {
            len += 1;
        }
        let s = std::ffi::OsString::from_wide(std::slice::from_raw_parts(p, len));
        CoTaskMemFree(p as _);
        Some(PathBuf::from(s))
    }
}

/// Onde os atalhos ficam: Area de Trabalho e Menu Iniciar > Programas.
#[cfg(windows)]
pub fn shortcut_paths() -> Vec<PathBuf> {
    use windows_sys::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Programs};
    [known_folder(&FOLDERID_Desktop), known_folder(&FOLDERID_Programs)]
        .into_iter()
        .flatten()
        .map(|d| d.join("VILAUNCHER.lnk"))
        .collect()
}

#[cfg(not(windows))]
pub fn shortcut_paths() -> Vec<PathBuf> {
    Vec::new()
}

pub fn shortcuts_exist() -> bool {
    let p = shortcut_paths();
    !p.is_empty() && p.iter().all(|x| x.is_file())
}

/// Cria (ou recria) os atalhos apontando para este .exe.
#[cfg(windows)]
pub fn create_shortcuts() -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let paths = shortcut_paths();
    if paths.is_empty() {
        return Err("Não foi possível achar a Área de Trabalho.".into());
    }
    // Caminhos vao por variavel de ambiente: nada de aspas na linha de comando.
    let script = "$ws = New-Object -ComObject WScript.Shell; \
        foreach ($p in $env:VIL_LNKS -split '\\|') { \
          $l = $ws.CreateShortcut($p); $l.TargetPath = $env:VIL_EXE; \
          $l.WorkingDirectory = Split-Path -Parent $env:VIL_EXE; \
          $l.IconLocation = $env:VIL_EXE + ',0'; $l.Description = 'VILAUNCHER - launcher para o LarpCity'; $l.Save() }";
    let encoded: String = {
        let bytes: Vec<u8> = script.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        base64(&bytes)
    };
    let lnks = paths.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>().join("|");
    let out = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand", &encoded])
        .env("VIL_EXE", &exe)
        .env("VIL_LNKS", lnks)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Não foi possível rodar o PowerShell: {e}"))?;
    if shortcuts_exist() {
        Ok(())
    } else {
        Err(format!("O Windows não criou os atalhos. {}", String::from_utf8_lossy(&out.stderr).trim()))
    }
}

#[cfg(not(windows))]
pub fn create_shortcuts() -> Result<(), String> {
    Err("Só no Windows.".into())
}

#[cfg_attr(not(windows), allow(dead_code))]
fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                s.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

/// Garante uma janela so. Se o launcher ja estiver aberto, traz a janela dele
/// para frente e devolve `false`.
#[cfg(windows)]
pub fn single_instance(window_title: &str, focus_existing: bool) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, SW_RESTORE, SetForegroundWindow, ShowWindow};
    let name: Vec<u16> = "Local\\VILAUNCHER-instancia".encode_utf16().chain(Some(0)).collect();
    unsafe {
        let h = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        if h.is_null() || GetLastError() != ERROR_ALREADY_EXISTS {
            return true; // o handle fica aberto ate o processo sair
        }
        // nao segura o mutex do outro processo, senao ele nunca some
        CloseHandle(h);
        if !focus_existing {
            return false;
        }
        let title: Vec<u16> = window_title.encode_utf16().chain(Some(0)).collect();
        let w = FindWindowW(std::ptr::null(), title.as_ptr());
        if !w.is_null() {
            ShowWindow(w, SW_RESTORE);
            SetForegroundWindow(w);
        }
        false
    }
}

#[cfg(not(windows))]
pub fn single_instance(_window_title: &str, _focus_existing: bool) -> bool {
    true
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_matches_reference() {
        assert_eq!(super::base64(b"Man"), "TWFu");
        assert_eq!(super::base64(b"Ma"), "TWE=");
        assert_eq!(super::base64(b"M"), "TQ==");
        assert_eq!(super::base64(b"hello world"), "aGVsbG8gd29ybGQ=");
    }

    #[cfg(windows)]
    #[test]
    fn windows_basics() {
        assert!(drives().iter().any(|d| d.to_string_lossy().starts_with('C')), "{:?}", drives());
        assert!(free_space(std::path::Path::new("C:\\")).unwrap_or(0) > 0);
        assert_eq!(shortcut_paths().len(), 2, "{:?}", shortcut_paths());
        let stamp = local_stamp();
        assert!(stamp.starts_with("20"), "{stamp}");
    }

    #[test]
    fn stamp_format() {
        let s = super::local_stamp();
        assert_eq!(s.len(), 19, "{s}");
        assert_eq!(&s[4..5], "-");
        assert_eq!(&s[10..11], "_");
    }
}
