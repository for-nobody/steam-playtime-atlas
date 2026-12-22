use crate::engine::TEST_VFS;
use rusqlite::ffi;
use std::cell::Cell;
use std::ffi::{c_char, c_int, c_void};
use std::sync::OnceLock;

const NAME: &str = "atlas-test-io";
static NATIVE: OnceLock<usize> = OnceLock::new();
static REGISTERED: OnceLock<()> = OnceLock::new();

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Fault {
    Full,
    Write,
    Sync,
}

thread_local! {
    static ARMED: Cell<Option<Fault>> = const { Cell::new(None) };
    static HIT: Cell<Option<Fault>> = const { Cell::new(None) };
}

pub struct Vfs;

impl Vfs {
    pub fn install() -> Self {
        REGISTERED.get_or_init(|| {
            // SAFETY: SQLite supplies the process-lifetime default Windows VFS.
            // Its callbacks and app data remain intact in a non-default copy.
            unsafe {
                let original = ffi::sqlite3_vfs_find(std::ptr::null());
                assert!(!original.is_null());
                assert!(NATIVE.set(original as usize).is_ok());
                let mut vfs = Box::new(*original);
                vfs.szOsFile = (extension_offset() + size_of::<JournalFile>()) as c_int;
                vfs.zName = c"atlas-test-io".as_ptr();
                vfs.pNext = std::ptr::null_mut();
                vfs.xOpen = Some(open);
                let pointer = Box::into_raw(vfs);
                assert_eq!(ffi::sqlite3_vfs_register(pointer, 0), ffi::SQLITE_OK);
            }
        });
        TEST_VFS.with(|slot| assert!(slot.replace(Some(NAME)).is_none()));
        HIT.set(None);
        Self
    }

    pub fn arm(&self, fault: Fault) {
        ARMED.set(Some(fault));
    }

    pub fn hit(&self) -> Option<Fault> {
        HIT.get()
    }
}

impl Drop for Vfs {
    fn drop(&mut self) {
        ARMED.set(None);
        TEST_VFS.set(None);
    }
}

struct JournalFile {
    native: *const ffi::sqlite3_io_methods,
    methods: ffi::sqlite3_io_methods,
}

fn native() -> *mut ffi::sqlite3_vfs {
    *NATIVE.get().expect("registered VFS") as *mut ffi::sqlite3_vfs
}

unsafe fn extension_offset() -> usize {
    // SAFETY: registration records the live Windows VFS before use.
    let bytes = unsafe { (*native()).szOsFile as usize };
    bytes.next_multiple_of(align_of::<JournalFile>())
}

unsafe fn extension(file: *mut ffi::sqlite3_file) -> *mut JournalFile {
    // SAFETY: SQLite allocates szOsFile including this aligned extension.
    unsafe { file.cast::<u8>().add(extension_offset()).cast() }
}

unsafe extern "C" fn open(
    _: *mut ffi::sqlite3_vfs,
    name: *const c_char,
    file: *mut ffi::sqlite3_file,
    flags: c_int,
    out: *mut c_int,
) -> c_int {
    // SAFETY: forward SQLite's arguments to the registered native callback.
    unsafe {
        let vfs = native();
        let result = ((*vfs).xOpen.unwrap())(vfs, name, file, flags, out);
        if result == ffi::SQLITE_OK && flags & ffi::SQLITE_OPEN_MAIN_JOURNAL != 0 {
            let native = (*file).pMethods;
            let mut methods = *native;
            methods.xClose = Some(close);
            methods.xWrite = Some(write);
            methods.xSync = Some(sync);
            let extra = extension(file);
            extra.write(JournalFile { native, methods });
            (*file).pMethods = &raw const (*extra).methods;
        }
        result
    }
}

unsafe extern "C" fn close(file: *mut ffi::sqlite3_file) -> c_int {
    // SAFETY: these wrappers are installed only on fully opened journal files.
    unsafe {
        let methods = (*extension(file)).native;
        (*file).pMethods = methods;
        ((*methods).xClose.unwrap())(file)
    }
}

unsafe extern "C" fn write(
    file: *mut ffi::sqlite3_file,
    source: *const c_void,
    count: c_int,
    offset: ffi::sqlite3_int64,
) -> c_int {
    match ARMED.get() {
        Some(fault @ (Fault::Full | Fault::Write)) => {
            ARMED.set(None);
            HIT.set(Some(fault));
            if fault == Fault::Full {
                ffi::SQLITE_FULL
            } else {
                ffi::SQLITE_IOERR_WRITE
            }
        }
        _ => {
            // SAFETY: transfer the original call to the native file methods.
            unsafe { ((*(*extension(file)).native).xWrite.unwrap())(file, source, count, offset) }
        }
    }
}

unsafe extern "C" fn sync(file: *mut ffi::sqlite3_file, flags: c_int) -> c_int {
    if ARMED.get() == Some(Fault::Sync) {
        ARMED.set(None);
        HIT.set(Some(Fault::Sync));
        return ffi::SQLITE_IOERR_FSYNC;
    }
    // SAFETY: transfer the original call to the native file methods.
    unsafe { ((*(*extension(file)).native).xSync.unwrap())(file, flags) }
}
