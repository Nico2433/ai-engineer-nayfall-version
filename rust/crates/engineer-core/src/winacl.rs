//! Windows file security: owner-only DACLs on folders and files, read back and verified. Used through `fsx`.
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::CreateDirectoryW;
use windows::core::PCWSTR;

/// The current user's SID: the TOKEN_USER buffer (the SID points into it) and the SID as a string.
fn current_user() -> Result<(Vec<u8>, String), String> {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    use windows::core::PWSTR;
    // SAFETY: the token handle is opened for query and closed; the buffer is sized by the first call and only read after
    // the second succeeds; the string from ConvertSidToStringSidW is copied and freed.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)
            .map_err(|e| e.to_string())?;
        let mut len = 0u32;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut len);
        let mut buf = vec![0u8; len as usize];
        let got = GetTokenInformation(
            token,
            TokenUser,
            Some(buf.as_mut_ptr() as *mut std::ffi::c_void),
            len,
            &mut len,
        );
        let _ = CloseHandle(token);
        got.map_err(|e| e.to_string())?;
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut text).map_err(|e| e.to_string())?;
        let s = text.to_string().map_err(|e| e.to_string());
        let _ = LocalFree(Some(HLOCAL(text.0 as *mut std::ffi::c_void)));
        Ok((buf, s?))
    }
}

const SID_ADMINS: &str = "S-1-5-32-544";

/// Whether this process runs with an elevated (administrator) token. Such a token makes new files and folders owned by
/// BUILTIN\Administrators instead of the user.
fn elevated() -> bool {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Security::{
        GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
    };
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    // SAFETY: the token is opened for query and closed; TOKEN_ELEVATION is a plain u32 struct filled by the call.
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut e = TOKEN_ELEVATION::default();
        let mut len = 0u32;
        let got = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut e as *mut _ as *mut std::ffi::c_void),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        );
        let _ = CloseHandle(token);
        got.is_ok() && e.TokenIsElevated != 0
    }
}

/// Who may own a private folder: the current user, or BUILTIN\Administrators when this process is elevated (an elevated
/// admin token makes it the default owner of what it creates). The DACL is still checked to name only the user.
pub fn owner_acceptable(owner: &str, user: &str, elevated: bool) -> bool {
    owner == user || (elevated && owner == SID_ADMINS)
}

/// "D:P(A;OICI;FA;;;<user SID>)": a protected DACL (inheritance off) with one entry: allow the current user full access,
/// to the folder and (inherited) to what is in it.
fn user_sddl() -> std::io::Result<String> {
    let (_, sid) = current_user().map_err(std::io::Error::other)?;
    Ok(format!("D:P(A;OICI;FA;;;{sid})"))
}

/// Lends the owner-only security descriptor (`user_sddl`) to `use_it`, then frees it.
fn with_user_descriptor<T>(
    use_it: impl FnOnce(PSECURITY_DESCRIPTOR) -> std::io::Result<T>,
) -> std::io::Result<T> {
    let sddl: Vec<u16> = user_sddl()?.encode_utf16().chain([0]).collect();
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: the SDDL is NUL-terminated; the descriptor the call allocates is freed once, after its last use.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR(sddl.as_ptr()),
            SDDL_REVISION_1,
            &mut descriptor,
            None,
        )
        .map_err(|e| std::io::Error::other(e.to_string()))?;
        let result = use_it(descriptor);
        let _ = LocalFree(Some(HLOCAL(descriptor.0)));
        result
    }
}

/// Re-applies the protected owner-only ACL to an existing folder.
pub fn apply_private_acl(path: &Path) -> std::io::Result<()> {
    use windows::Win32::Security::Authorization::{SE_FILE_OBJECT, SetNamedSecurityInfoW};
    use windows::Win32::Security::{
        ACL, DACL_SECURITY_INFORMATION, GetSecurityDescriptorDacl,
        PROTECTED_DACL_SECURITY_INFORMATION,
    };
    let io = |e: windows::core::Error| std::io::Error::other(e.to_string());
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: the descriptor is valid while with_user_descriptor lends it; the path is NUL-terminated.
    with_user_descriptor(|descriptor| unsafe {
        let (mut present, mut defaulted) = (windows::core::BOOL(0), windows::core::BOOL(0));
        let mut acl: *mut ACL = std::ptr::null_mut();
        let got = GetSecurityDescriptorDacl(descriptor, &mut present, &mut acl, &mut defaulted);
        match got {
            Ok(()) if present.as_bool() && !acl.is_null() => {
                let r = SetNamedSecurityInfoW(
                    PCWSTR(wide.as_ptr()),
                    SE_FILE_OBJECT,
                    DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                    None,
                    None,
                    Some(acl),
                    None,
                );
                if r.is_ok() {
                    Ok(())
                } else {
                    Err(std::io::Error::other(format!(
                        "SetNamedSecurityInfo failed ({})",
                        r.0
                    )))
                }
            }
            Ok(()) => Err(std::io::Error::other("the owner-only ACL has no DACL")),
            Err(e) => Err(io(e)),
        }
    })
}

/// The same ACL on this one object, handed down to nothing: `SetFileSecurityW` ("security applied to a directory is not
/// inherited by its children"). Not for a link.
pub fn set_private_acl_alone(path: &Path) -> std::io::Result<()> {
    use windows::Win32::Security::{
        DACL_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION, SetFileSecurityW,
    };
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: the descriptor is valid while with_user_descriptor lends it; the path is NUL-terminated.
    with_user_descriptor(|descriptor| unsafe {
        let what = DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION;
        if SetFileSecurityW(PCWSTR(wide.as_ptr()), what, descriptor).as_bool() {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error())
        }
    })
}

/// Reads the folder's security back and requires: the owner is the current user, the DACL is protected (no inheritance), and
/// it has exactly one entry: an *allow* for the current user's SID with full control. Nothing else.
pub fn verify_owner_only(path: &Path) -> Result<(), String> {
    use windows::Win32::Security::{
        ACCESS_ALLOWED_ACE, EqualSid, GetAce, GetSecurityDescriptorControl, PSID, SE_DACL_PROTECTED,
    };
    use windows::Win32::Storage::FileSystem::FILE_ALL_ACCESS;
    let (user_buf, user_text) = current_user()?;
    // SAFETY: user_buf holds a TOKEN_USER filled by GetTokenInformation and outlives every use of its SID.
    let user_sid = unsafe {
        (*(user_buf.as_ptr() as *const windows::Win32::Security::TOKEN_USER))
            .User
            .Sid
    };
    // SAFETY: with_security hands over a descriptor, owner and ACL that stay valid while this reads them.
    with_security(path, |descriptor, owner, acl| unsafe {
        if EqualSid(owner, user_sid).is_err()
            && !owner_acceptable(&sid_to_string(owner)?, &user_text, elevated())
        {
            return Err("its owner isn't the current user".into());
        }
        let mut control = 0u16;
        let mut revision = 0u32;
        let protected = GetSecurityDescriptorControl(descriptor, &mut control, &mut revision)
            .is_ok()
            && (control & SE_DACL_PROTECTED.0) != 0;
        if !protected {
            return Err("its ACL isn't protected from inheritance".into());
        }
        if ace_count(acl)? != 1 {
            return Err("its ACL doesn't have exactly one entry".into());
        }
        let mut ace: *mut std::ffi::c_void = std::ptr::null_mut();
        GetAce(acl, 0, &mut ace).map_err(|_| "its entry can't be read".to_string())?;
        let ace = ace as *const ACCESS_ALLOWED_ACE;
        // ACCESS_ALLOWED_ACE_TYPE is 0: an allow entry (not a deny, not an audit).
        if (*ace).Header.AceType != 0 {
            return Err("its entry isn't an allow entry".into());
        }
        if (*ace).Mask != FILE_ALL_ACCESS.0 {
            return Err("its entry isn't full control".into());
        }
        let ace_sid = PSID(std::ptr::addr_of!((*ace).SidStart) as *mut std::ffi::c_void);
        if EqualSid(ace_sid, user_sid).is_err() {
            return Err("its entry isn't for the current user".into());
        }
        Ok(())
    })
}

/// Reads `path`'s owner and DACL, gives them to `read` and then frees the descriptor they point into. No DACL at all
/// (everyone has full access) is an error.
fn with_security<T>(
    path: &Path,
    read: impl FnOnce(
        PSECURITY_DESCRIPTOR,
        windows::Win32::Security::PSID,
        *const windows::Win32::Security::ACL,
    ) -> Result<T, String>,
) -> Result<T, String> {
    use windows::Win32::Security::Authorization::{GetNamedSecurityInfoW, SE_FILE_OBJECT};
    use windows::Win32::Security::{
        ACL, DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION, PSID,
    };
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: the out-pointers are valid for the calls; what GetNamedSecurityInfoW returns points into `descriptor`, which is
    // freed once, after the last read.
    unsafe {
        let mut owner = PSID::default();
        let mut acl: *mut ACL = std::ptr::null_mut();
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        let r = GetNamedSecurityInfoW(
            PCWSTR(wide.as_ptr()),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            Some(&mut owner),
            None,
            Some(&mut acl),
            None,
            &mut descriptor,
        );
        if r.is_err() || owner.0.is_null() {
            return Err("its owner and ACL can't be read".into());
        }
        let result = if acl.is_null() {
            Err("it has no ACL at all (everyone has full access)".into())
        } else {
            read(descriptor, owner, acl)
        };
        let _ = LocalFree(Some(HLOCAL(descriptor.0)));
        result
    }
}

/// How many entries `acl` has.
///
/// # Safety
/// `acl` points at a valid ACL.
unsafe fn ace_count(acl: *const windows::Win32::Security::ACL) -> Result<u32, String> {
    use windows::Win32::Security::{ACL_SIZE_INFORMATION, AclSizeInformation, GetAclInformation};
    let mut info = ACL_SIZE_INFORMATION::default();
    // SAFETY: `info` is the size asked for and is written before it is read.
    unsafe {
        GetAclInformation(
            acl,
            &mut info as *mut _ as *mut std::ffi::c_void,
            std::mem::size_of::<ACL_SIZE_INFORMATION>() as u32,
            AclSizeInformation,
        )
    }
    .map_err(|_| "its ACL can't be measured".to_string())?;
    Ok(info.AceCount)
}

/// A folder's owner and DACL as plain data: (owner SID string, current user's SID string, entries as
/// (type, flags, mask, SID string)). Entry types other than allow (0) and deny (1) come with an empty SID and mask 0.
pub type Snapshot = (String, String, Vec<(u8, u8, u32, String)>);

fn sid_to_string(sid: windows::Win32::Security::PSID) -> Result<String, String> {
    use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows::core::PWSTR;
    // SAFETY: `sid` points at a valid SID for the call; the returned string is copied and freed.
    unsafe {
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(sid, &mut text).map_err(|e| e.to_string())?;
        let s = text.to_string().map_err(|e| e.to_string());
        let _ = LocalFree(Some(HLOCAL(text.0 as *mut std::ffi::c_void)));
        s
    }
}

/// What is on `path`'s security descriptor, for the updater's judgement of who can change a folder (a NULL DACL, which
/// gives everyone everything, is an error here, not an empty list).
pub fn snapshot(path: &Path) -> Result<Snapshot, String> {
    use windows::Win32::Security::{ACCESS_ALLOWED_ACE, ACE_HEADER, GetAce, PSID};
    let (_, user) = current_user()?;
    // SAFETY: with_security hands over a descriptor, owner and ACL that stay valid while this reads them.
    with_security(path, |_, owner, acl| unsafe {
        let owner_text = sid_to_string(owner)?;
        let mut aces = Vec::new();
        for i in 0..ace_count(acl)? {
            let mut ace: *mut std::ffi::c_void = std::ptr::null_mut();
            GetAce(acl, i, &mut ace)
                .map_err(|_| "an entry of its ACL can't be read".to_string())?;
            let header = &*(ace as *const ACE_HEADER);
            if header.AceType > 1 {
                aces.push((header.AceType, header.AceFlags, 0, String::new()));
                continue;
            }
            let a = ace as *const ACCESS_ALLOWED_ACE;
            let sid = sid_to_string(PSID(
                std::ptr::addr_of!((*a).SidStart) as *mut std::ffi::c_void
            ))?;
            aces.push((header.AceType, header.AceFlags, (*a).Mask, sid));
        }
        Ok((owner_text, user.clone(), aces))
    })
}

pub fn create_private_dir(path: &Path) -> std::io::Result<()> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: the descriptor is valid while with_user_descriptor lends it; the path is NUL-terminated.
    with_user_descriptor(|descriptor| unsafe {
        let attributes = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: false.into(),
        };
        match CreateDirectoryW(PCWSTR(wide.as_ptr()), Some(&attributes)) {
            Ok(()) => Ok(()),
            Err(e) if e.code() == ERROR_ALREADY_EXISTS.to_hresult() => Ok(()),
            Err(e) => Err(std::io::Error::other(e.to_string())),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn administrators_own_it_only_for_an_elevated_process() {
        let user = "S-1-5-21-1-2-3-1001";
        assert!(owner_acceptable(user, user, false));
        assert!(owner_acceptable(SID_ADMINS, user, true));
        assert!(!owner_acceptable(SID_ADMINS, user, false));
        assert!(!owner_acceptable("S-1-5-21-1-2-3-1002", user, true));
        assert!(!owner_acceptable("S-1-5-18", user, true));
    }

    #[test]
    fn a_folder_this_process_makes_passes_its_own_check_elevated_or_not() {
        let d = std::env::temp_dir().join(format!("aie-winacl-{}", uuid::Uuid::new_v4().simple()));
        create_private_dir(&d).unwrap();
        let r = verify_owner_only(&d);
        let _ = std::fs::remove_dir(&d);
        r.unwrap();
    }

    /// A folder whose ACL was taken away altogether: everyone has full access to it.
    #[test]
    fn a_folder_with_no_acl_is_refused_in_the_same_words_by_both_readers() {
        use windows::Win32::Security::Authorization::{SE_FILE_OBJECT, SetNamedSecurityInfoW};
        use windows::Win32::Security::DACL_SECURITY_INFORMATION;
        let d = std::env::temp_dir().join(format!("aie-noacl-{}", uuid::Uuid::new_v4().simple()));
        create_private_dir(&d).unwrap();
        let wide: Vec<u16> = d.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: the path is a NUL-terminated string that outlives the call.
        let set = unsafe {
            SetNamedSecurityInfoW(
                PCWSTR(wide.as_ptr()),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                None,
                None,
                None,
                None,
            )
        };
        assert!(set.is_ok(), "{}", set.0);
        let (checked, read) = (verify_owner_only(&d), snapshot(&d));
        let _ = std::fs::remove_dir(&d);
        let none = "it has no ACL at all (everyone has full access)";
        assert_eq!(read.unwrap_err(), none);
        assert_eq!(checked.unwrap_err(), none);
    }
}
