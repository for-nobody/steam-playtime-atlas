use crate::collection::dual_logs::identify;
use std::ffi::{OsStr, c_void};
use std::fmt::Write as _;
use std::fs::File;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
use std::path::Path;
use std::ptr::{NonNull, null_mut};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AccessIssue {
    User,
    DirectoryCreation,
    Permissions,
    UnsafeFile,
    Lock,
    Busy,
}

pub(crate) struct LocalAllocation(NonNull<c_void>);

impl LocalAllocation {
    fn new(pointer: *mut c_void) -> Result<Self, AccessIssue> {
        NonNull::new(pointer)
            .map(Self)
            .ok_or(AccessIssue::Permissions)
    }
}

impl Drop for LocalAllocation {
    fn drop(&mut self) {
        // SAFETY: these functions return allocations owned by LocalFree.
        unsafe {
            LocalFree(self.0.as_ptr());
        }
    }
}

pub(super) struct CurrentUser {
    sid: String,
    directory: LocalAllocation,
}

impl CurrentUser {
    pub(super) fn load() -> Result<Self, AccessIssue> {
        let sid = current_sid()?;
        let directory = descriptor(&format!("O:{sid}D:P(A;OICI;FA;;;{sid})"))?;
        Ok(Self { sid, directory })
    }

    pub(super) fn create_directory(&self, path: &Path) -> Result<(), AccessIssue> {
        let path = wide(path.as_os_str());
        // SAFETY: the path and the non-inheritable security attributes are valid
        // for the call. The protected DACL is applied as the directory is created.
        let result = unsafe { CreateDirectoryW(path.as_ptr(), &attributes(&self.directory)) };
        if result != 0 {
            return Ok(());
        }
        // If another party installed a directory, return to the caller's full
        // inspection before using it. This call never updates an existing ACL.
        if std::io::Error::last_os_error().raw_os_error() == Some(183) {
            return Ok(());
        }
        Err(AccessIssue::DirectoryCreation)
    }

    pub(super) fn verify(&self, file: &File, directory: bool) -> Result<(), AccessIssue> {
        let mut owner = null_mut();
        let mut acl = null_mut();
        let mut returned = null_mut();
        let mut expected_owner = null_mut();
        let status = unsafe {
            GetSecurityInfo(
                file.as_raw_handle(),
                1,
                1 | 4,
                &mut owner,
                null_mut(),
                &mut acl,
                null_mut(),
                &mut returned,
            )
        };
        if status != 0 {
            return Err(AccessIssue::Permissions);
        }
        let returned = LocalAllocation::new(returned)?;
        let mut control = 0u16;
        let mut revision = 0;
        let mut owner_defaulted = 0;
        let mut ace = null_mut();
        // SAFETY: GetSecurityInfo produced a live descriptor. Its owner and
        // ACL pointers remain valid until the descriptor is freed.
        let matches = unsafe {
            GetSecurityDescriptorOwner(
                self.directory.0.as_ptr(),
                &mut expected_owner,
                &mut owner_defaulted,
            ) != 0
                && !owner.is_null()
                && !expected_owner.is_null()
                && EqualSid(owner, expected_owner) != 0
                && GetSecurityDescriptorControl(returned.0.as_ptr(), &mut control, &mut revision)
                    != 0
                && (!directory || control & 0x1000 != 0)
                && !acl.is_null()
                && (*acl).ace_count == 1
                && GetAce(acl, 0, &mut ace) != 0
                && !ace.is_null()
        };
        if !matches {
            return Err(AccessIssue::Permissions);
        }
        // SAFETY: GetAce returns at least a header. Access the mask and SID
        // only after checking type and length against the known-good SID size.
        let allowed = unsafe {
            let header = &*ace.cast::<AceHeader>();
            let required = 8 + GetLengthSid(expected_owner);
            let flags_match = if directory {
                header.flags == 3
            } else {
                header.flags & !0x10 == 0
            };
            header.kind == 0
                && u32::from(header.size) == required
                && flags_match
                && *ace.cast::<u32>().add(1) == 0x001f_01ff
                && EqualSid(ace.cast::<u8>().add(8).cast(), expected_owner) != 0
        };
        if allowed {
            Ok(())
        } else {
            Err(AccessIssue::Permissions)
        }
    }

    pub(super) fn lock(&self, parent: &File) -> Result<InitializationLock, AccessIssue> {
        let (volume, id) = identify(parent).ok_or(AccessIssue::Lock)?.parts();
        let mut name = format!(r"Global\SteamPlaytimeAtlas-Init-{volume:016x}-");
        for byte in id {
            write!(name, "{byte:02x}").expect("writing to String cannot fail");
        }
        let name = wide(OsStr::new(&name));
        let security = descriptor(&format!("O:{}D:P(A;;0x00100001;;;{})", self.sid, self.sid))?;
        // SAFETY: the security descriptor and UTF-16 name are live and the
        // kernel returns an owning handle. Global mutexes span logon sessions.
        let handle =
            unsafe { CreateMutexExW(&attributes(&security), name.as_ptr(), 0, 0x0010_0001) };
        if handle.is_null() {
            return Err(AccessIssue::Lock);
        }
        // SAFETY: CreateMutexExW returned an owned non-null HANDLE.
        let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
        match unsafe { WaitForSingleObject(handle.as_raw_handle(), 5_000) } {
            0 | 0x80 => Ok(InitializationLock(handle)),
            0x102 => Err(AccessIssue::Busy),
            _ => Err(AccessIssue::Lock),
        }
    }
}

pub(super) struct InitializationLock(OwnedHandle);

impl Drop for InitializationLock {
    fn drop(&mut self) {
        // SAFETY: this guard is acquired and released synchronously on the same thread.
        unsafe {
            ReleaseMutex(self.0.as_raw_handle());
        }
    }
}

pub(super) fn require_single_link(file: &File) -> Result<(), AccessIssue> {
    let mut info = FileStandardInfo {
        allocation: 0,
        length: 0,
        links: 0,
        pending: 0,
        directory: 0,
    };
    // SAFETY: FileStandardInfo is the fixed layout for class 1 and the handle is live.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            1,
            (&mut info as *mut FileStandardInfo).cast(),
            size_of::<FileStandardInfo>() as u32,
        )
    };
    if ok == 0 || info.links != 1 || info.pending != 0 || info.directory != 0 {
        return Err(AccessIssue::UnsafeFile);
    }
    Ok(())
}

pub(crate) fn current_sid() -> Result<String, AccessIssue> {
    process_sid(unsafe { GetCurrentProcess() })
}

pub(crate) fn process_sid(process: RawHandle) -> Result<String, AccessIssue> {
    let mut token = null_mut();
    // SAFETY: GetCurrentProcess supplies a pseudo-handle, and OpenProcessToken
    // writes an owned token with query access only.
    if unsafe { OpenProcessToken(process, 8, &mut token) } == 0 || token.is_null() {
        return Err(AccessIssue::User);
    }
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    let mut length = 0;
    // The documented SID maximum is 68 bytes, plus the aligned TOKEN_USER header.
    let mut data = [0usize; 32];
    let mut sid = null_mut();
    let ok = unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            1,
            data.as_mut_ptr().cast(),
            size_of_val(&data) as u32,
            &mut length,
        ) != 0
            && data[0] != 0
            && ConvertSidToStringSidW(data[0] as *mut c_void, &mut sid) != 0
    };
    if !ok {
        return Err(AccessIssue::User);
    }
    let sid = LocalAllocation::new(sid.cast())?;
    let start = sid.0.as_ptr().cast::<u16>();
    // SAFETY: the conversion returned a NUL-terminated UTF-16 SID string.
    let length = (0..184)
        .find(|&index| unsafe { *start.add(index) == 0 })
        .ok_or(AccessIssue::User)?;
    String::from_utf16(unsafe { std::slice::from_raw_parts(start, length) })
        .map_err(|_| AccessIssue::User)
}

fn wide(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain([0]).collect()
}

pub(crate) fn descriptor(sddl: &str) -> Result<LocalAllocation, AccessIssue> {
    let sddl = wide(OsStr::new(sddl));
    let mut output = null_mut();
    // SAFETY: the source is NUL-terminated and the output pointer is writable.
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            1,
            &mut output,
            null_mut(),
        )
    } == 0
    {
        return Err(AccessIssue::Permissions);
    }
    LocalAllocation::new(output)
}

pub(crate) fn attributes(descriptor: &LocalAllocation) -> SecurityAttributes {
    SecurityAttributes {
        length: size_of::<SecurityAttributes>() as u32,
        security_descriptor: descriptor.0.as_ptr(),
        inherit_handle: 0,
    }
}

#[repr(C)]
pub(crate) struct SecurityAttributes {
    length: u32,
    security_descriptor: *mut c_void,
    inherit_handle: i32,
}

#[repr(C)]
struct Acl {
    revision: u8,
    reserved: u8,
    size: u16,
    ace_count: u16,
    padding: u16,
}

#[repr(C)]
struct AceHeader {
    kind: u8,
    flags: u8,
    size: u16,
}

#[repr(C)]
struct FileStandardInfo {
    allocation: i64,
    length: i64,
    links: u32,
    pending: u8,
    directory: u8,
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn OpenProcessToken(process: RawHandle, access: u32, token: *mut RawHandle) -> i32;
    fn GetTokenInformation(
        token: RawHandle,
        class: u32,
        buffer: *mut c_void,
        size: u32,
        len: *mut u32,
    ) -> i32;
    fn ConvertSidToStringSidW(sid: *const c_void, text: *mut *mut u16) -> i32;
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
        text: *const u16,
        revision: u32,
        descriptor: *mut *mut c_void,
        bytes: *mut u32,
    ) -> i32;
    fn GetSecurityInfo(
        handle: RawHandle,
        object_type: u32,
        info: u32,
        owner: *mut *mut c_void,
        group: *mut *mut c_void,
        dacl: *mut *mut Acl,
        sacl: *mut *mut Acl,
        descriptor: *mut *mut c_void,
    ) -> u32;
    fn GetSecurityDescriptorOwner(
        descriptor: *const c_void,
        owner: *mut *mut c_void,
        defaulted: *mut i32,
    ) -> i32;
    fn GetSecurityDescriptorControl(
        descriptor: *const c_void,
        control: *mut u16,
        revision: *mut u32,
    ) -> i32;
    fn EqualSid(left: *const c_void, right: *const c_void) -> i32;
    fn GetLengthSid(sid: *const c_void) -> u32;
    fn GetAce(acl: *const Acl, index: u32, ace: *mut *mut c_void) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> RawHandle;
    fn LocalFree(memory: *mut c_void) -> *mut c_void;
    fn CreateDirectoryW(path: *const u16, security: *const SecurityAttributes) -> i32;
    fn CreateMutexExW(
        security: *const SecurityAttributes,
        name: *const u16,
        flags: u32,
        access: u32,
    ) -> RawHandle;
    fn WaitForSingleObject(handle: RawHandle, milliseconds: u32) -> u32;
    fn ReleaseMutex(handle: RawHandle) -> i32;
    fn GetFileInformationByHandleEx(
        handle: RawHandle,
        class: u32,
        info: *mut c_void,
        size: u32,
    ) -> i32;
}
