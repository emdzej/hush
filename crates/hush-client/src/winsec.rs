//! Windows: who may open the control pipe, and who made it (M8, M24).
//!
//! The pipe is created with an owner-only DACL and this user as its owner, and clients refuse a pipe owned by anyone
//! else: a pipe of that name made first by another account would otherwise receive passwords and the recovery
//! phrase.

use std::ffi::c_void;
use std::io;
use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, HANDLE};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SE_KERNEL_OBJECT,
};
use windows_sys::Win32::Security::{
    EqualSid, GetTokenInformation, TokenUser, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES,
    TOKEN_QUERY, TOKEN_USER,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

const SDDL_REVISION_1: u32 = 1;

/// This process's user, as a TOKEN_USER buffer (the SID points into it).
struct TokenUserBuf(Vec<u8>);

impl TokenUserBuf {
    fn current() -> io::Result<Self> {
        unsafe {
            let mut token: HANDLE = std::ptr::null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                return Err(io::Error::last_os_error());
            }
            let mut needed = 0u32;
            GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut needed);
            let mut buf = vec![0u8; needed as usize];
            let ok = GetTokenInformation(token, TokenUser, buf.as_mut_ptr() as *mut c_void, needed, &mut needed);
            CloseHandle(token);
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Self(buf))
        }
    }

    fn sid(&self) -> PSID {
        unsafe { (*(self.0.as_ptr() as *const TOKEN_USER)).User.Sid }
    }
}

/// The current user's SID as a string ("S-1-5-21-...").
pub fn current_user_sid() -> io::Result<String> {
    let user = TokenUserBuf::current()?;
    unsafe {
        let mut s: *mut u16 = std::ptr::null_mut();
        if ConvertSidToStringSidW(user.sid(), &mut s) == 0 {
            return Err(io::Error::last_os_error());
        }
        let len = (0..).take_while(|&i| *s.add(i) != 0).count();
        let out = String::from_utf16_lossy(std::slice::from_raw_parts(s, len));
        LocalFree(s as *mut c_void);
        Ok(out)
    }
}

/// Security attributes for a pipe only this user can open: owner this user, a protected DACL granting this user (and
/// nobody else) full access. Keep it alive while the attributes are in use.
pub struct OwnerOnly {
    sd: PSECURITY_DESCRIPTOR,
    pub attrs: SECURITY_ATTRIBUTES,
}

impl OwnerOnly {
    pub fn new() -> io::Result<Self> {
        let sid = current_user_sid()?;
        let sddl: Vec<u16> = format!("O:{sid}D:P(A;;GA;;;{sid})").encode_utf16().chain(std::iter::once(0)).collect();
        let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        unsafe {
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), SDDL_REVISION_1, &mut sd, std::ptr::null_mut()) == 0 {
                return Err(io::Error::last_os_error());
            }
        }
        let attrs = SECURITY_ATTRIBUTES { nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd, bInheritHandle: 0 };
        Ok(Self { sd, attrs })
    }
}

impl Drop for OwnerOnly {
    fn drop(&mut self) {
        unsafe {
            LocalFree(self.sd as *mut c_void);
        }
    }
}

// The descriptor is only read after creation.
unsafe impl Send for OwnerOnly {}

/// Whether the kernel object behind `handle` (the pipe a client opened) is owned by this user.
pub fn owned_by_current_user(handle: HANDLE) -> io::Result<bool> {
    let user = TokenUserBuf::current()?;
    unsafe {
        let mut owner: PSID = std::ptr::null_mut();
        let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        let rc = GetSecurityInfo(
            handle,
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &mut owner,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut sd,
        );
        if rc != 0 {
            return Err(io::Error::from_raw_os_error(rc as i32));
        }
        let same = !owner.is_null() && EqualSid(owner, user.sid()) != 0;
        LocalFree(sd as *mut c_void);
        Ok(same)
    }
}

/// Write `data` to a new file (replacing any old one) that only this user can open: the recovery phrase and backups
/// (L16). The file is created with the owner-only descriptor, so it is never readable by others, even briefly.
pub fn write_private(path: &std::path::Path, data: &[u8]) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{CreateFileW, WriteFile, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL};
    const GENERIC_WRITE: u32 = 0x4000_0000;
    let sec = OwnerOnly::new()?;
    // CREATE_ALWAYS keeps an existing file's descriptor: remove it first so the new one applies.
    let _ = std::fs::remove_file(path);
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    unsafe {
        let h = CreateFileW(wide.as_ptr(), GENERIC_WRITE, 0, &sec.attrs, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, std::ptr::null_mut());
        if h.is_null() || h as isize == -1 {
            return Err(io::Error::last_os_error());
        }
        let mut done = 0usize;
        while done < data.len() {
            let chunk = (data.len() - done).min(1 << 30) as u32;
            let mut n = 0u32;
            if WriteFile(h, data.as_ptr().add(done), chunk, &mut n, std::ptr::null_mut()) == 0 {
                let e = io::Error::last_os_error();
                CloseHandle(h);
                return Err(e);
            }
            done += n as usize;
        }
        CloseHandle(h);
    }
    Ok(())
}
