//! Puts a new file in the place of an old one without losing what another program saves there at
//! the same moment, also when it saves by renaming its own new file over the old one.

use std::fs;
use std::io;
use std::path::Path;

use tempfile::TempPath;

use crate::look;

/// Puts `tmp`, which holds `data`, in the place of `abs`. If that no longer holds `old` it stays, and
/// what comes back is more for the person to know, mostly nothing. The name always holds a whole file.
///
/// Windows can't trade two files, and its ReplaceFile leaves the name empty for a moment. But to put
/// a file into a folder by its full path, as programs do, Windows opens the folder for writing. While
/// we hold the folder without sharing that, theirs fails and they know it; ours only gives a new name
/// within the folder, which doesn't open it.
#[cfg(windows)]
pub(crate) fn swap(tmp: &mut TempPath, abs: &Path, old: Option<&[u8]>, _data: &[u8], last: bool) -> io::Result<Option<String>> {
    // Ready beforehand, so the folder is held for as short as can be: other files in it can't be put in place either.
    // The last try goes without: a program may keep the folder open for writing all the time.
    let ready = if old.is_some() && !last { Some(windows::open(tmp, 0x0011_0000)?) } else { None }; // DELETE | SYNCHRONIZE
    let mut folder = None;
    // Opening it fails while another program has it open for writing, and none can start until it
    // is replaced: nothing is written between the look at it and the rename.
    let done = {
        let held = match look(abs, old, 1 | 4) { // FILE_SHARE_READ | FILE_SHARE_DELETE
            Err(e) if old.is_none() && e.kind() == io::ErrorKind::NotFound => None,
            Ok(None) => return Ok(Some(String::new())),
            held => held?,
        };
        #[cfg(test)]
        meanwhile();
        let mut _again = None;
        if let (Some(held), Some(_)) = (&held, &ready) {
            folder = match windows::hold(abs.parent().unwrap_or(abs)) {
                Err(e) if e.raw_os_error() == Some(32) => return Err(e), // someone is putting a file here right now
                folder => folder.ok(), // some disks can't; there it can still happen
            };
            // The one we looked at may have been replaced until now.
            if folder.is_some() && !windows::is_at(held, abs)? {
                _again = look(abs, old, 1 | 4)?;
                if _again.is_none() {
                    return Ok(Some(String::new()));
                }
            }
            #[cfg(test)]
            meanwhile();
        }
        let done = windows::put(tmp, abs, folder.as_ref().and(ready.as_ref()));
        if done.is_ok() {
            drop(folder); // before the old file is closed, which takes longer
            return Ok(None);
        }
        done
    };
    // Some disks (exFAT, network folders) never replace an open file, not even one only we have
    // open. There, a program that writes right after this second look can still be missed.
    match look(abs, old, 0) {
        Ok(Some(alone)) => {
            drop(alone);
            if windows::put(tmp, abs, folder.as_ref().and(ready.as_ref())).is_err() {
                drop(folder); // it may be this that the disk doesn't take
                match look(abs, old, 0)? { // someone may have it open again, or have written to it
                    Some(alone) => drop(alone),
                    None => return Ok(Some(String::new())),
                }
                fs::rename(&*tmp, abs)?;
            }
            Ok(None)
        }
        Ok(None) => Ok(Some(String::new())),
        Err(_) => done.map(|()| None),
    }
}

/// Moves the file or folder `a` to `b`. Another program may have made a file `b` since it was
/// looked for: that one stays, and this fails.
pub(crate) fn rename_new(a: &Path, b: &Path) -> io::Result<()> {
    // Only letter case changes: `b` is `a` itself. And a folder is never put in the place of a file or a full folder.
    if a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase() || a.is_dir() {
        return fs::rename(a, b);
    }
    #[cfg(windows)]
    return windows::rename_new(a, b);
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        use rustix::fs::{CWD, RenameFlags, renameat_with};
        match renameat_with(CWD, a, CWD, b, RenameFlags::NOREPLACE).map_err(io::Error::from) {
            Err(e) if !matches!(e.kind(), io::ErrorKind::AlreadyExists | io::ErrorKind::NotFound) => {} // some disks can't; the plain way tells what is wrong
            done => return done,
        }
    }
    #[cfg(not(windows))]
    {
        if b.symlink_metadata().is_ok() {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        fs::rename(a, b)
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::mem::{offset_of, size_of};
    use std::os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Wdk::Storage::FileSystem::{FILE_RENAME_INFORMATION, FileRenameInformation, FileRenameInformationEx, NtSetInformationFile};
    use windows_sys::Win32::Foundation::RtlNtStatusToDosError;
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;

    /// While this is open nobody can put a file into the folder by renaming; making, reading and writing files goes on.
    pub fn hold(dir: &Path) -> io::Result<fs::File> {
        // FILE_SHARE_READ | FILE_SHARE_DELETE, FILE_FLAG_BACKUP_SEMANTICS (opens folders)
        fs::File::options().read(true).share_mode(1 | 4).custom_flags(0x0200_0000).open(dir)
    }

    /// False also where the disk can't tell.
    pub fn is_at(file: &fs::File, path: &Path) -> io::Result<bool> {
        let there = same_file::Handle::from_file(open(path, 0x80)?); // FILE_READ_ATTRIBUTES: nothing scans it for viruses first
        Ok(there.ok().zip(same_file::Handle::from_file(file.try_clone()?).ok()).is_some_and(|(a, b)| a == b))
    }

    pub fn rename_new(a: &Path, b: &Path) -> io::Result<()> {
        let wide = |p: &Path| -> io::Result<Vec<u16>> {
            let mut full = std::path::absolute(p)?;
            // Windows takes long paths only as `canonicalize` gives them. Others stay as they are:
            // that form allows names Windows can't open again, such as con.md.
            if full.as_os_str().len() >= 248 {
                full = fs::canonicalize(p.parent().unwrap_or(p))?.join(p.file_name().unwrap_or_default());
            }
            Ok(full.as_os_str().encode_wide().chain([0]).collect())
        };
        let (a, b) = (wide(a)?, wide(b)?);
        // SAFETY: both end in a zero and live until the call returns.
        if unsafe { MoveFileExW(a.as_ptr(), b.as_ptr(), 0) } == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
    }

    pub fn open(path: &Path, access: u32) -> io::Result<fs::File> {
        fs::File::options().access_mode(access).share_mode(7).open(path)
    }

    /// Renames `tmp` over `abs`; with `ready`, that file open, without opening the folder. Only the
    /// system's own call takes a bare name; the usual ones turn it into a full path.
    pub fn put(tmp: &Path, abs: &Path, ready: Option<&fs::File>) -> io::Result<()> {
        let Some(file) = ready else { return fs::rename(tmp, abs) };
        let name: Vec<u16> = abs.file_name().unwrap_or_default().encode_wide().collect();
        let len = (offset_of!(FILE_RENAME_INFORMATION, FileName) + name.len() * 2).max(size_of::<FILE_RENAME_INFORMATION>());
        let mut room = vec![0u64; len.div_ceil(8)]; // aligned like the struct
        let info = room.as_mut_ptr().cast::<FILE_RENAME_INFORMATION>();
        let mut error = 0;
        // As fs::rename does it: also over a file that is open, or where a disk doesn't know that, the plain way.
        for (class, flags) in [(FileRenameInformationEx, 1 | 2), (FileRenameInformation, 1)] { // REPLACE_IF_EXISTS | POSIX_SEMANTICS
            // SAFETY: `room` is zeroed, aligned and long enough for the struct with the whole name after it.
            error = unsafe {
                (*info).Anonymous.Flags = flags;
                (*info).FileNameLength = name.len() as u32 * 2;
                std::ptr::copy_nonoverlapping(name.as_ptr(), (&raw mut (*info).FileName).cast(), name.len());
                match NtSetInformationFile(file.as_raw_handle(), &mut Default::default(), info.cast(), len as u32, class) {
                    0.. => return Ok(()),
                    status => RtlNtStatusToDosError(status),
                }
            };
        }
        Err(io::Error::from_raw_os_error(error as i32))
    }
}

/// Puts `tmp`, which holds `data`, in the place of `abs`. If that no longer holds `old` it stays, and
/// what comes back is more for the person to know, mostly nothing. The name always holds a whole file.
///
/// The two files trade places in one step, so what we replaced can be looked at and put back.
#[cfg(not(windows))]
pub(crate) fn swap(tmp: &mut TempPath, abs: &Path, old: Option<&[u8]>, data: &[u8], _last: bool) -> io::Result<Option<String>> {
    let Some(old) = old else { return fs::rename(&*tmp, abs).map(|()| None) };
    if look(abs, Some(old), 0)?.is_none() {
        return Ok(Some(String::new()));
    }
    #[cfg(test)]
    meanwhile();
    // From here on `tmp` may be the only place with another program's text: stopped anywhere, it stays.
    tmp.disable_cleanup(true);
    if let Err(e) = trade(tmp, abs) {
        tmp.disable_cleanup(false);
        // Some disks (network folders) can't trade. There, a file put here right now is still lost.
        return if e.kind() == io::ErrorKind::NotFound { Err(e) } else { fs::rename(&*tmp, abs).map(|()| None) };
    }
    let holds = |tmp: &TempPath, what: &[&[u8]]| fs::read(tmp).is_ok_and(|now| what.contains(&&now[..]));
    if holds(tmp, &[old, data]) {
        tmp.disable_cleanup(false);
        return Ok(None);
    }
    // Put theirs back. If ours doesn't come out, there was yet another save: that is the newest, so it goes back in.
    for _ in 0..2 {
        #[cfg(test)]
        meanwhile();
        if trade(tmp, abs).is_err() {
            break;
        }
        if holds(tmp, &[data]) {
            tmp.disable_cleanup(false);
            return Ok(Some(String::new()));
        }
    }
    Ok(Some(format!(". Another text saved at that moment is in {:?}", keep(tmp, abs))))
}

/// Gives `tmp` a name of its own beside `abs`, for the person to find, and says which.
#[cfg(not(windows))]
fn keep(tmp: &Path, abs: &Path) -> String {
    let name = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let file = name(abs);
    let (stem, ext) = crate::split_ext(&file);
    for n in 1..100 {
        let to = abs.with_file_name(format!("{stem} (saved at the same time{}){ext}", if n > 1 { format!(" {n}") } else { String::new() }));
        // A second name first: that never replaces a file.
        match fs::hard_link(tmp, &to) {
            Ok(()) => {
                let _ = fs::remove_file(tmp);
                return name(&to);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(_) => break,
        }
    }
    name(tmp)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn trade(a: &Path, b: &Path) -> io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    Ok(renameat_with(CWD, a, CWD, b, RenameFlags::EXCHANGE)?)
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn trade(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(test)]
thread_local! {
    /// What other programs do at the worst moments of the next save in this test, in order.
    pub(crate) static MEANWHILE: std::cell::RefCell<Vec<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(vec![]) };
}

#[cfg(test)]
fn meanwhile() {
    let next = MEANWHILE.with_borrow_mut(|m| (!m.is_empty()).then(|| m.remove(0)));
    if let Some(act) = next {
        act();
    }
}
