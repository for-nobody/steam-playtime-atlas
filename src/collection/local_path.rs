use std::ffi::{OsStr, OsString, c_void};
use std::fmt;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::{AsRawHandle, FromRawHandle, RawHandle};
use std::path::Path;
use std::ptr::null;

const FILE_READ_DATA: u32 = 0x0001;
const FILE_TRAVERSE: u32 = 0x0020;
const FILE_READ_ATTRIBUTES: u32 = 0x0080;
const SYNCHRONIZE: u32 = 0x0010_0000;
const SHARE_READ_WRITE_DELETE: u32 = 0x0007;
const SHARE_WITHOUT_DELETE: u32 = 0x0003;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum PathIssue {
    InvalidPath,
    NonLocalDrive,
    ReparsePoint,
    Missing,
    NotDirectory,
    NotFile,
    AccessDenied,
    SharingConflict,
    Io,
}

impl From<io::Error> for PathIssue {
    fn from(error: io::Error) -> Self {
        match (error.kind(), error.raw_os_error()) {
            (_, Some(32 | 33)) => Self::SharingConflict,
            (io::ErrorKind::NotFound, _) => Self::Missing,
            (io::ErrorKind::PermissionDenied, _) => Self::AccessDenied,
            (io::ErrorKind::NotADirectory, _) => Self::NotDirectory,
            _ => Self::Io,
        }
    }
}

fn separator(ch: &u16) -> bool {
    *ch == u16::from(b'\\') || *ch == u16::from(b'/')
}

fn safe_name(name: &[u16]) -> bool {
    if name.is_empty() || name.len() > 255 || matches!(name.last(), Some(32 | 46)) {
        return false;
    }
    if name
        .iter()
        .any(|&ch| ch < 32 || (*b"\\/:<>\"|?*").map(u16::from).contains(&ch))
    {
        return false;
    }
    let base = String::from_utf16_lossy(name.split(|&ch| ch == u16::from(b'.')).next().unwrap());
    let base = base.trim_end_matches(' ').to_ascii_uppercase();
    if matches!(
        base.as_str(),
        "AUX" | "CON" | "CONIN$" | "CONOUT$" | "NUL" | "PRN"
    ) {
        return false;
    }
    !matches!(
        base.strip_prefix("COM")
            .or_else(|| base.strip_prefix("LPT")),
        Some("0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
    )
}

fn drive_path(parts: &[u16]) -> Result<u16, PathIssue> {
    let [letter, 58, slash, rest @ ..] = parts else {
        return Err(PathIssue::InvalidPath);
    };
    if !u8::try_from(*letter).is_ok_and(|letter| letter.is_ascii_alphabetic())
        || !separator(slash)
        || parts.len() > 32_760
        || rest
            .split(separator)
            .filter(|part| !part.is_empty())
            .any(|part| !safe_name(part))
    {
        return Err(PathIssue::InvalidPath);
    }
    Ok(*letter)
}

fn local_drive_root(
    parts: &[u16],
    drive_type: impl FnOnce(&[u16; 4]) -> u32,
) -> Result<[u16; 4], PathIssue> {
    let root = [drive_path(parts)?, u16::from(b':'), u16::from(b'\\'), 0];
    if !matches!(drive_type(&root), 2 | 3 | 6) {
        return Err(PathIssue::NonLocalDrive);
    }
    Ok(root)
}

/// An opened ordinary directory on a local volume. Child lookup is relative to
/// this handle even if an untrusted directory name is renamed or replaced.
pub struct LocalDirectory(File);

impl fmt::Debug for LocalDirectory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("LocalDirectory")
    }
}

impl LocalDirectory {
    pub(crate) fn handle(&self) -> &File {
        &self.0
    }

    pub fn open(path: &Path) -> Result<Self, PathIssue> {
        Self::walk(path, SHARE_READ_WRITE_DELETE, |_| {})
    }

    /// Retain every parent without delete sharing while a path-based API uses it.
    pub(crate) fn pin(path: &Path) -> Result<(Self, Vec<Self>), PathIssue> {
        let mut ancestors = Vec::new();
        let directory = Self::walk(path, SHARE_WITHOUT_DELETE, |parent| ancestors.push(parent))?;
        Ok((directory, ancestors))
    }

    fn walk(path: &Path, sharing: u32, mut retain: impl FnMut(Self)) -> Result<Self, PathIssue> {
        let parts: Vec<u16> = path.as_os_str().encode_wide().collect();
        let drive = local_drive_root(&parts, |root| {
            // SAFETY: root is a valid NUL-terminated drive root.
            unsafe { GetDriveTypeW(root.as_ptr()) }
        })?;
        // Resolve the local mount once, then start traversal from that volume's handle.
        let mut volume = [0u16; 64];
        // SAFETY: drive is terminated and volume points to a writable buffer of the stated size.
        let ok = unsafe {
            GetVolumeNameForVolumeMountPointW(
                drive.as_ptr(),
                volume.as_mut_ptr(),
                volume.len() as u32,
            )
        };
        if ok == 0 {
            return Err(PathIssue::NonLocalDrive);
        }
        let end = volume
            .iter()
            .position(|&ch| ch == 0)
            .ok_or(PathIssue::NonLocalDrive)?;
        let file = OpenOptions::new()
            .access_mode(FILE_TRAVERSE | FILE_READ_ATTRIBUTES | SYNCHRONIZE)
            .share_mode(sharing)
            .custom_flags(0x0200_0000 | 0x0020_0000) // BACKUP_SEMANTICS | OPEN_REPARSE_POINT
            .open(OsString::from_wide(&volume[..end]))?;
        let mut directory = Self::from_file(file)?;
        for segment in parts[3..].split(separator).filter(|part| !part.is_empty()) {
            let child = Self::from_file(open_relative(
                &directory.0,
                segment,
                FILE_TRAVERSE,
                sharing,
                false,
            )?)?;
            retain(directory);
            directory = child;
        }
        Ok(directory)
    }

    fn from_file(file: File) -> Result<Self, PathIssue> {
        if !file.metadata()?.is_dir() {
            return Err(PathIssue::NotDirectory);
        }
        Ok(Self(file))
    }

    pub fn open_directory(&self, name: &OsStr) -> Result<Self, PathIssue> {
        let file = self.open_child(name, FILE_TRAVERSE)?;
        Self::from_file(file)
    }

    /// Opens a single ordinary child directory for asynchronous notifications.
    pub fn open_notify_directory(&self, name: &OsStr) -> Result<Self, PathIssue> {
        let wide: Vec<u16> = name.encode_wide().collect();
        if !safe_name(&wide) {
            return Err(PathIssue::InvalidPath);
        }
        Self::from_file(open_relative(
            &self.0,
            &wide,
            1,
            SHARE_READ_WRITE_DELETE,
            true,
        )?)
    }

    /// Opens an existing ordinary file for reading and permits concurrent writes and rotation.
    pub fn open_file(&self, name: &OsStr) -> Result<File, PathIssue> {
        self.ordinary_file(name, FILE_READ_DATA)
    }

    pub(crate) fn inspect_file(&self, name: &OsStr) -> Result<(), PathIssue> {
        self.ordinary_file(name, 0).map(drop)
    }

    pub(crate) fn pin_directory(&self, name: &OsStr) -> Result<Self, PathIssue> {
        const READ_CONTROL: u32 = 0x0002_0000;
        Self::from_file(self.open_child_with_sharing(
            name,
            FILE_TRAVERSE | READ_CONTROL,
            SHARE_WITHOUT_DELETE,
        )?)
    }

    pub(crate) fn checked_storage_file(&self, name: &OsStr, pin: bool) -> Result<File, PathIssue> {
        const READ_CONTROL: u32 = 0x0002_0000;
        let sharing = if pin {
            SHARE_WITHOUT_DELETE
        } else {
            SHARE_READ_WRITE_DELETE
        };
        let file = self.open_child_with_sharing(name, FILE_READ_DATA | READ_CONTROL, sharing)?;
        if !file.metadata()?.is_file() {
            return Err(PathIssue::NotFile);
        }
        Ok(file)
    }

    fn ordinary_file(&self, name: &OsStr, access: u32) -> Result<File, PathIssue> {
        let file = self.open_child(name, access)?;
        if !file.metadata()?.is_file() {
            return Err(PathIssue::NotFile);
        }
        Ok(file)
    }

    fn open_child(&self, name: &OsStr, access: u32) -> Result<File, PathIssue> {
        self.open_child_with_sharing(name, access, SHARE_READ_WRITE_DELETE)
    }

    fn open_child_with_sharing(
        &self,
        name: &OsStr,
        access: u32,
        sharing: u32,
    ) -> Result<File, PathIssue> {
        let name: Vec<u16> = name.encode_wide().collect();
        if !safe_name(&name) {
            return Err(PathIssue::InvalidPath);
        }
        open_relative(&self.0, &name, access, sharing, false)
    }
}

#[repr(C)]
struct UnicodeString {
    length: u16,
    max_length: u16,
    buffer: *const u16,
}

#[repr(C)]
struct ObjectAttributes {
    length: u32,
    root_directory: RawHandle,
    object_name: *const UnicodeString,
    attributes: u32,
    security_descriptor: *const c_void,
    security_quality_of_service: *const c_void,
}

#[repr(C)]
struct IoStatusBlock {
    status_or_pointer: usize,
    information: usize,
}

fn open_relative(
    parent: &File,
    name: &[u16],
    access: u32,
    sharing: u32,
    asynchronous: bool,
) -> Result<File, PathIssue> {
    let length = size_of_val(name) as u16;
    let name = UnicodeString {
        length,
        max_length: length,
        buffer: name.as_ptr(),
    };
    let attributes = ObjectAttributes {
        length: size_of::<ObjectAttributes>() as u32,
        root_directory: parent.as_raw_handle(),
        object_name: &name,
        attributes: 0x1040, // OBJ_DONT_REPARSE | OBJ_CASE_INSENSITIVE
        security_descriptor: null(),
        security_quality_of_service: null(),
    };
    let mut result: RawHandle = std::ptr::null_mut();
    let mut io_status = IoStatusBlock {
        status_or_pointer: 0,
        information: 0,
    };
    // SAFETY: The parent handle and the validated single component stay valid for
    // the synchronous call. All output pointers designate writable storage.
    let status = unsafe {
        NtCreateFile(
            &mut result,
            access | FILE_READ_ATTRIBUTES | SYNCHRONIZE,
            &attributes,
            &mut io_status,
            null(),
            0,
            sharing,
            1, // FILE_OPEN (never creates)
            if asynchronous {
                0x0020_0001
            } else {
                0x0020_0020
            },
            null(),
            0,
        )
    };
    if status == 0xC000_050B_u32 as i32 {
        return Err(PathIssue::ReparsePoint);
    }
    if status < 0 {
        // SAFETY: RtlNtStatusToDosError takes an NTSTATUS value by value.
        let error = unsafe { RtlNtStatusToDosError(status) };
        return Err(io::Error::from_raw_os_error(error as i32).into());
    }
    if result.is_null() {
        return Err(PathIssue::Io);
    }
    // SAFETY: the successful call returned an owned file handle.
    let file = unsafe { File::from_raw_handle(result) };
    if file.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(PathIssue::ReparsePoint);
    }
    Ok(file)
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetDriveTypeW(root: *const u16) -> u32;
    fn GetVolumeNameForVolumeMountPointW(root: *const u16, name: *mut u16, length: u32) -> i32;
}

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtCreateFile(
        file: *mut RawHandle,
        access: u32,
        attributes: *const ObjectAttributes,
        status: *mut IoStatusBlock,
        allocation: *const i64,
        file_attributes: u32,
        sharing: u32,
        disposition: u32,
        options: u32,
        ea: *const c_void,
        ea_length: u32,
    ) -> i32;
    fn RtlNtStatusToDosError(status: i32) -> u32;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unsafe_shapes_without_calling_drive_provider() {
        for input in [
            r"\\host\share\folder",
            r"\\?\C:\folder",
            r"\\.\PhysicalDrive0",
            r"\folder",
            r"C:folder",
            "folder",
            r"C:\folder\..\other",
            r"C:\folder\.\other",
            "C:\\fo\0lder",
            r"C:\name:stream",
            r"C:\trailing.",
            "C:\\trailing ",
            r"C:\AUX.txt",
            r"C:\LPT²",
        ] {
            let wide: Vec<_> = OsStr::new(input).encode_wide().collect();
            assert_eq!(
                local_drive_root(&wide, |_| panic!("unsafe path reached drive lookup")),
                Err(PathIssue::InvalidPath)
            );
        }
    }

    #[test]
    fn rejects_simulated_remote_and_unproven_drives() {
        let wide: Vec<_> = OsStr::new(r"D:/隔离 case/Steam Root")
            .encode_wide()
            .collect();
        let expected = [68, 58, 92, 0];
        for kind in [0, 1, 4, 5] {
            assert_eq!(
                local_drive_root(&wide, |root| {
                    assert_eq!(*root, expected);
                    kind
                }),
                Err(PathIssue::NonLocalDrive)
            );
        }
        assert_eq!(local_drive_root(&wide, |_| 3), Ok(expected));
    }
}
