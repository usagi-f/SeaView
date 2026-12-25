//! Reads archives through 7z.dll, using the COM-like interfaces that 7-Zip defines.

// The names follow the 7-Zip sources (CPP/7zip/Archive/IArchive.h).
#![allow(non_snake_case)]

use std::ffi::c_void;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use windows::Win32::Foundation::{
    E_ABORT, E_FAIL, E_INVALIDARG, E_POINTER, HMODULE, S_FALSE, S_OK,
};
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PropVariantClear};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::Win32::System::Variant::{VT_BOOL, VT_BSTR, VT_UI4, VT_UI8};
use windows::core::{
    Error, GUID, HRESULT, HSTRING, IUnknown, Interface, OutRef, Result, implement, interface, s,
};

#[interface("23170F69-40C1-278A-0000-000300010000")]
unsafe trait ISequentialInStream: IUnknown {
    fn Read(&self, data: *mut c_void, size: u32, processed: *mut u32) -> HRESULT;
}

#[interface("23170F69-40C1-278A-0000-000300030000")]
unsafe trait IInStream: ISequentialInStream {
    fn Seek(&self, offset: i64, origin: u32, position: *mut u64) -> HRESULT;
}

#[interface("23170F69-40C1-278A-0000-000300020000")]
unsafe trait ISequentialOutStream: IUnknown {
    fn Write(&self, data: *const c_void, size: u32, processed: *mut u32) -> HRESULT;
}

#[interface("23170F69-40C1-278A-0000-000000050000")]
unsafe trait IProgress: IUnknown {
    fn SetTotal(&self, total: u64) -> HRESULT;
    fn SetCompleted(&self, completed: *const u64) -> HRESULT;
}

#[interface("23170F69-40C1-278A-0000-000600200000")]
unsafe trait IArchiveExtractCallback: IProgress {
    fn GetStream(&self, index: u32, stream: OutRef<ISequentialOutStream>, mode: i32) -> HRESULT;
    fn PrepareOperation(&self, mode: i32) -> HRESULT;
    fn SetOperationResult(&self, result: i32) -> HRESULT;
}

/// Only the leading methods are declared; the ones after them are not used.
#[interface("23170F69-40C1-278A-0000-000600600000")]
unsafe trait IInArchive: IUnknown {
    fn Open(&self, stream: *mut c_void, max_start: *const u64, callback: *mut c_void) -> HRESULT;
    fn Close(&self) -> HRESULT;
    fn GetNumberOfItems(&self, count: *mut u32) -> HRESULT;
    fn GetProperty(&self, index: u32, id: u32, value: *mut PROPVARIANT) -> HRESULT;
    fn Extract(&self, indices: *const u32, count: u32, test: i32, callback: *mut c_void)
    -> HRESULT;
    fn GetArchiveProperty(&self, id: u32, value: *mut PROPVARIANT) -> HRESULT;
}

const PROP_PATH: u32 = 3;
const PROP_IS_DIR: u32 = 6;
const PROP_SOLID: u32 = 13;

/// What `GetProcAddress` returns.
type AnyFunction = unsafe extern "system" fn() -> isize;
type CreateObject =
    unsafe extern "system" fn(*const GUID, *const GUID, *mut *mut c_void) -> HRESULT;

/// Finds 7z.dll next to the executable, or in an installed 7-Zip. Only absolute paths are
/// tried, so that a DLL planted next to an archive is never loaded.
fn library() -> Option<CreateObject> {
    static LIBRARY: OnceLock<Option<CreateObject>> = OnceLock::new();
    *LIBRARY.get_or_init(|| {
        let beside = std::env::current_exe()
            .ok()
            .and_then(|p| Some(p.parent()?.join("7z.dll")));
        let installed = std::env::var_os("ProgramW6432")
            .or_else(|| std::env::var_os("ProgramFiles"))
            .map(|p| PathBuf::from(p).join("7-Zip").join("7z.dll"));
        [beside, installed]
            .into_iter()
            .flatten()
            .filter(|p| p.is_absolute())
            .find_map(|path| {
                let flags = LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32;
                unsafe {
                    let module: HMODULE =
                        LoadLibraryExW(&HSTRING::from(path.as_path()), None, flags).ok()?;
                    let function = GetProcAddress(module, s!("CreateObject"))?;
                    Some(std::mem::transmute::<AnyFunction, CreateObject>(function))
                }
            })
    })
}

pub fn is_available() -> bool {
    library().is_some()
}

/// Recognizes a format by content, since extensions such as .cbr are often wrong.
/// Returns the byte that identifies the format in 7-Zip's class IDs.
fn detect_format(head: &[u8]) -> Option<u8> {
    match head {
        [b'P', b'K', 3, 4, ..] | [b'P', b'K', 5, 6, ..] => Some(0x01),
        [b'7', b'z', 0xBC, 0xAF, 0x27, 0x1C, ..] => Some(0x07),
        [b'R', b'a', b'r', b'!', 0x1A, 0x07, 0x00, ..] => Some(0x03),
        [b'R', b'a', b'r', b'!', 0x1A, 0x07, 0x01, 0x00, ..] => Some(0xCC),
        [_, _, b'-', b'l', b'h' | b'z', _, b'-', ..] => Some(0x06),
        _ => None,
    }
}

#[implement(IInStream)]
struct InStream(Mutex<File>);

impl ISequentialInStream_Impl for InStream_Impl {
    unsafe fn Read(&self, data: *mut c_void, size: u32, processed: *mut u32) -> HRESULT {
        let mut read = 0;
        if size > 0 {
            let buffer =
                unsafe { std::slice::from_raw_parts_mut(data.cast::<u8>(), size as usize) };
            match self.0.lock().unwrap().read(buffer) {
                Ok(n) => read = n as u32,
                Err(_) => return E_FAIL,
            }
        }
        if !processed.is_null() {
            unsafe { *processed = read };
        }
        S_OK
    }
}

impl IInStream_Impl for InStream_Impl {
    unsafe fn Seek(&self, offset: i64, origin: u32, position: *mut u64) -> HRESULT {
        let from = match origin {
            0 => SeekFrom::Start(offset as u64),
            1 => SeekFrom::Current(offset),
            2 => SeekFrom::End(offset),
            _ => return E_INVALIDARG,
        };
        match self.0.lock().unwrap().seek(from) {
            Ok(new) => {
                if !position.is_null() {
                    unsafe { *position = new };
                }
                S_OK
            }
            Err(_) => E_FAIL,
        }
    }
}

/// Receives extracted items.
pub trait Sink {
    /// Returns where to write an item, or an error to stop extracting.
    fn begin(&mut self, index: u32) -> std::io::Result<Box<dyn Write + Send>>;
    fn end(&mut self, index: u32, ok: bool);
    /// Checked while extracting, so that a long run can be stopped.
    fn is_cancelled(&self) -> bool;
}

type Writer = Arc<Mutex<Option<Box<dyn Write + Send>>>>;

#[implement(ISequentialOutStream)]
struct OutStream(Writer);

impl ISequentialOutStream_Impl for OutStream_Impl {
    unsafe fn Write(&self, data: *const c_void, size: u32, processed: *mut u32) -> HRESULT {
        if size > 0 {
            let buffer = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), size as usize) };
            let mut writer = self.0.lock().unwrap();
            if !writer.as_mut().is_some_and(|w| w.write_all(buffer).is_ok()) {
                return E_FAIL;
            }
        }
        if !processed.is_null() {
            unsafe { *processed = size };
        }
        S_OK
    }
}

/// Valid while `Archive::extract` runs; 7-Zip releases the callback before it returns.
struct SinkPointer(*mut dyn Sink);

// 7-Zip does not overlap its calls to an extract callback.
unsafe impl Send for SinkPointer {}
unsafe impl Sync for SinkPointer {}

#[implement(IArchiveExtractCallback)]
struct ExtractCallback {
    sink: SinkPointer,
    /// The item being extracted and where it goes.
    current: Mutex<Option<(u32, Writer)>>,
}

impl ExtractCallback_Impl {
    #[allow(clippy::mut_from_ref)]
    unsafe fn sink(&self) -> &mut dyn Sink {
        unsafe { &mut *self.sink.0 }
    }
}

impl IProgress_Impl for ExtractCallback_Impl {
    unsafe fn SetTotal(&self, _total: u64) -> HRESULT {
        S_OK
    }

    unsafe fn SetCompleted(&self, _completed: *const u64) -> HRESULT {
        if unsafe { self.sink() }.is_cancelled() {
            E_ABORT
        } else {
            S_OK
        }
    }
}

impl IArchiveExtractCallback_Impl for ExtractCallback_Impl {
    unsafe fn GetStream(
        &self,
        index: u32,
        stream: OutRef<ISequentialOutStream>,
        mode: i32,
    ) -> HRESULT {
        const EXTRACT: i32 = 0;
        // Without a stream 7-Zip skips the item, which solid archives need for other items.
        if mode != EXTRACT {
            return stream.write(None).into();
        }
        match unsafe { self.sink() }.begin(index) {
            Ok(writer) => {
                let writer: Writer = Arc::new(Mutex::new(Some(writer)));
                *self.current.lock().unwrap() = Some((index, writer.clone()));
                stream.write(Some(OutStream(writer).into())).into()
            }
            Err(_) => E_ABORT,
        }
    }

    unsafe fn PrepareOperation(&self, _mode: i32) -> HRESULT {
        S_OK
    }

    unsafe fn SetOperationResult(&self, result: i32) -> HRESULT {
        let current = self.current.lock().unwrap().take();
        if let Some((index, writer)) = current {
            // Close a file before announcing it, even if 7-Zip still holds the stream.
            writer.lock().unwrap().take();
            unsafe { self.sink() }.end(index, result == 0);
        }
        S_OK
    }
}

pub struct Item {
    pub index: u32,
    /// The path inside the archive, with `/` between folders.
    pub path: String,
}

pub struct Archive {
    raw: IInArchive,
    pub items: Vec<Item>,
    pub solid: bool,
}

// 7-Zip's objects may be used from any thread, as long as calls do not overlap.
unsafe impl Send for Archive {}

impl Archive {
    pub fn open(path: &Path) -> Result<Self> {
        let create = library().ok_or_else(|| Error::from(E_FAIL))?;
        let mut file = File::open(path)?;
        let mut head = [0; 8];
        let length = file.read(&mut head)?;
        file.rewind()?;
        let format = detect_format(&head[..length]).ok_or_else(|| Error::from(E_INVALIDARG))?;
        let class =
            GUID::from_u128(0x23170F69_40C1_278A_1000_000110000000 | (format as u128) << 16);
        unsafe {
            let mut raw = std::ptr::null_mut();
            create(&class, &IInArchive::IID, &mut raw).ok()?;
            if raw.is_null() {
                return Err(E_POINTER.into());
            }
            let raw = IInArchive::from_raw(raw);
            let stream: IInStream = InStream(Mutex::new(file)).into();
            let result = raw.Open(stream.as_raw(), &(1 << 20), std::ptr::null_mut());
            // S_FALSE means "not an archive of this format", which is not an error code.
            if result != S_OK {
                return Err(if result == S_FALSE {
                    E_INVALIDARG
                } else {
                    result
                }
                .into());
            }
            let mut archive = Self {
                raw,
                items: Vec::new(),
                solid: false,
            };
            archive.solid = archive.flag(None, PROP_SOLID);
            let mut count = 0;
            archive.raw.GetNumberOfItems(&mut count).ok()?;
            for index in 0..count {
                if archive.flag(Some(index), PROP_IS_DIR) {
                    continue;
                }
                let path = archive.path(index).replace('\\', "/");
                archive.items.push(Item { index, path });
            }
            Ok(archive)
        }
    }

    unsafe fn property<R>(
        &self,
        index: Option<u32>,
        id: u32,
        read: impl FnOnce(&PROPVARIANT) -> R,
    ) -> R {
        let mut value = PROPVARIANT::default();
        unsafe {
            // A failure leaves the value empty, which reads as "not set".
            let _ = match index {
                Some(index) => self.raw.GetProperty(index, id, &mut value),
                None => self.raw.GetArchiveProperty(id, &mut value),
            };
            let result = read(&value);
            let _ = PropVariantClear(&mut value);
            result
        }
    }

    unsafe fn flag(&self, index: Option<u32>, id: u32) -> bool {
        unsafe {
            self.property(index, id, |value| {
                let v = &value.Anonymous.Anonymous;
                match v.vt {
                    VT_BOOL => v.Anonymous.boolVal.as_bool(),
                    VT_UI4 => v.Anonymous.ulVal != 0,
                    VT_UI8 => v.Anonymous.uhVal != 0,
                    _ => false,
                }
            })
        }
    }

    unsafe fn path(&self, index: u32) -> String {
        unsafe {
            self.property(Some(index), PROP_PATH, |value| {
                let v = &value.Anonymous.Anonymous;
                if v.vt == VT_BSTR {
                    String::from_utf16_lossy(&v.Anonymous.bstrVal)
                } else {
                    String::new()
                }
            })
        }
    }

    /// Extracts items in one pass. `indices` must be in ascending order.
    pub fn extract(&self, indices: &[u32], sink: &mut dyn Sink) -> Result<()> {
        // The callback cannot outlive this call, see `SinkPointer`.
        let sink: *mut (dyn Sink + '_) = sink;
        let sink: *mut dyn Sink = unsafe { std::mem::transmute(sink) };
        let callback: IArchiveExtractCallback = ExtractCallback {
            sink: SinkPointer(sink),
            current: Mutex::new(None),
        }
        .into();
        unsafe {
            self.raw
                .Extract(indices.as_ptr(), indices.len() as u32, 0, callback.as_raw())
                .ok()
        }
    }
}

impl Drop for Archive {
    fn drop(&mut self) {
        let _ = unsafe { self.raw.Close() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_formats_by_content() {
        assert_eq!(detect_format(b"PK\x03\x04...."), Some(0x01));
        assert_eq!(detect_format(b"Rar!\x1a\x07\x01\x00"), Some(0xCC));
        assert_eq!(detect_format(b"Rar!\x1a\x07\x00\xcf"), Some(0x03));
        assert_eq!(detect_format(b"\x20\x8a-lh5-"), Some(0x06));
        assert_eq!(detect_format(b"\x89PNG"), None);
        assert_eq!(detect_format(b""), None);
    }
}
