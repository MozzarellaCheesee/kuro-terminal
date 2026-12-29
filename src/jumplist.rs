//! Windows 11 Start / Search "Actions" (Действия) & Taskbar Jump List registration.
//! Uses documented Win32 Shell COM (`ICustomDestinationList`, `IShellLinkW`, `IPropertyStore`).

use std::ffi::OsStr;
use std::mem::ManuallyDrop;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;

use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::System::Com::StructuredStorage::{
    PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize, IPersistFile, STGM,
};
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::Win32::UI::Shell::Common::{IObjectArray, IObjectCollection};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{
    DestinationList, EnumerableObjectCollection, ICustomDestinationList, IShellLinkDataList,
    IShellLinkW, SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify, SLDF_RUNAS_USER,
    SetCurrentProcessExplicitAppUserModelID, ShellLink,
};
use windows::core::{GUID, Interface, PCWSTR, PWSTR};

pub const APP_USER_MODEL_ID: &str = "Kuro.Terminal.App";

const PKEY_TITLE: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xf29f85e0_4ff9_1068_ab91_08002b27b3d9),
    pid: 2,
};

const PKEY_APP_USER_MODEL_ID: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
    pid: 5,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JumpTask {
    pub title: &'static str,
    pub args: &'static str,
    pub run_as_admin: bool,
}

pub fn jumplist_tasks(is_russian: bool) -> [JumpTask; 5] {
    if is_russian {
        [
            JumpTask { title: "Запуск от имени администратора", args: "", run_as_admin: true },
            JumpTask { title: "Открыть Git Bash", args: "--profile bash", run_as_admin: false },
            JumpTask { title: "Открыть PowerShell", args: "--profile pwsh", run_as_admin: false },
            JumpTask { title: "Открыть CMD", args: "--profile cmd", run_as_admin: false },
            JumpTask { title: "Настройки оформления", args: "--settings", run_as_admin: false },
        ]
    } else {
        [
            JumpTask { title: "Run as administrator", args: "", run_as_admin: true },
            JumpTask { title: "Open Git Bash", args: "--profile bash", run_as_admin: false },
            JumpTask { title: "Open PowerShell", args: "--profile pwsh", run_as_admin: false },
            JumpTask { title: "Open CMD", args: "--profile cmd", run_as_admin: false },
            JumpTask { title: "Appearance Settings", args: "--settings", run_as_admin: false },
        ]
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

/// Borrows `wide` as a stack `VT_LPWSTR` PROPVARIANT for immediate `IPropertyStore::SetValue` copy.
fn borrowed_lpwstr_propvar(wide: &mut [u16]) -> ManuallyDrop<PROPVARIANT> {
    ManuallyDrop::new(PROPVARIANT {
        Anonymous: PROPVARIANT_0 {
            Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                vt: VT_LPWSTR,
                wReserved1: 0,
                wReserved2: 0,
                wReserved3: 0,
                Anonymous: PROPVARIANT_0_0_0 {
                    pwszVal: PWSTR(wide.as_mut_ptr()),
                },
            }),
        },
    })
}

pub fn set_process_appid() {
    unsafe {
        let id = to_wide(APP_USER_MODEL_ID);
        let _ = SetCurrentProcessExplicitAppUserModelID(PCWSTR(id.as_ptr()));
    }
}

fn stamp_shortcut_appid(lnk_path: &PathBuf) {
    if !lnk_path.exists() {
        return;
    }
    unsafe {
        let Ok(link): windows::core::Result<IShellLinkW> = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) else {
            return;
        };
        let Ok(pf): windows::core::Result<IPersistFile> = link.cast() else {
            return;
        };
        let path_w = to_wide(&lnk_path.to_string_lossy());
        // STGM_READWRITE = 2
        if pf.Load(PCWSTR(path_w.as_ptr()), STGM(2)).is_err() {
            return;
        }
        if let Ok(store) = link.cast::<IPropertyStore>() {
            let mut id_w = to_wide(APP_USER_MODEL_ID);
            let val = borrowed_lpwstr_propvar(&mut id_w);
            if store.SetValue(&PKEY_APP_USER_MODEL_ID, &*val).is_ok() {
                let _ = store.Commit();
                let _ = pf.Save(PCWSTR::null(), true);
            }
        }
    }
}

fn make_task_link(exe_w: &[u16], task: &JumpTask) -> windows::core::Result<IShellLinkW> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(PCWSTR(exe_w.as_ptr()))?;
        if !task.args.is_empty() {
            let args_w = to_wide(task.args);
            link.SetArguments(PCWSTR(args_w.as_ptr()))?;
        }
        let desc_w = to_wide(task.title);
        link.SetDescription(PCWSTR(desc_w.as_ptr()))?;
        link.SetIconLocation(PCWSTR(exe_w.as_ptr()), 0)?;

        if task.run_as_admin {
            if let Ok(data_list) = link.cast::<IShellLinkDataList>() {
                if let Ok(flags) = data_list.GetFlags() {
                    let _ = data_list.SetFlags(flags | SLDF_RUNAS_USER.0 as u32);
                }
            }
        }

        let store: IPropertyStore = link.cast()?;
        let mut title_w = to_wide(task.title);
        let title_prop = borrowed_lpwstr_propvar(&mut title_w);
        store.SetValue(&PKEY_TITLE, &*title_prop)?;
        store.Commit()?;
        Ok(link)
    }
}

/// Stamps `AppUserModelID` onto Start Menu/Desktop shortcuts and commits the Windows 11 Jump List.
pub fn register_jumplist_and_shortcuts() {
    let Ok(exe) = std::env::current_exe() else { return };
    let exe_w = to_wide(&exe.to_string_lossy());

    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let need_uninit = hr.is_ok();

        // 1. Stamp AppUserModelID onto Start Menu & Desktop shortcuts so Search links them to our Jump List
        if let Ok(appdata) = std::env::var("APPDATA") {
            let start_lnk = PathBuf::from(appdata)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs")
                .join("Kuro Terminal.lnk");
            stamp_shortcut_appid(&start_lnk);
        }
        if let Ok(profile) = std::env::var("USERPROFILE") {
            let desk_lnk = PathBuf::from(profile).join("Desktop").join("Kuro Terminal.lnk");
            stamp_shortcut_appid(&desk_lnk);
        }

        // 2. Build and commit CustomDestinationList tasks (shows under "Действия" / "Tasks" in Search & Taskbar)
        let is_ru = (GetUserDefaultUILanguage() & 0x03FF) == 0x19; // LANG_RUSSIAN
        let tasks = jumplist_tasks(is_ru);

        let _ = (|| -> windows::core::Result<()> {
            let list: ICustomDestinationList = CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)?;
            let app_id_w = to_wide(APP_USER_MODEL_ID);
            list.SetAppID(PCWSTR(app_id_w.as_ptr()))?;
            let mut min_slots: u32 = 0;
            let _removed: IObjectArray = list.BeginList(&mut min_slots)?;

            let coll: IObjectCollection = CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)?;
            for t in &tasks {
                if let Ok(link) = make_task_link(&exe_w, t) {
                    let _ = coll.AddObject(&link);
                }
            }
            let arr: IObjectArray = coll.cast()?;
            list.AddUserTasks(&arr)?;
            list.CommitList()?;
            Ok(())
        })();

        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);

        if need_uninit {
            CoUninitialize();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jumplist_tasks_localized_and_first_is_admin() {
        let ru = jumplist_tasks(true);
        assert_eq!(ru.len(), 5);
        assert!(ru[0].run_as_admin);
        assert!(ru[0].title.contains("администратора"));
        assert_eq!(ru[4].args, "--settings");

        let en = jumplist_tasks(false);
        assert_eq!(en.len(), 5);
        assert!(en[0].run_as_admin);
        assert!(en[0].title.contains("administrator"));
    }
}
