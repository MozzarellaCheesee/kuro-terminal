use std::ffi::OsStr;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread;

use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, STILL_ACTIVE};
use windows::Win32::Storage::FileSystem::{ReadFile, WriteFile};
use windows::Win32::System::Console::{
    COORD, ClosePseudoConsole, CreatePseudoConsole, HPCON, ResizePseudoConsole,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Pipes::{CreatePipe, PeekNamedPipe};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ, RegGetValueW,
};
use windows::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetExitCodeProcess,
    InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
    PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, PROCESS_INFORMATION, STARTUPINFOEXW, TerminateProcess,
    UpdateProcThreadAttribute,
};
use windows::core::{HRESULT, PCSTR, PCWSTR, PWSTR};

type FnCreatePseudoConsole = unsafe extern "system" fn(COORD, HANDLE, HANDLE, u32, *mut HPCON) -> HRESULT;
type FnResizePseudoConsole = unsafe extern "system" fn(HPCON, COORD) -> HRESULT;
type FnClosePseudoConsole = unsafe extern "system" fn(HPCON);

struct ConPtyApi {
    create: FnCreatePseudoConsole,
    resize: FnResizePseudoConsole,
    close: FnClosePseudoConsole,
    is_modern_dll: bool,
}

static CONPTY_API: OnceLock<Option<ConPtyApi>> = OnceLock::new();

fn modern_conpty() -> Option<&'static ConPtyApi> {
    CONPTY_API
        .get_or_init(|| unsafe {
            let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
            let dll_path = exe_dir.join("conpty.dll");
            let wide = to_wide_null(&dll_path.to_string_lossy());
            let module = LoadLibraryW(PCWSTR(wide.as_ptr())).ok()?;
            let c_ptr = GetProcAddress(module, PCSTR(b"CreatePseudoConsole\0".as_ptr()))?;
            let r_ptr = GetProcAddress(module, PCSTR(b"ResizePseudoConsole\0".as_ptr()))?;
            let cl_ptr = GetProcAddress(module, PCSTR(b"ClosePseudoConsole\0".as_ptr()))?;
            Some(ConPtyApi {
                create: std::mem::transmute(c_ptr),
                resize: std::mem::transmute(r_ptr),
                close: std::mem::transmute(cl_ptr),
                is_modern_dll: true,
            })
        })
        .as_ref()
}

/// Signal message format used by Windows OpenConsole / ITerminalHandoff signal pipe.
#[repr(C)]
#[derive(Clone, Copy)]
struct PtyResizeSignal {
    signal_id: u16,
    width: u16,
    height: u16,
}

const PTY_SIGNAL_RESIZE_WINDOW: u16 = 8;

/// Wrapper for either a locally spawned ConPTY or a Windows 11 handed-off ConPTY.
pub struct ConPty {
    hpcon: Option<HPCON>,
    /// Signal pipe when attached via ITerminalHandoff instead of local HPCON
    handoff_signal: Option<HANDLE>,
    handoff_ref: Option<HANDLE>,
    handoff_server: Option<HANDLE>,
    child_process: Option<HANDLE>,
    input_write: HANDLE,
    alive: Arc<AtomicBool>,
}

unsafe impl Send for ConPty {}
unsafe impl Sync for ConPty {}

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

fn read_reg_path(root: HKEY, subkey: &str, value: &str) -> Option<String> {
    unsafe {
        let sk = to_wide_null(subkey);
        let vn = to_wide_null(value);
        let mut size: u32 = 0;
        let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ;
        if RegGetValueW(root, PCWSTR(sk.as_ptr()), PCWSTR(vn.as_ptr()), flags, None, None, Some(&mut size)).is_err()
            || size < 2
        {
            return None;
        }
        let mut buf = vec![0u16; (size as usize / 2) + 1];
        if RegGetValueW(
            root,
            PCWSTR(sk.as_ptr()),
            PCWSTR(vn.as_ptr()),
            flags,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut size),
        )
        .is_ok()
        {
            let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            return Some(String::from_utf16_lossy(&buf[..len]));
        }
        None
    }
}

fn build_environment_block(extra: &[(&str, &str)]) -> Vec<u16> {
    let mut vars: Vec<(String, String)> = std::env::vars().collect();

    // Always merge live Machine + User PATH from Registry so freshly installed tools work immediately
    let sys_path = read_reg_path(
        HKEY_LOCAL_MACHINE,
        r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
        "Path",
    )
    .unwrap_or_default();
    let usr_path = read_reg_path(HKEY_CURRENT_USER, "Environment", "Path").unwrap_or_default();
    let cur_path = std::env::var("PATH").unwrap_or_default();
    let mut merged_parts: Vec<String> = Vec::new();
    for src in [&sys_path, &usr_path, &cur_path] {
        for part in src.split(';').map(str::trim).filter(|s| !s.is_empty()) {
            if !merged_parts.iter().any(|p| p.eq_ignore_ascii_case(part)) {
                merged_parts.push(part.to_string());
            }
        }
    }
    let merged_path = merged_parts.join(";");
    if let Some(slot) = vars.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case("PATH")) {
        slot.1 = merged_path;
    } else {
        vars.push(("PATH".into(), merged_path));
    }

    // Remove WT_SESSION / WEZTERM vars so fastfetch and shells identify Kuro natively
    vars.retain(|(k, _)| {
        !k.eq_ignore_ascii_case("WT_SESSION")
            && !k.eq_ignore_ascii_case("WT_PROFILE_ID")
            && !k.eq_ignore_ascii_case("WEZTERM_PANE")
            && !k.eq_ignore_ascii_case("WEZTERM_EXECUTABLE")
    });

    for &(k, v) in extra {
        if let Some(slot) = vars.iter_mut().find(|(ek, _)| ek.eq_ignore_ascii_case(k)) {
            slot.1 = v.to_string();
        } else {
            vars.push((k.to_string(), v.to_string()));
        }
    }
    vars.sort_by(|a, b| a.0.to_ascii_uppercase().cmp(&b.0.to_ascii_uppercase()));
    let mut block: Vec<u16> = Vec::new();
    for (k, v) in vars {
        if k.is_empty() || k.contains('=') {
            continue;
        }
        let entry = format!("{}={}", k, v);
        block.extend(OsStr::new(&entry).encode_wide());
        block.push(0);
    }
    block.push(0);
    block
}

/// Coalesces OpenConsole's 1-byte VT drips (e.g. fastfetch emits ~1,200 1-byte writes)
/// into frame-sized chunks (<=4ms window) to prevent per-byte term.lock() / WM_PAINT stalls.
fn run_pty_reader_loop<F>(h: HANDLE, alive: Arc<AtomicBool>, on_output: F)
where
    F: Fn(Vec<u8>) + Send + 'static,
{
    let mut buf = vec![0u8; 65536];
    let mut batch = Vec::with_capacity(65536);
    unsafe {
        loop {
            let mut n: u32 = 0;
            if ReadFile(h, Some(&mut buf), Some(&mut n), None).is_err() || n == 0 {
                break;
            }
            batch.clear();
            batch.extend_from_slice(&buf[..n as usize]);

            let deadline = std::time::Instant::now() + std::time::Duration::from_millis(4);
            let mut empty_waits = 0u8;
            while batch.len() < 65536 {
                let mut avail: u32 = 0;
                if PeekNamedPipe(h, None, 0, None, Some(&mut avail), None).is_err() {
                    break;
                }
                if avail > 0 {
                    empty_waits = 0;
                    let want = (avail as usize).min(65536 - batch.len()).min(buf.len());
                    let mut got: u32 = 0;
                    if ReadFile(h, Some(&mut buf[..want]), Some(&mut got), None).is_err() || got == 0 {
                        break;
                    }
                    batch.extend_from_slice(&buf[..got as usize]);
                } else if empty_waits < 2 && std::time::Instant::now() < deadline {
                    empty_waits += 1;
                    if empty_waits == 1 {
                        std::thread::yield_now();
                    } else {
                        std::thread::sleep(std::time::Duration::from_millis(1));
                    }
                } else {
                    break;
                }
            }

            on_output(batch.clone());
        }
        alive.store(false, Ordering::SeqCst);
        let _ = CloseHandle(h);
    }
}

impl ConPty {
    pub fn spawn<F>(
        command: &str,
        cwd: Option<&str>,
        cols: u16,
        rows: u16,
        on_output: F,
    ) -> io::Result<Self>
    where
        F: Fn(Vec<u8>) + Send + 'static,
    {
        unsafe {
            let mut pty_in_read = HANDLE::default();
            let mut pty_in_write = HANDLE::default();
            let mut pty_out_read = HANDLE::default();
            let mut pty_out_write = HANDLE::default();

            // 128 KB pipe buffers prevent ConPTY burst stalls (matches Windows Terminal)
            CreatePipe(&mut pty_in_read, &mut pty_in_write, None, 131_072)
                .map_err(|e| io::Error::new(io::ErrorKind::Other, e.to_string()))?;
            CreatePipe(&mut pty_out_read, &mut pty_out_write, None, 131_072)
                .map_err(|e| io::Error::new(io::ErrorKind::Other, e.to_string()))?;

            let size = COORD {
                X: cols.max(2) as i16,
                Y: rows.max(2) as i16,
            };

            // Use bundled Microsoft OpenConsole conpty.dll (flags=0 -> immediate flush + full modern VT/Kitty/iTerm2/Sixel support)
            let hpcon = if let Some(api) = modern_conpty() {
                let mut h = HPCON::default();
                let hr = (api.create)(size, pty_in_read, pty_out_write, 0, &mut h);
                if hr.is_err() {
                    return Err(io::Error::new(io::ErrorKind::Other, format!("conpty.dll CreatePseudoConsole failed: {hr:?}")));
                }
                let _ = api.is_modern_dll;
                h
            } else {
                CreatePseudoConsole(size, pty_in_read, pty_out_write, 0)
                    .map_err(|e| io::Error::new(io::ErrorKind::Other, e.to_string()))?
            };

            // ConPTY duplicates the handles internally, close our copies of the pty-side ends
            let _ = CloseHandle(pty_in_read);
            let _ = CloseHandle(pty_out_write);

            // Prepare STARTUPINFOEXW with PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE
            let mut attr_size: usize = 0;
            let _ = InitializeProcThreadAttributeList(None, 1, None, &mut attr_size);
            let mut attr_buf = vec![0u8; attr_size.max(64)];
            let attr_list = LPPROC_THREAD_ATTRIBUTE_LIST(attr_buf.as_mut_ptr() as *mut _);
            InitializeProcThreadAttributeList(Some(attr_list), 1, None, &mut attr_size)
                .map_err(|e| io::Error::new(io::ErrorKind::Other, e.to_string()))?;

            UpdateProcThreadAttribute(
                attr_list,
                0,
                PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
                Some(hpcon.0 as *const std::ffi::c_void),
                std::mem::size_of::<HPCON>(),
                None,
                None,
            )
            .map_err(|e| io::Error::new(io::ErrorKind::Other, e.to_string()))?;

            let mut si = STARTUPINFOEXW::default();
            si.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
            si.lpAttributeList = attr_list;

            let mut cmd_wide = to_wide_null(command);
            let cwd_wide = cwd.map(to_wide_null);
            let env_block = build_environment_block(&[
                ("TERM", "xterm-256color"),
                ("COLORTERM", "truecolor"),
                ("TERM_PROGRAM", "Kuro"),
                ("TERM_PROGRAM_VERSION", env!("CARGO_PKG_VERSION")),
                ("KURO_TERM", "1"),
            ]);

            let mut pi = PROCESS_INFORMATION::default();
            let create_res = CreateProcessW(
                PCWSTR::null(),
                Some(PWSTR(cmd_wide.as_mut_ptr())),
                None,
                None,
                false,
                EXTENDED_STARTUPINFO_PRESENT | windows::Win32::System::Threading::CREATE_UNICODE_ENVIRONMENT,
                Some(env_block.as_ptr() as *const _),
                cwd_wide.as_ref().map_or(PCWSTR::null(), |w| PCWSTR(w.as_ptr())),
                &si.StartupInfo,
                &mut pi,
            );

            DeleteProcThreadAttributeList(attr_list);

            if let Err(e) = create_res {
                ClosePseudoConsole(hpcon);
                let _ = CloseHandle(pty_in_write);
                let _ = CloseHandle(pty_out_read);
                return Err(io::Error::new(io::ErrorKind::Other, format!("CreateProcessW failed: {e}")));
            }

            let _ = CloseHandle(pi.hThread);

            let alive = Arc::new(AtomicBool::new(true));
            let alive_reader = alive.clone();
            let read_raw = pty_out_read.0 as usize;

            thread::Builder::new()
                .name("kuro-conpty-reader".into())
                .spawn(move || run_pty_reader_loop(HANDLE(read_raw as *mut _), alive_reader, on_output))?;

            Ok(Self {
                hpcon: Some(hpcon),
                handoff_signal: None,
                handoff_ref: None,
                handoff_server: None,
                child_process: Some(pi.hProcess),
                input_write: pty_in_write,
                alive,
            })
        }
    }

    /// Attach to handles received from Windows 11 `ITerminalHandoff` / `ITerminalHandoff2` / `ITerminalHandoff3`.
    pub fn from_handoff<F>(
        in_write: HANDLE,
        out_read: HANDLE,
        signal: HANDLE,
        reference: HANDLE,
        server: HANDLE,
        client: HANDLE,
        on_output: F,
    ) -> io::Result<Self>
    where
        F: Fn(Vec<u8>) + Send + 'static,
    {
        let alive = Arc::new(AtomicBool::new(true));
        let alive_reader = alive.clone();
        let read_raw = out_read.0 as usize;

        thread::Builder::new()
            .name("kuro-handoff-reader".into())
            .spawn(move || run_pty_reader_loop(HANDLE(read_raw as *mut _), alive_reader, on_output))?;

        Ok(Self {
            hpcon: None,
            handoff_signal: Some(signal),
            handoff_ref: Some(reference),
            handoff_server: Some(server),
            child_process: if client != INVALID_HANDLE_VALUE && !client.is_invalid() {
                Some(client)
            } else {
                None
            },
            input_write: in_write,
            alive,
        })
    }

    pub fn write_bytes(&self, data: &[u8]) {
        if data.is_empty() || !self.alive.load(Ordering::Relaxed) {
            return;
        }
        unsafe {
            let mut offset = 0;
            while offset < data.len() {
                let mut written: u32 = 0;
                if WriteFile(self.input_write, Some(&data[offset..]), Some(&mut written), None).is_err()
                    || written == 0
                {
                    break;
                }
                offset += written as usize;
            }
        }
    }

    pub fn resize(&self, cols: u16, rows: u16) {
        let c = cols.max(2);
        let r = rows.max(2);
        unsafe {
            if let Some(hpcon) = self.hpcon {
                let sz = COORD { X: c as i16, Y: r as i16 };
                if let Some(api) = modern_conpty() {
                    let _ = (api.resize)(hpcon, sz);
                } else {
                    let _ = ResizePseudoConsole(hpcon, sz);
                }
            } else if let Some(sig) = self.handoff_signal {
                let msg = PtyResizeSignal {
                    signal_id: PTY_SIGNAL_RESIZE_WINDOW,
                    width: c,
                    height: r,
                };
                let bytes = std::slice::from_raw_parts(
                    (&msg as *const PtyResizeSignal) as *const u8,
                    std::mem::size_of::<PtyResizeSignal>(),
                );
                let mut written = 0u32;
                let _ = WriteFile(sig, Some(bytes), Some(&mut written), None);
            }
        }
    }

    pub fn is_alive(&self) -> bool {
        if !self.alive.load(Ordering::Relaxed) {
            return false;
        }
        if let Some(proc_h) = self.child_process {
            unsafe {
                let mut code = 0u32;
                if GetExitCodeProcess(proc_h, &mut code).is_ok() {
                    return code == STILL_ACTIVE.0 as u32;
                }
            }
        }
        true
    }
}

impl Drop for ConPty {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::SeqCst);
        unsafe {
            if let Some(hpcon) = self.hpcon.take() {
                if let Some(api) = modern_conpty() {
                    (api.close)(hpcon);
                } else {
                    ClosePseudoConsole(hpcon);
                }
            }
            if !self.input_write.is_invalid() {
                let _ = CloseHandle(self.input_write);
            }
            if let Some(h) = self.handoff_signal.take() {
                let _ = CloseHandle(h);
            }
            if let Some(h) = self.handoff_ref.take() {
                let _ = CloseHandle(h);
            }
            if let Some(h) = self.handoff_server.take() {
                let _ = CloseHandle(h);
            }
            if let Some(h) = self.child_process.take() {
                let mut code = 0u32;
                if GetExitCodeProcess(h, &mut code).is_ok() && code == STILL_ACTIVE.0 as u32 {
                    let _ = TerminateProcess(h, 0);
                }
                let _ = CloseHandle(h);
            }
        }
    }
}
