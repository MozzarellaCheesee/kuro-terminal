//! Windows 11 Default Terminal COM Delegation server (`ITerminalHandoff` v1 / v2 / v3).
//!
//! Implements the exact C++ multiple-inheritance COM ABI from Microsoft's `ITerminalHandoff.idl`
//! so that when Kuro is packaged as an MSIX app declaring `com.microsoft.windows.terminal.host`,
//! Windows 11 (22H2–26H2) routes console applications straight into Kuro tabs.

use std::ffi::c_void;
use std::mem::offset_of;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::Sender;

use windows::Win32::Foundation::{
    CLASS_E_NOAGGREGATION, CloseHandle, DUPLICATE_SAME_ACCESS, DuplicateHandle, E_NOINTERFACE,
    E_POINTER, GetLastError, HANDLE, HWND, LPARAM, S_OK, WPARAM,
};
use windows::Win32::System::Com::{
    CLSCTX_LOCAL_SERVER, COINIT_MULTITHREADED, CoInitializeEx, CoRegisterClassObject,
    CoRevokeClassObject, REGCLS_MULTIPLEUSE,
};
use windows::Win32::System::Pipes::CreatePipe;
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::{GUID, HRESULT, Interface};

/// Kuro Terminal's unique COM CLSID (matches `msix/AppxManifest.xml`).
pub const CLSID_KURO_TERMINAL: GUID = GUID::from_u128(0x8A3F4C1E_9B2D_4E7A_A1C5_6D8E2F3B9A10);

const IID_IUNKNOWN: GUID = GUID::from_u128(0x00000000_0000_0000_C000_000000000046);
const IID_ICLASSFACTORY: GUID = GUID::from_u128(0x00000001_0000_0000_C000_000000000046);

// Official Microsoft Terminal ITerminalHandoff interface IIDs (ITerminalHandoff.idl & WT 1.25)
const IID_ITERMINAL_HANDOFF_V1_OLD: GUID = GUID::from_u128(0x59D55CCE_FC8A_48B4_ACE8_0A9286C6557F);
const IID_ITERMINAL_HANDOFF_V1: GUID = GUID::from_u128(0xE686C757_9A35_4A1C_B3CE_0BCC8B5C69F4);
const IID_ITERMINAL_HANDOFF_V2: GUID = GUID::from_u128(0xAA6B364F_4A50_4176_9002_0AE755E7B5EF);
const IID_ITERMINAL_HANDOFF_V3: GUID = GUID::from_u128(0x6F23DA90_15C5_4203_9DB0_64E73F1B1B00);
const IID_ITERMINAL_HANDOFF_V3_125: GUID = GUID::from_u128(0x746E6BC0_AB05_4E38_AB14_71E86763141F);

pub const WM_KURO_HANDOFF: u32 = 0x8000 + 42; // WM_APP + 42

#[repr(C)]
#[derive(Clone, Copy)]
pub struct TerminalStartupInfo {
    pub psz_title: *const u16,
    pub psz_icon_path: *const u16,
    pub icon_index: i32,
    pub dw_x: u32,
    pub dw_y: u32,
    pub dw_x_size: u32,
    pub dw_y_size: u32,
    pub dw_x_count_chars: u32,
    pub dw_y_count_chars: u32,
    pub dw_fill_attribute: u32,
    pub dw_flags: u32,
    pub w_show_window: u16,
}

pub struct HandoffSession {
    pub in_write: HANDLE,
    pub out_read: HANDLE,
    pub signal: HANDLE,
    pub reference: HANDLE,
    pub server: HANDLE,
    pub client: HANDLE,
    pub title: String,
}

unsafe impl Send for HandoffSession {}

/// COM closes `[in, system_handle]` handles on return; duplicate each into an owned handle.
unsafe fn dup_handle(h: HANDLE) -> Result<HANDLE, HRESULT> {
    if h.is_invalid() || h.0.is_null() {
        return Ok(HANDLE::default());
    }
    unsafe {
        let proc = GetCurrentProcess();
        let mut out = HANDLE::default();
        if DuplicateHandle(proc, h, proc, &mut out, 0, false, DUPLICATE_SAME_ACCESS).is_err() {
            return Err(HRESULT::from_win32(GetLastError().0));
        }
        Ok(out)
    }
}

unsafe fn bstr_to_string(ptr: *const u16) -> String {
    if ptr.is_null() {
        return String::new();
    }
    unsafe {
        let mut len = 0usize;
        while *ptr.add(len) != 0 && len < 512 {
            len += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len))
    }
}

// --- Multi-interface COM object (v3 at offset 0, v2 at offset 8, v1 at offset 16) ---

#[repr(C)]
struct HandoffV3Vtbl {
    query_interface: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    establish: unsafe extern "system" fn(
        *mut c_void,
        *mut HANDLE,
        *mut HANDLE,
        HANDLE,
        HANDLE,
        HANDLE,
        HANDLE,
        *const TerminalStartupInfo,
    ) -> HRESULT,
}

#[repr(C)]
struct HandoffV2Vtbl {
    query_interface: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    establish: unsafe extern "system" fn(
        *mut c_void,
        HANDLE,
        HANDLE,
        HANDLE,
        HANDLE,
        HANDLE,
        HANDLE,
        *const TerminalStartupInfo,
    ) -> HRESULT,
}

#[repr(C)]
struct HandoffV1Vtbl {
    query_interface: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    establish: unsafe extern "system" fn(
        *mut c_void,
        HANDLE,
        HANDLE,
        HANDLE,
        HANDLE,
        HANDLE,
        HANDLE,
    ) -> HRESULT,
}

#[repr(C)]
struct HandoffObj {
    vtbl_v3: *const HandoffV3Vtbl,
    vtbl_v2: *const HandoffV2Vtbl,
    vtbl_v1: *const HandoffV1Vtbl,
    refs: AtomicU32,
    tx: Sender<HandoffSession>,
    notify_hwnd: usize,
}

static HANDOFF_V3_VTBL: HandoffV3Vtbl = HandoffV3Vtbl {
    query_interface: handoff_qi_v3,
    add_ref: handoff_add_ref_v3,
    release: handoff_release_v3,
    establish: handoff_establish_v3,
};

static HANDOFF_V2_VTBL: HandoffV2Vtbl = HandoffV2Vtbl {
    query_interface: handoff_qi_v2,
    add_ref: handoff_add_ref_v2,
    release: handoff_release_v2,
    establish: handoff_establish_v2,
};

static HANDOFF_V1_VTBL: HandoffV1Vtbl = HandoffV1Vtbl {
    query_interface: handoff_qi_v1,
    add_ref: handoff_add_ref_v1,
    release: handoff_release_v1,
    establish: handoff_establish_v1,
};

unsafe fn base_from_v2(this: *mut c_void) -> *mut HandoffObj {
    unsafe { (this as *mut u8).sub(offset_of!(HandoffObj, vtbl_v2)) as *mut HandoffObj }
}

unsafe fn base_from_v1(this: *mut c_void) -> *mut HandoffObj {
    unsafe { (this as *mut u8).sub(offset_of!(HandoffObj, vtbl_v1)) as *mut HandoffObj }
}

unsafe fn handoff_qi_impl(
    base: *mut HandoffObj,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    unsafe {
        if ppv.is_null() {
            return E_POINTER;
        }
        *ppv = std::ptr::null_mut();
        if riid.is_null() {
            return E_POINTER;
        }
        let id = *riid;
        if id == IID_IUNKNOWN || id == IID_ITERMINAL_HANDOFF_V3 || id == IID_ITERMINAL_HANDOFF_V3_125 {
            (*base).refs.fetch_add(1, Ordering::Relaxed);
            *ppv = base as *mut c_void;
            S_OK
        } else if id == IID_ITERMINAL_HANDOFF_V2 {
            (*base).refs.fetch_add(1, Ordering::Relaxed);
            *ppv = std::ptr::addr_of_mut!((*base).vtbl_v2) as *mut c_void;
            S_OK
        } else if id == IID_ITERMINAL_HANDOFF_V1 || id == IID_ITERMINAL_HANDOFF_V1_OLD {
            (*base).refs.fetch_add(1, Ordering::Relaxed);
            *ppv = std::ptr::addr_of_mut!((*base).vtbl_v1) as *mut c_void;
            S_OK
        } else {
            E_NOINTERFACE
        }
    }
}

unsafe fn handoff_add_ref_impl(base: *mut HandoffObj) -> u32 {
    unsafe { (*base).refs.fetch_add(1, Ordering::Relaxed) + 1 }
}

unsafe fn handoff_release_impl(base: *mut HandoffObj) -> u32 {
    unsafe {
        let prev = (*base).refs.fetch_sub(1, Ordering::AcqRel);
        if prev == 1 {
            drop(Box::from_raw(base));
            0
        } else {
            prev - 1
        }
    }
}

unsafe extern "system" fn handoff_qi_v3(this: *mut c_void, riid: *const GUID, ppv: *mut *mut c_void) -> HRESULT {
    unsafe { handoff_qi_impl(this as *mut HandoffObj, riid, ppv) }
}
unsafe extern "system" fn handoff_add_ref_v3(this: *mut c_void) -> u32 {
    unsafe { handoff_add_ref_impl(this as *mut HandoffObj) }
}
unsafe extern "system" fn handoff_release_v3(this: *mut c_void) -> u32 {
    unsafe { handoff_release_impl(this as *mut HandoffObj) }
}

unsafe extern "system" fn handoff_qi_v2(this: *mut c_void, riid: *const GUID, ppv: *mut *mut c_void) -> HRESULT {
    unsafe { handoff_qi_impl(base_from_v2(this), riid, ppv) }
}
unsafe extern "system" fn handoff_add_ref_v2(this: *mut c_void) -> u32 {
    unsafe { handoff_add_ref_impl(base_from_v2(this)) }
}
unsafe extern "system" fn handoff_release_v2(this: *mut c_void) -> u32 {
    unsafe { handoff_release_impl(base_from_v2(this)) }
}

unsafe extern "system" fn handoff_qi_v1(this: *mut c_void, riid: *const GUID, ppv: *mut *mut c_void) -> HRESULT {
    unsafe { handoff_qi_impl(base_from_v1(this), riid, ppv) }
}
unsafe extern "system" fn handoff_add_ref_v1(this: *mut c_void) -> u32 {
    unsafe { handoff_add_ref_impl(base_from_v1(this)) }
}
unsafe extern "system" fn handoff_release_v1(this: *mut c_void) -> u32 {
    unsafe { handoff_release_impl(base_from_v1(this)) }
}

unsafe fn finish_handoff(
    base: *mut HandoffObj,
    in_write: HANDLE,
    out_read: HANDLE,
    signal: HANDLE,
    reference: HANDLE,
    server: HANDLE,
    client: HANDLE,
    startup_info: *const TerminalStartupInfo,
) -> HRESULT {
    unsafe {
        let Ok(owned_signal) = dup_handle(signal) else {
            return HRESULT::from_win32(GetLastError().0);
        };
        let Ok(owned_ref) = dup_handle(reference) else {
            let _ = CloseHandle(owned_signal);
            return HRESULT::from_win32(GetLastError().0);
        };
        let Ok(owned_server) = dup_handle(server) else {
            let _ = CloseHandle(owned_signal);
            let _ = CloseHandle(owned_ref);
            return HRESULT::from_win32(GetLastError().0);
        };
        let Ok(owned_client) = dup_handle(client) else {
            let _ = CloseHandle(owned_signal);
            let _ = CloseHandle(owned_ref);
            let _ = CloseHandle(owned_server);
            return HRESULT::from_win32(GetLastError().0);
        };

        let title = if !startup_info.is_null() {
            bstr_to_string((*startup_info).psz_title)
        } else {
            String::new()
        };

        let sess = HandoffSession {
            in_write,
            out_read,
            signal: owned_signal,
            reference: owned_ref,
            server: owned_server,
            client: owned_client,
            title,
        };

        let _ = (*base).tx.send(sess);
        let hwnd = HWND((*base).notify_hwnd as *mut c_void);
        if !hwnd.0.is_null() {
            let _ = PostMessageW(Some(hwnd), WM_KURO_HANDOFF, WPARAM(0), LPARAM(0));
        }
        S_OK
    }
}

unsafe extern "system" fn handoff_establish_v3(
    this: *mut c_void,
    out_in_pipe: *mut HANDLE,
    out_out_pipe: *mut HANDLE,
    signal: HANDLE,
    reference: HANDLE,
    server: HANDLE,
    client: HANDLE,
    startup_info: *const TerminalStartupInfo,
) -> HRESULT {
    unsafe {
        if out_in_pipe.is_null() || out_out_pipe.is_null() {
            return E_POINTER;
        }
        let mut pty_in_read = HANDLE::default();
        let mut pty_in_write = HANDLE::default();
        let mut pty_out_read = HANDLE::default();
        let mut pty_out_write = HANDLE::default();

        if CreatePipe(&mut pty_in_read, &mut pty_in_write, None, 0).is_err() {
            return HRESULT::from_win32(GetLastError().0);
        }
        if CreatePipe(&mut pty_out_read, &mut pty_out_write, None, 0).is_err() {
            let _ = CloseHandle(pty_in_read);
            let _ = CloseHandle(pty_in_write);
            return HRESULT::from_win32(GetLastError().0);
        }

        let hr = finish_handoff(
            this as *mut HandoffObj,
            pty_in_write,
            pty_out_read,
            signal,
            reference,
            server,
            client,
            startup_info,
        );
        if hr.is_err() {
            let _ = CloseHandle(pty_in_read);
            let _ = CloseHandle(pty_in_write);
            let _ = CloseHandle(pty_out_read);
            let _ = CloseHandle(pty_out_write);
            return hr;
        }

        // Return ConPTY-side ends to OpenConsole; keep terminal-side ends in Kuro
        *out_in_pipe = pty_in_read;
        *out_out_pipe = pty_out_write;
        S_OK
    }
}

unsafe extern "system" fn handoff_establish_v2(
    this: *mut c_void,
    in_read: HANDLE,
    out_write: HANDLE,
    signal: HANDLE,
    reference: HANDLE,
    server: HANDLE,
    client: HANDLE,
    startup_info: *const TerminalStartupInfo,
) -> HRESULT {
    unsafe {
        // v2 passes terminal-side pipes as [in] handles: `in` = read VT, `out` = write input
        let Ok(owned_read) = dup_handle(in_read) else {
            return HRESULT::from_win32(GetLastError().0);
        };
        let Ok(owned_write) = dup_handle(out_write) else {
            let _ = CloseHandle(owned_read);
            return HRESULT::from_win32(GetLastError().0);
        };
        let hr = finish_handoff(
            base_from_v2(this),
            owned_write,
            owned_read,
            signal,
            reference,
            server,
            client,
            startup_info,
        );
        if hr.is_err() {
            let _ = CloseHandle(owned_read);
            let _ = CloseHandle(owned_write);
        }
        hr
    }
}

unsafe extern "system" fn handoff_establish_v1(
    this: *mut c_void,
    in_read: HANDLE,
    out_write: HANDLE,
    signal: HANDLE,
    reference: HANDLE,
    server: HANDLE,
    client: HANDLE,
) -> HRESULT {
    unsafe {
        let Ok(owned_read) = dup_handle(in_read) else {
            return HRESULT::from_win32(GetLastError().0);
        };
        let Ok(owned_write) = dup_handle(out_write) else {
            let _ = CloseHandle(owned_read);
            return HRESULT::from_win32(GetLastError().0);
        };
        let hr = finish_handoff(
            base_from_v1(this),
            owned_write,
            owned_read,
            signal,
            reference,
            server,
            client,
            std::ptr::null(),
        );
        if hr.is_err() {
            let _ = CloseHandle(owned_read);
            let _ = CloseHandle(owned_write);
        }
        hr
    }
}

// --- IClassFactory ---

#[repr(C)]
struct FactoryVtbl {
    query_interface: unsafe extern "system" fn(*mut FactoryObj, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut FactoryObj) -> u32,
    release: unsafe extern "system" fn(*mut FactoryObj) -> u32,
    create_instance: unsafe extern "system" fn(*mut FactoryObj, *mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    lock_server: unsafe extern "system" fn(*mut FactoryObj, i32) -> HRESULT,
}

#[repr(C)]
struct FactoryObj {
    vtbl: *const FactoryVtbl,
    refs: AtomicU32,
    tx: Sender<HandoffSession>,
    notify_hwnd: usize,
}

static FACTORY_VTBL: FactoryVtbl = FactoryVtbl {
    query_interface: factory_qi,
    add_ref: factory_add_ref,
    release: factory_release,
    create_instance: factory_create_instance,
    lock_server: factory_lock_server,
};

unsafe extern "system" fn factory_qi(
    this: *mut FactoryObj,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    unsafe {
        if ppv.is_null() || riid.is_null() {
            return E_POINTER;
        }
        *ppv = std::ptr::null_mut();
        let id = *riid;
        if id == IID_IUNKNOWN || id == IID_ICLASSFACTORY {
            factory_add_ref(this);
            *ppv = this as *mut c_void;
            S_OK
        } else {
            E_NOINTERFACE
        }
    }
}

unsafe extern "system" fn factory_add_ref(this: *mut FactoryObj) -> u32 {
    unsafe { (*this).refs.fetch_add(1, Ordering::Relaxed) + 1 }
}

unsafe extern "system" fn factory_release(this: *mut FactoryObj) -> u32 {
    unsafe {
        let prev = (*this).refs.fetch_sub(1, Ordering::AcqRel);
        if prev == 1 {
            drop(Box::from_raw(this));
            0
        } else {
            prev - 1
        }
    }
}

unsafe extern "system" fn factory_create_instance(
    this: *mut FactoryObj,
    outer: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    unsafe {
        if !outer.is_null() {
            return CLASS_E_NOAGGREGATION;
        }
        let obj = Box::into_raw(Box::new(HandoffObj {
            vtbl_v3: &HANDOFF_V3_VTBL,
            vtbl_v2: &HANDOFF_V2_VTBL,
            vtbl_v1: &HANDOFF_V1_VTBL,
            refs: AtomicU32::new(1),
            tx: (*this).tx.clone(),
            notify_hwnd: (*this).notify_hwnd,
        }));
        let hr = handoff_qi_impl(obj, riid, ppv);
        handoff_release_impl(obj);
        hr
    }
}

unsafe extern "system" fn factory_lock_server(_this: *mut FactoryObj, _lock: i32) -> HRESULT {
    S_OK
}

/// Active COM registration token; revokes automatically on Drop.
pub struct HandoffServer {
    cookie: u32,
}

impl HandoffServer {
    pub fn start(notify_hwnd: HWND, tx: Sender<HandoffSession>) -> Option<Self> {
        let hwnd_raw = notify_hwnd.0 as usize;
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("kuro-com-handoff".into())
            .spawn(move || unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                let factory = Box::into_raw(Box::new(FactoryObj {
                    vtbl: &FACTORY_VTBL,
                    refs: AtomicU32::new(1),
                    tx,
                    notify_hwnd: hwnd_raw,
                }));
                let unk = windows::core::IUnknown::from_raw(factory as *mut c_void);
                let cookie = CoRegisterClassObject(
                    &CLSID_KURO_TERMINAL,
                    &unk,
                    CLSCTX_LOCAL_SERVER,
                    REGCLS_MULTIPLEUSE,
                )
                .unwrap_or(0);
                let _ = ready_tx.send(cookie);
                loop {
                    std::thread::sleep(std::time::Duration::from_secs(3600));
                }
            })
            .ok()?;

        let cookie = ready_rx.recv().ok()?;
        if cookie != 0 {
            Some(Self { cookie })
        } else {
            None
        }
    }
}

impl Drop for HandoffServer {
    fn drop(&mut self) {
        unsafe {
            let _ = CoRevokeClassObject(self.cookie);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn com_qi_supports_v1_v2_v3_and_rejects_unknown() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let obj = Box::into_raw(Box::new(HandoffObj {
            vtbl_v3: &HANDOFF_V3_VTBL,
            vtbl_v2: &HANDOFF_V2_VTBL,
            vtbl_v1: &HANDOFF_V1_VTBL,
            refs: AtomicU32::new(1),
            tx,
            notify_hwnd: 0,
        }));
        unsafe {
            for (iid, expected_offset) in [
                (IID_IUNKNOWN, 0usize),
                (IID_ITERMINAL_HANDOFF_V3, 0),
                (IID_ITERMINAL_HANDOFF_V3_125, 0),
                (IID_ITERMINAL_HANDOFF_V2, offset_of!(HandoffObj, vtbl_v2)),
                (IID_ITERMINAL_HANDOFF_V1, offset_of!(HandoffObj, vtbl_v1)),
                (IID_ITERMINAL_HANDOFF_V1_OLD, offset_of!(HandoffObj, vtbl_v1)),
            ] {
                let mut ppv: *mut c_void = std::ptr::null_mut();
                assert_eq!(handoff_qi_v3(obj as *mut c_void, &iid, &mut ppv), S_OK);
                assert_eq!(ppv as usize - obj as usize, expected_offset);
                // Release via returned interface pointer's own vtable
                let vtbl = *(ppv as *const *const HandoffV1Vtbl);
                let rem = ((*vtbl).release)(ppv);
                assert_eq!(rem, 1);
            }

            // Cross-QI from v2 back to v1 and reject unknown GUID
            let mut v2: *mut c_void = std::ptr::null_mut();
            assert_eq!(handoff_qi_v3(obj as *mut c_void, &IID_ITERMINAL_HANDOFF_V2, &mut v2), S_OK);
            let mut v1: *mut c_void = std::ptr::null_mut();
            assert_eq!(handoff_qi_v2(v2, &IID_ITERMINAL_HANDOFF_V1, &mut v1), S_OK);
            let bad = GUID::from_u128(0x11111111_2222_3333_4444_555555555555);
            let mut nope: *mut c_void = std::ptr::null_mut();
            assert_eq!(handoff_qi_v1(v1, &bad, &mut nope), E_NOINTERFACE);
            assert!(nope.is_null());

            assert_eq!(handoff_release_v1(v1), 2);
            assert_eq!(handoff_release_v2(v2), 1);
            assert_eq!(handoff_release_v3(obj as *mut c_void), 0);
        }
    }
}
