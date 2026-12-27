use std::{path::PathBuf, sync::Arc};

use itertools::Itertools;
use smallvec::SmallVec;
use windows::{
    Win32::{
        Foundation::{E_ACCESSDENIED, PROPERTYKEY},
        Globalization::u_strlen,
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, StructuredStorage::PROPVARIANT},
        UI::{
            Controls::INFOTIPSIZE,
            Shell::{
                Common::{IObjectArray, IObjectCollection},
                DestinationList, EnumerableObjectCollection, ICustomDestinationList, IShellLinkW,
                PropertiesSystem::IPropertyStore,
                ShellLink,
            },
        },
    },
    core::{GUID, HSTRING, Interface},
};

use gpui::{Action, MenuItem, SharedString};

use crate::platform::encode_arguments;

pub(crate) struct JumpList {
    pub(crate) dock_menus: Vec<DockMenuItem>,
    pub(crate) recent_workspaces: Arc<[SmallVec<[PathBuf; 2]>]>,
}

impl JumpList {
    pub(crate) fn new() -> Self {
        Self {
            dock_menus: Vec::default(),
            recent_workspaces: Arc::default(),
        }
    }
}

pub(crate) struct DockMenuItem {
    pub(crate) name: SharedString,
    pub(crate) description: SharedString,
    pub(crate) action: Box<dyn Action>,
}

impl DockMenuItem {
    pub(crate) fn new(item: MenuItem) -> anyhow::Result<Self> {
        match item {
            MenuItem::Action { name, action, .. } => Ok(Self {
                name: name.clone(),
                description: if name == "New Window" {
                    "Opens a new window".into()
                } else {
                    name
                },
                action,
            }),
            _ => anyhow::bail!("Only `MenuItem::Action` is supported for dock menu on Windows."),
        }
    }
}

// This code is based on the example from Microsoft:
// https://github.com/microsoft/Windows-classic-samples/blob/main/Samples/Win7Samples/winui/shell/appshellintegration/RecipePropertyHandler/RecipePropertyHandler.cpp
pub(crate) fn update_jump_list(
    recent_workspaces: &[SmallVec<[PathBuf; 2]>],
    dock_menus: &[(SharedString, SharedString)],
) -> anyhow::Result<Vec<SmallVec<[PathBuf; 2]>>> {
    let (list, removed) = create_destination_list()?;
    fill_destination_list(&list, recent_workspaces, dock_menus, &removed)?;
    Ok(removed)
}

fn fill_destination_list(
    list: &ICustomDestinationList,
    recent_workspaces: &[SmallVec<[PathBuf; 2]>],
    dock_menus: &[(SharedString, SharedString)],
    removed: &Vec<SmallVec<[PathBuf; 2]>>,
) -> anyhow::Result<()> {
    add_recent_folders(list, recent_workspaces, removed)?;
    add_dock_menu(list, dock_menus)?;
    unsafe { list.CommitList() }?;
    Ok(())
}

// Copied from:
// https://github.com/microsoft/windows-rs/blob/0fc3c2e5a13d4316d242bdeb0a52af611eba8bd4/crates/libs/windows/src/Windows/Win32/Storage/EnhancedStorage/mod.rs#L1881
const PKEY_TITLE: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xf29f85e0_4ff9_1068_ab91_08002b27b3d9),
    pid: 2,
};

fn create_destination_list() -> anyhow::Result<(ICustomDestinationList, Vec<SmallVec<[PathBuf; 2]>>)>
{
    let list: ICustomDestinationList =
        unsafe { CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER) }?;

    let mut slots = 0;
    let user_removed: IObjectArray = unsafe { list.BeginList(&mut slots) }?;

    let count = unsafe { user_removed.GetCount() }?;
    if count == 0 {
        return Ok((list, Vec::new()));
    }

    let mut removed = Vec::with_capacity(count as usize);
    for i in 0..count {
        let shell_link: IShellLinkW = unsafe { user_removed.GetAt(i)? };
        let description = {
            // INFOTIPSIZE is the maximum size of the buffer
            // see https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-ishelllinkw-getdescription
            let mut buffer = [0u16; INFOTIPSIZE as usize];
            unsafe { shell_link.GetDescription(&mut buffer)? };
            let len = unsafe { u_strlen(buffer.as_ptr()) };
            String::from_utf16_lossy(&buffer[..len as usize])
        };
        let args = description.split('\n').map(PathBuf::from).collect();

        removed.push(args);
    }

    Ok((list, removed))
}

fn add_dock_menu(
    list: &ICustomDestinationList,
    dock_menus: &[(SharedString, SharedString)],
) -> anyhow::Result<()> {
    unsafe {
        let tasks: IObjectCollection =
            CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)?;
        for (idx, (name, description)) in dock_menus.iter().enumerate() {
            let argument = HSTRING::from(format!("--dock-action {}", idx));
            let description = HSTRING::from(description.as_str());
            let display = name.as_str();
            let task = create_shell_link(argument, description, None, display)?;
            tasks.AddObject(&task)?;
        }
        list.AddUserTasks(&tasks)?;
        Ok(())
    }
}

fn add_recent_folders(
    list: &ICustomDestinationList,
    entries: &[SmallVec<[PathBuf; 2]>],
    removed: &Vec<SmallVec<[PathBuf; 2]>>,
) -> anyhow::Result<()> {
    unsafe {
        let tasks: IObjectCollection =
            CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)?;

        for folder_path in entries.iter().filter(|path| !removed.contains(path)) {
            let argument = HSTRING::from(encode_arguments(folder_path));

            let description = HSTRING::from(
                folder_path
                    .iter()
                    .map(|path| path.to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("\n"),
            );
            // simulate folder icon
            // https://github.com/microsoft/vscode/blob/7a5dc239516a8953105da34f84bae152421a8886/src/vs/platform/workspaces/electron-main/workspacesHistoryMainService.ts#L380
            let icon = HSTRING::from("explorer.exe");

            let display = folder_path
                .iter()
                .map(|p| {
                    p.file_name()
                        .map(|name| name.to_string_lossy())
                        .unwrap_or_else(|| p.to_string_lossy())
                })
                .join(", ");

            tasks.AddObject(&create_shell_link(
                argument,
                description,
                Some(icon),
                &display,
            )?)?;
        }

        if tasks.GetCount().unwrap_or(0) > 0 {
            match list.AppendCategory(&HSTRING::from("Recent Folders"), &tasks) {
                // Windows refuses custom categories while recent items are turned off by the user
                // or by policy, but still accepts tasks.
                Err(error) if error.code() == E_ACCESSDENIED => {
                    log::debug!("Windows doesn't allow recent folders in the jump list: {error}");
                }
                result => result?,
            }
        }
        Ok(())
    }
}

fn create_shell_link(
    argument: HSTRING,
    description: HSTRING,
    icon: Option<HSTRING>,
    display: &str,
) -> anyhow::Result<IShellLinkW> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let exe_path = HSTRING::from(std::env::current_exe()?.as_os_str());
        link.SetPath(&exe_path)?;
        link.SetArguments(&argument)?;
        link.SetDescription(&description)?;
        if let Some(icon) = icon {
            link.SetIconLocation(&icon, 0)?;
        }
        let store: IPropertyStore = link.cast()?;
        let title = PROPVARIANT::from(display);
        store.SetValue(&PKEY_TITLE, &title)?;
        store.Commit()?;

        Ok(link)
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, ffi::c_void, rc::Rc};

    use smallvec::smallvec;
    use windows::{
        Win32::{
            Foundation::{E_FAIL, E_NOTIMPL, HLOCAL, LocalFree, S_OK},
            System::Com::{COINIT_MULTITHREADED, CoInitializeEx},
            UI::Shell::{CommandLineToArgvW, ICustomDestinationList_Impl, KNOWNDESTCATEGORY},
        },
        core::{HRESULT, PCWSTR, Ref, Result, implement},
    };

    use super::*;

    /// A destination list that answers custom categories with `category_result` and records what it
    /// accepts.
    #[implement(ICustomDestinationList)]
    struct FakeList {
        category_result: HRESULT,
        accepted: Rc<RefCell<Vec<String>>>,
    }

    impl ICustomDestinationList_Impl for FakeList_Impl {
        fn AppendCategory(&self, _: &PCWSTR, links: Ref<IObjectArray>) -> Result<()> {
            self.category_result.ok()?;
            let links = links.ok()?;
            // SAFETY: The caller passes a live array of shell links.
            for index in 0..unsafe { links.GetCount()? } {
                let mut arguments = [0; 1024];
                unsafe {
                    let link: IShellLinkW = links.GetAt(index)?;
                    link.GetArguments(&mut arguments)?;
                }
                self.accepted
                    .borrow_mut()
                    .push(format!("{:?}", parse_arguments(&arguments)));
            }
            Ok(())
        }

        fn AddUserTasks(&self, tasks: Ref<IObjectArray>) -> Result<()> {
            // SAFETY: The caller passes a live array.
            let count = unsafe { tasks.ok()?.GetCount()? };
            self.accepted.borrow_mut().push(format!("{count} tasks"));
            Ok(())
        }

        fn CommitList(&self) -> Result<()> {
            self.accepted.borrow_mut().push("commit".into());
            Ok(())
        }

        fn SetAppID(&self, _: &PCWSTR) -> Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn BeginList(&self, _: *mut u32, _: *const GUID, _: *mut *mut c_void) -> Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn AppendKnownCategory(&self, _: KNOWNDESTCATEGORY) -> Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn GetRemovedDestinations(&self, _: *const GUID, _: *mut *mut c_void) -> Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn DeleteList(&self, _: &PCWSTR) -> Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn AbortList(&self) -> Result<()> {
            Err(E_NOTIMPL.into())
        }
    }

    fn initialize_com() -> anyhow::Result<()> {
        // SAFETY: Each test runs on a thread of its own, which ends with the test.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
        Ok(())
    }

    /// The arguments an app started with this null-terminated command line receives.
    fn parse_arguments(arguments: &[u16]) -> Vec<String> {
        let command_line = [&*HSTRING::from("app.exe "), arguments].concat();
        let mut count = 0;
        // SAFETY: The command line is null-terminated. The returned array holds `count` strings and
        // is freed after they're copied.
        unsafe {
            let parsed = CommandLineToArgvW(PCWSTR(command_line.as_ptr()), &mut count);
            assert!(!parsed.is_null());
            let arguments = std::slice::from_raw_parts(parsed, count as usize)[1..]
                .iter()
                .map(|argument| argument.to_string().unwrap())
                .collect();
            LocalFree(Some(HLOCAL(parsed.cast())));
            arguments
        }
    }

    fn fill_fake_list(
        category_result: HRESULT,
        folders: SmallVec<[PathBuf; 2]>,
    ) -> (anyhow::Result<()>, Vec<String>) {
        let accepted = Rc::new(RefCell::new(Vec::new()));
        let list = FakeList {
            category_result,
            accepted: accepted.clone(),
        }
        .into();
        let dock_menus = [("New Window".into(), "Opens a new window".into())];
        let result = fill_destination_list(&list, &[folders], &dock_menus, &Vec::new());
        (result, accepted.take())
    }

    #[test]
    fn dock_menu_is_kept_when_recent_items_are_turned_off() -> anyhow::Result<()> {
        initialize_com()?;
        let (result, accepted) = fill_fake_list(E_ACCESSDENIED, smallvec![r"C:\code".into()]);
        result?;
        assert_eq!(accepted, ["1 tasks", "commit"]);
        Ok(())
    }

    #[test]
    fn recent_folders_open_with_their_exact_paths() -> anyhow::Result<()> {
        initialize_com()?;
        for folders in [
            vec![r"C:\my code\project"],
            vec![r"D:\"],
            vec![r"D:\", r"\\server\share\", r"C:\code"],
        ] {
            let (result, accepted) =
                fill_fake_list(S_OK, folders.iter().map(PathBuf::from).collect());
            result?;
            assert_eq!(accepted, [&format!("{folders:?}"), "1 tasks", "commit"]);
        }
        Ok(())
    }

    #[test]
    fn other_category_errors_are_reported() -> anyhow::Result<()> {
        initialize_com()?;
        let (result, accepted) = fill_fake_list(E_FAIL, smallvec![r"C:\code".into()]);
        assert!(result.is_err());
        assert!(accepted.is_empty(), "{accepted:?}");
        Ok(())
    }
}
