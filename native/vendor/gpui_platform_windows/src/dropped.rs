//! What another program drags over a window that is no file of this computer: text, and the pictures
//! a browser offers as the contents of files that are nowhere.
use std::{path::Path, sync::LazyLock};

use gpui::{ExternalImages, ExternalOffer, ExternalText, Image, ImageFormat};
use gpui_util::ResultExt;
use windows::{
    Win32::{
        Foundation::S_OK,
        System::{
            Com::{
                DVASPECT_CONTENT, FORMATETC, IDataObject, IStream, STGMEDIUM, STREAM_SEEK_SET,
                TYMED_HGLOBAL, TYMED_ISTREAM,
            },
            DataExchange::RegisterClipboardFormatW,
            Ole::{CF_UNICODETEXT, ReleaseStgMedium},
        },
        UI::Shell::{CFSTR_FILECONTENTS, CFSTR_FILEDESCRIPTORW, FD_FILESIZE, FILEDESCRIPTORW},
    },
    core::PCWSTR,
};

use crate::LockedGlobal;

static NAMES: LazyLock<u16> = LazyLock::new(|| registered(CFSTR_FILEDESCRIPTORW));
static CONTENTS: LazyLock<u16> = LazyLock::new(|| registered(CFSTR_FILECONTENTS));

/// The number of a format, none of which is 0.
fn registered(name: PCWSTR) -> u16 {
    unsafe { RegisterClipboardFormatW(name) as u16 }
}

/// What is offered, which is released once it was read.
struct Held(STGMEDIUM);

impl Held {
    fn read(data: &IDataObject, format: u16, index: i32, tymed: i32) -> Option<Self> {
        let asked = FORMATETC {
            cfFormat: format,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: index,
            tymed: tymed as u32,
        };
        // Of those that lack it some answer the question with an error, and others only the reading.
        if index < 0 && unsafe { data.QueryGetData(&asked) } != S_OK {
            return None;
        }
        unsafe { data.GetData(&asked) }.log_err().map(Self)
    }

    fn global(&self) -> Option<LockedGlobal> {
        let is_global = self.0.tymed == TYMED_HGLOBAL.0 as u32;
        is_global.then(|| LockedGlobal::lock(unsafe { self.0.u.hGlobal }))?
    }

    fn bytes(&self) -> Option<Vec<u8>> {
        if self.0.tymed == TYMED_ISTREAM.0 as u32 {
            return read_all(unsafe { self.0.u.pstm.as_ref() }?);
        }
        Some(self.global()?.as_bytes().to_vec())
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        unsafe { ReleaseStgMedium(&mut self.0) };
    }
}

fn read_all(stream: &IStream) -> Option<Vec<u8>> {
    unsafe { stream.Seek(0, STREAM_SEEK_SET, None) }.log_err();
    let mut bytes = Vec::new();
    let mut part = vec![0u8; 1 << 16];
    loop {
        let mut read = 0;
        let room = part.len() as u32;
        let went = unsafe { stream.Read(part.as_mut_ptr().cast(), room, Some(&mut read)) };
        went.ok().log_err()?;
        if read == 0 {
            return Some(bytes);
        }
        bytes.extend_from_slice(&part[..read as usize]);
    }
}

/// The format a picture's name tells.
fn picture(name: &str) -> Option<ImageFormat> {
    let extension = Path::new(name).extension()?.to_ascii_lowercase();
    Some(match extension.to_str()? {
        "png" => ImageFormat::Png,
        "jpg" | "jpeg" | "jfif" | "pjpeg" | "pjp" => ImageFormat::Jpeg,
        "webp" => ImageFormat::Webp,
        "gif" => ImageFormat::Gif,
        "bmp" => ImageFormat::Bmp,
        _ => return None,
    })
}

/// The pictures among the files `listed` describes (`FILEGROUPDESCRIPTORW`): which file each is, its
/// format, and its size where that is told.
fn pictures(listed: &[u8]) -> Vec<(i32, ImageFormat, Option<usize>)> {
    let Some((count, files)) = listed.split_first_chunk::<4>() else {
        return Vec::new();
    };
    let files = files.chunks_exact(size_of::<FILEDESCRIPTORW>());
    let files = files.take(u32::from_ne_bytes(*count) as usize).enumerate();
    let pictures = files.filter_map(|(at, file)| {
        // It is a list of packed structures of plain numbers, each as long as this.
        let file = unsafe { file.as_ptr().cast::<FILEDESCRIPTORW>().read_unaligned() };
        let name = file.cFileName;
        let ends = name.iter().position(|letter| *letter == 0);
        let name = String::from_utf16_lossy(&name[..ends.unwrap_or(name.len())]);
        let told = file.dwFlags & FD_FILESIZE.0 as u32 != 0;
        let size = (file.nFileSizeHigh as usize) << 32 | file.nFileSizeLow as usize;
        Some((at as i32, picture(&name)?, told.then_some(size)))
    });
    pictures.collect()
}

fn listed(data: &IDataObject) -> Vec<(i32, ImageFormat, Option<usize>)> {
    let names = Held::read(data, *NAMES, -1, TYMED_HGLOBAL.0);
    let names = names.as_ref().and_then(Held::global);
    names.map_or(Vec::new(), |names| pictures(names.as_bytes()))
}

/// What of `data` a window can take that is no file: pictures, which are read once they are dropped,
/// or else text.
pub(crate) fn offered(data: &IDataObject) -> Option<ExternalOffer> {
    if !listed(data).is_empty() {
        return Some(ExternalOffer::Images(ExternalImages::default()));
    }
    let text = Held::read(data, CF_UNICODETEXT.0, -1, TYMED_HGLOBAL.0)?;
    let text = text.global()?.as_text().replace("\r\n", "\n");
    (!text.is_empty()).then(|| ExternalOffer::Text(ExternalText(text.into())))
}

/// The pictures that were dropped, or none where `data` offered none.
pub(crate) fn dropped_images(data: &IDataObject) -> Option<ExternalOffer> {
    let listed = listed(data);
    if listed.is_empty() {
        return None;
    }
    let images = listed.into_iter().filter_map(|(at, format, size)| {
        let held = Held::read(data, *CONTENTS, at, TYMED_HGLOBAL.0 | TYMED_ISTREAM.0)?;
        let mut bytes = held.bytes()?;
        // Memory can be larger than what was asked of it.
        bytes.truncate(size.unwrap_or(bytes.len()));
        (!bytes.is_empty()).then(|| Image::from_bytes(format, bytes))
    });
    Some(ExternalOffer::Images(ExternalImages(images.collect())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::ManuallyDrop;
    use windows::{
        Win32::{
            Foundation::{DV_E_FORMATETC, E_NOTIMPL, HGLOBAL},
            System::{
                Com::{
                    IAdviseSink, IDataObject_Impl, IEnumFORMATETC, IEnumSTATDATA, STGMEDIUM_0,
                    StructuredStorage::CreateStreamOnHGlobal,
                },
                Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
            },
        },
        core::{BOOL, HRESULT, Ref, implement},
    };

    /// What a program drags: each format with the file it is of, if of one, and its bytes, some of
    /// which it hands over as a stream.
    #[implement(IDataObject)]
    struct Dragged(Vec<(u16, i32, Vec<u8>, bool)>);

    fn global(bytes: &[u8]) -> HGLOBAL {
        unsafe {
            let global = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).unwrap();
            GlobalLock(global)
                .cast::<u8>()
                .copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
            GlobalUnlock(global).ok();
            global
        }
    }

    impl Dragged_Impl {
        fn find(&self, asked: *const FORMATETC) -> Option<&(u16, i32, Vec<u8>, bool)> {
            let asked = unsafe { &*asked };
            let mut own = self.0.iter();
            own.find(|own| own.0 == asked.cfFormat && own.1 == asked.lindex)
        }
    }

    impl IDataObject_Impl for Dragged_Impl {
        fn GetData(&self, asked: *const FORMATETC) -> windows::core::Result<STGMEDIUM> {
            let (_, _, bytes, streams) = self.find(asked).ok_or(DV_E_FORMATETC)?;
            let global = global(bytes);
            let (tymed, u) = match streams {
                true => {
                    let stream = unsafe { CreateStreamOnHGlobal(global, true) }?;
                    // Left at its end by whoever wrote it.
                    unsafe { stream.Seek(bytes.len() as i64, STREAM_SEEK_SET, None) }?;
                    let pstm = ManuallyDrop::new(Some(stream));
                    (TYMED_ISTREAM, STGMEDIUM_0 { pstm })
                }
                false => (TYMED_HGLOBAL, STGMEDIUM_0 { hGlobal: global }),
            };
            Ok(STGMEDIUM {
                tymed: tymed.0 as u32,
                u,
                pUnkForRelease: ManuallyDrop::new(None),
            })
        }

        fn QueryGetData(&self, asked: *const FORMATETC) -> HRESULT {
            self.find(asked).map_or(DV_E_FORMATETC, |_| S_OK)
        }

        fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> windows::core::Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, _: *mut FORMATETC) -> HRESULT {
            E_NOTIMPL
        }

        fn SetData(
            &self,
            _: *const FORMATETC,
            _: *const STGMEDIUM,
            _: BOOL,
        ) -> windows::core::Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn EnumFormatEtc(&self, _: u32) -> windows::core::Result<IEnumFORMATETC> {
            Err(E_NOTIMPL.into())
        }

        fn DAdvise(
            &self,
            _: *const FORMATETC,
            _: u32,
            _: Ref<IAdviseSink>,
        ) -> windows::core::Result<u32> {
            Err(E_NOTIMPL.into())
        }

        fn DUnadvise(&self, _: u32) -> windows::core::Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn EnumDAdvise(&self) -> windows::core::Result<IEnumSTATDATA> {
            Err(E_NOTIMPL.into())
        }
    }

    fn text(text: &str) -> (u16, i32, Vec<u8>, bool) {
        let words = text.encode_utf16().chain([0]);
        let bytes = words.flat_map(u16::to_ne_bytes).collect();
        (CF_UNICODETEXT.0, -1, bytes, false)
    }

    /// The list of files of these names and sizes.
    fn names(files: &[(&str, Option<u32>)]) -> (u16, i32, Vec<u8>, bool) {
        let mut listed = (files.len() as u32).to_ne_bytes().to_vec();
        for (name, size) in files {
            let mut file = FILEDESCRIPTORW::default();
            let mut letters = [0; 260];
            for (letter, of) in letters.iter_mut().zip(name.encode_utf16()) {
                *letter = of;
            }
            file.cFileName = letters;
            if let Some(size) = size {
                file.dwFlags = FD_FILESIZE.0 as u32;
                file.nFileSizeLow = *size;
            }
            let at = std::ptr::from_ref(&file).cast::<u8>();
            let bytes = unsafe { std::slice::from_raw_parts(at, size_of::<FILEDESCRIPTORW>()) };
            listed.extend_from_slice(bytes);
        }
        (*NAMES, -1, listed, false)
    }

    #[test]
    fn text_is_offered_and_what_is_neither_is_not() {
        let data: IDataObject = Dragged(vec![text("Two\r\nlines")]).into();
        let offer = ExternalOffer::Text(ExternalText("Two\nlines".into()));
        assert_eq!(offered(&data), Some(offer));
        assert_eq!(dropped_images(&data), None);
        let data: IDataObject = Dragged(vec![]).into();
        assert_eq!(offered(&data), None);
        let data: IDataObject = Dragged(vec![names(&[("mail.msg", None)])]).into();
        assert_eq!(offered(&data), None);
    }

    #[test]
    fn a_page_s_pictures_are_read_as_they_are_dropped() {
        let files = names(&[
            ("cat.PNG", Some(3)),
            ("page.html", None),
            ("dog.jfif", None),
        ]);
        let data: IDataObject = Dragged(vec![
            text("https://example.com/cat"),
            files,
            // More memory than the picture fills.
            (*CONTENTS, 0, vec![1, 2, 3, 0, 0], false),
            (*CONTENTS, 2, vec![7; 70_000], true),
        ])
        .into();
        let none = ExternalOffer::Images(ExternalImages::default());
        assert_eq!(offered(&data), Some(none));
        let Some(ExternalOffer::Images(ExternalImages(images))) = dropped_images(&data) else {
            panic!("no pictures");
        };
        let images: Vec<_> = images
            .iter()
            .map(|it| (it.format, it.bytes.len()))
            .collect();
        assert_eq!(images, [(ImageFormat::Png, 3), (ImageFormat::Jpeg, 70_000)]);
    }
}
