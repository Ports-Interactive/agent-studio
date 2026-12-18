//! Native file/folder pickers. An empty successful selection is explicit cancellation.
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    thread,
};

pub type Selection = Receiver<Result<Vec<PathBuf>, String>>;

#[derive(Clone, Debug)]
pub struct FileType {
    pub name: String,
    pub extensions: Vec<String>,
}

impl FileType {
    pub fn new(name: &str, extensions: &[&str]) -> Self {
        Self {
            name: name.into(),
            extensions: extensions.iter().map(|ext| ext.to_string()).collect(),
        }
    }
    fn valid(&self) -> bool {
        !self.name.trim().is_empty()
            && !self.name.contains('\0')
            && !self.extensions.is_empty()
            && self.extensions.iter().all(|ext| {
                !ext.is_empty()
                    && !ext.starts_with('.')
                    && !ext.ends_with('.')
                    && ext
                        .chars()
                        .all(|ch| ch.is_alphanumeric() || matches!(ch, '.' | '-' | '_' | '+'))
            })
    }

    #[cfg(any(windows, test))]
    fn pattern(&self) -> String {
        self.extensions
            .iter()
            .map(|ext| format!("*.{ext}"))
            .collect::<Vec<_>>()
            .join(";")
    }
}

#[derive(Clone, Debug)]
enum Kind {
    Files,
    File,
    Folder,
    Save(String),
}
#[derive(Clone, Debug)]
pub struct Dialog {
    kind: Kind,
    title: Option<String>,
    initial: Option<PathBuf>,
    filters: Vec<FileType>,
}

impl Dialog {
    fn new(kind: Kind) -> Self {
        Self {
            kind,
            title: None,
            initial: None,
            filters: vec![],
        }
    }
    pub fn files() -> Self {
        Self::new(Kind::Files)
    }
    pub fn file() -> Self {
        Self::new(Kind::File)
    }
    pub fn folder() -> Self {
        Self::new(Kind::Folder)
    }
    pub fn save(name: &str) -> Self {
        Self::new(Kind::Save(name.into()))
    }
    pub fn title(mut self, title: &str) -> Self {
        self.title = Some(title.into());
        self
    }
    pub fn initial(mut self, folder: &Path) -> Self {
        self.initial = Some(folder.into());
        self
    }
    pub fn filter(mut self, kind: FileType) -> Self {
        self.filters.push(kind);
        self
    }
    fn validate(&self) -> Result<(), String> {
        if let Kind::Save(name) = &self.kind {
            if name.trim().is_empty()
                || matches!(name.as_str(), "." | "..")
                || name.contains(['\0', '/', '\\', ':'])
            {
                return Err("Choose a file name without a folder.".into());
            }
        }
        if self
            .title
            .as_deref()
            .is_some_and(|title| title.contains('\0'))
            || self.initial.as_ref().is_some_and(|path| {
                !path.is_absolute() || path.as_os_str().as_encoded_bytes().contains(&0)
            })
            || (matches!(self.kind, Kind::Folder) && !self.filters.is_empty())
            || !self.filters.iter().all(FileType::valid)
        {
            return Err("Invalid file picker settings.".into());
        }
        Ok(())
    }
}

pub(crate) fn start(window: isize, isolated: bool, dialog: Dialog) -> Selection {
    let (out, selection) = mpsc::channel();
    if isolated {
        let _ = out.send(Err(crate::shell::ISOLATED.into()));
        return selection;
    }
    let failed = out.clone();
    if thread::Builder::new()
        .name("studio-native-dialog".into())
        .spawn(move || {
            let _ = out.send(dialog.validate().and_then(|()| choose(window, &dialog)));
        })
        .is_err()
    {
        let _ = failed.send(Err("Could not start the file picker.".into()));
    }
    selection
}

#[cfg(not(windows))]
fn choose(_: isize, _: &Dialog) -> Result<Vec<PathBuf>, String> {
    Err("The Windows file picker is unavailable.".into())
}

#[cfg(windows)]
fn choose(window: isize, dialog: &Dialog) -> Result<Vec<PathBuf>, String> {
    use windows::{core::HRESULT, Win32::Foundation::ERROR_CANCELLED};
    if !crate::windows_shell::valid(window) {
        return Err("Application window unavailable.".into());
    }
    match windows_dialog::run(window, dialog) {
        Ok(paths) => Ok(paths),
        Err(error) if error.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => Ok(vec![]),
        Err(error) => Err(format!(
            "Could not open the file picker ({:#x}).",
            error.code().0
        )),
    }
}

#[cfg(windows)]
mod windows_dialog {
    use super::*;
    use std::{
        ffi::OsString,
        os::windows::ffi::{OsStrExt, OsStringExt},
    };
    use windows::{
        core::{Result, PCWSTR},
        Win32::{
            Foundation::HWND,
            System::Com::{
                CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
            },
            UI::Shell::{
                Common::COMDLG_FILTERSPEC, FileOpenDialog, FileSaveDialog, IFileDialog,
                IFileOpenDialog, IFileSaveDialog, IShellItem, SHCreateItemFromParsingName,
                FOS_ALLOWMULTISELECT, FOS_DONTADDTORECENT, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM,
                FOS_NOCHANGEDIR, FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS,
                SIGDN_FILESYSPATH,
            },
        },
    };

    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            // SAFETY: dropped on the initializing thread after its COM objects.
            unsafe {
                CoUninitialize();
            }
        }
    }
    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(Some(0)).collect()
    }

    fn path(item: IShellItem) -> Result<PathBuf> {
        // SAFETY: the display-name allocation belongs to us. Preserve native path
        // code units, including values which have no UTF-8 representation.
        unsafe {
            let ptr = item.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = OsString::from_wide(ptr.as_wide());
            CoTaskMemFree(Some(ptr.as_ptr().cast()));
            Ok(PathBuf::from(path))
        }
    }

    fn configure(picker: &IFileDialog, window: isize, dialog: &Dialog) -> Result<()> {
        // SAFETY: this is the COM object's owning apartment. Strings and filter
        // arrays remain alive through Show. No UI callback runs a COM operation.
        unsafe {
            let flags = picker.GetOptions()?
                | FOS_FORCEFILESYSTEM
                | FOS_DONTADDTORECENT
                | FOS_NOCHANGEDIR
                | FOS_PATHMUSTEXIST;
            let kind = match &dialog.kind {
                Kind::Folder => FOS_PICKFOLDERS,
                Kind::Files => FOS_FILEMUSTEXIST | FOS_ALLOWMULTISELECT,
                Kind::File => FOS_FILEMUSTEXIST,
                Kind::Save(name) => {
                    picker.SetFileName(PCWSTR(wide(name).as_ptr()))?;
                    FOS_OVERWRITEPROMPT
                }
            };
            picker.SetOptions(flags | kind)?;
            if let Some(title) = &dialog.title {
                picker.SetTitle(PCWSTR(wide(title).as_ptr()))?;
            }
            if let Some(path) = &dialog.initial {
                let folder: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
                let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(folder.as_ptr()), None)?;
                picker.SetFolder(&item)?;
            }
            let patterns = dialog
                .filters
                .iter()
                .map(|filter| (wide(&filter.name), wide(&filter.pattern())))
                .collect::<Vec<_>>();
            let filters = patterns
                .iter()
                .map(|(name, spec)| COMDLG_FILTERSPEC {
                    pszName: PCWSTR(name.as_ptr()),
                    pszSpec: PCWSTR(spec.as_ptr()),
                })
                .collect::<Vec<_>>();
            if !filters.is_empty() {
                picker.SetFileTypes(&filters)?;
                if matches!(dialog.kind, Kind::Save(_)) {
                    picker.SetDefaultExtension(PCWSTR(
                        wide(&dialog.filters[0].extensions[0]).as_ptr(),
                    ))?;
                }
            }
            picker.Show(Some(HWND(window as _)))
        }
    }

    pub fn run(window: isize, dialog: &Dialog) -> Result<Vec<PathBuf>> {
        // SAFETY: this freshly started STA owns each interface and is uninitialized
        // on return. Each selected shell item must have a filesystem path.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;
            let _com = Apartment;
            if matches!(dialog.kind, Kind::Save(_)) {
                let picker: IFileSaveDialog =
                    CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
                configure(&picker, window, dialog)?;
                return Ok(vec![path(picker.GetResult()?)?]);
            }
            let picker: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            configure(&picker, window, dialog)?;
            let items = picker.GetResults()?;
            (0..items.GetCount()?)
                .map(|index| path(items.GetItemAt(index)?))
                .collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_selections_keep_unicode_and_file_type_groups() {
        let kinds = FileType::new("Images", &["png", "jpg", "webp"]);
        assert_eq!(kinds.pattern(), "*.png;*.jpg;*.webp");
        assert!(Dialog::save("Résumé ✧.png")
            .filter(kinds)
            .validate()
            .is_ok());
        assert!(Dialog::folder()
            .filter(FileType::new("Files", &["png"]))
            .validate()
            .is_err());
        assert!(Dialog::files()
            .filter(FileType::new("Wrong", &["a;*"]))
            .validate()
            .is_err());
        assert!(Dialog::file().title("invalid\0title").validate().is_err());
        assert!(Dialog::save("../another.txt").validate().is_err());
        assert!(Dialog::file()
            .initial(Path::new("relative"))
            .validate()
            .is_err());
        assert!(start(0, true, Dialog::files()).recv().unwrap().is_err());
    }
}
