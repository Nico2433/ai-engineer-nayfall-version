//! The OS credential store, interoperable with `Bun.secrets` (what app/src/credentials.ts uses), so either app
//! finds the other's items:
//! - Linux: Secret Service items with attributes `xdg:schema=com.oven-sh.bun.Secret`, `service`, `account`
//!   (account = the credential's name), label `service/name`.
//! - Windows: Credential Manager generic credentials, target `service/name`, user name = name, blob = the UTF-8
//!   bytes, persisted for the local machine (src/jsc/bindings/SecretsWindows.cpp in Bun).
use std::collections::HashMap;
use std::sync::Mutex;

/// The store's operations. `get` is `Ok(None)` for a missing credential; any failure (no Secret Service, a locked
/// collection) is an `Err` and must never be read as "no key".
pub trait SecretStore: Send + Sync {
    fn get(&self, name: &str) -> Result<Option<String>, String>;
    fn set(&self, name: &str, value: &str) -> Result<(), String>;
    fn delete(&self, name: &str) -> Result<bool, String>;
}

/// The store when it's turned off (`AI_ENGINEER_NO_KEYRING=1`): every operation fails as unavailable.
pub struct NoStore;

fn off() -> String {
    format!("turned off with {}", crate::credentials::NO_KEYRING)
}

impl SecretStore for NoStore {
    fn get(&self, _: &str) -> Result<Option<String>, String> {
        Err(off())
    }
    fn set(&self, _: &str, _: &str) -> Result<(), String> {
        Err(off())
    }
    fn delete(&self, _: &str) -> Result<bool, String> {
        Err(off())
    }
}

/// An in-memory store with failure switches, for tests (and the cross-check harness).
#[derive(Default)]
pub struct MemStore {
    pub items: Mutex<HashMap<String, String>>,
    /// While set, every operation fails with this message.
    pub fail: Mutex<Option<String>>,
    /// Makes `set` keep something else, as a store that mangles values would: every value, or just this one.
    pub mangle_all: Mutex<bool>,
    pub mangle_value: Mutex<Option<String>>,
    /// Every name asked for or written, in order.
    pub touched: Mutex<Vec<String>>,
    /// Every operation sleeps this long without answering (a hung Secret Service call).
    pub hang: Mutex<Option<std::time::Duration>>,
    /// `set` commits the value and then hangs (a call that landed but never answered).
    pub hang_after_write: Mutex<Option<std::time::Duration>>,
}

impl MemStore {
    fn check(&self, name: &str, touch: bool) -> Result<(), String> {
        if touch {
            self.touched.lock().unwrap().push(name.to_string());
        }
        if let Some(d) = *self.hang.lock().unwrap() {
            std::thread::sleep(d);
        }
        match self.fail.lock().unwrap().clone() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
    pub fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.items.lock().unwrap().keys().cloned().collect();
        v.sort();
        v
    }
    pub fn put(&self, name: &str, value: &str) {
        self.items.lock().unwrap().insert(name.into(), value.into());
    }
    pub fn value(&self, name: &str) -> Option<String> {
        self.items.lock().unwrap().get(name).cloned()
    }
    pub fn len(&self) -> usize {
        self.items.lock().unwrap().len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl SecretStore for MemStore {
    fn get(&self, name: &str) -> Result<Option<String>, String> {
        self.check(name, true)?;
        Ok(self.value(name))
    }
    fn set(&self, name: &str, value: &str) -> Result<(), String> {
        self.check(name, true)?;
        let mangled = *self.mangle_all.lock().unwrap()
            || self.mangle_value.lock().unwrap().as_deref() == Some(value);
        self.put(
            name,
            &if mangled {
                format!("{value}?")
            } else {
                value.to_string()
            },
        );
        if let Some(d) = *self.hang_after_write.lock().unwrap() {
            std::thread::sleep(d);
        }
        Ok(())
    }
    fn delete(&self, name: &str) -> Result<bool, String> {
        self.check(name, false)?;
        Ok(self.items.lock().unwrap().remove(name).is_some())
    }
}

/// The real store for this platform under `service` (the app uses `credentials::SERVICE`).
pub fn os_store(service: &str) -> Box<dyn SecretStore> {
    #[cfg(target_os = "linux")]
    {
        Box::new(linux::SecretServiceStore {
            service: service.into(),
        })
    }
    #[cfg(windows)]
    {
        Box::new(windows_store::CredentialManager {
            service: service.into(),
        })
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = service;
        Box::new(NoStore)
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::SecretStore;
    use secret_service::EncryptionType;
    use secret_service::blocking::SecretService;
    use std::collections::HashMap;

    pub struct SecretServiceStore {
        pub service: String,
    }

    impl SecretServiceStore {
        fn attrs<'a>(&'a self, name: &'a str) -> HashMap<&'a str, &'a str> {
            HashMap::from([
                ("xdg:schema", "com.oven-sh.bun.Secret"),
                ("service", self.service.as_str()),
                ("account", name),
            ])
        }
        fn connect() -> Result<SecretService<'static>, String> {
            SecretService::connect(EncryptionType::Dh).map_err(|e| e.to_string())
        }
    }

    impl SecretStore for SecretServiceStore {
        fn get(&self, name: &str) -> Result<Option<String>, String> {
            let ss = Self::connect()?;
            let found = ss
                .search_items(self.attrs(name))
                .map_err(|e| e.to_string())?;
            let Some(item) = found.unlocked.first().or(found.locked.first()) else {
                return Ok(None);
            };
            item.unlock().map_err(|e| e.to_string())?;
            let secret = item.get_secret().map_err(|e| e.to_string())?;
            Ok(Some(String::from_utf8_lossy(&secret).into_owned()))
        }
        fn set(&self, name: &str, value: &str) -> Result<(), String> {
            let ss = Self::connect()?;
            let collection = ss.get_default_collection().map_err(|e| e.to_string())?;
            collection.unlock().map_err(|e| e.to_string())?;
            collection
                .create_item(
                    &format!("{}/{name}", self.service),
                    self.attrs(name),
                    value.as_bytes(),
                    true,
                    "text/plain",
                )
                .map_err(|e| e.to_string())?;
            Ok(())
        }
        fn delete(&self, name: &str) -> Result<bool, String> {
            let ss = Self::connect()?;
            let found = ss
                .search_items(self.attrs(name))
                .map_err(|e| e.to_string())?;
            let mut any = false;
            for item in found.unlocked.iter().chain(found.locked.iter()) {
                item.delete().map_err(|e| e.to_string())?;
                any = true;
            }
            Ok(any)
        }
    }
}

#[cfg(windows)]
mod windows_store {
    use super::SecretStore;
    use windows::Win32::Foundation::{ERROR_NOT_FOUND, GetLastError};
    use windows::Win32::Security::Credentials::{
        CRED_FLAGS, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW,
        CredFree, CredReadW, CredWriteW,
    };
    use windows::core::PCWSTR;

    pub struct CredentialManager {
        pub service: String,
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    impl CredentialManager {
        fn target(&self, name: &str) -> Vec<u16> {
            wide(&format!("{}/{name}", self.service))
        }
    }

    impl SecretStore for CredentialManager {
        fn get(&self, name: &str) -> Result<Option<String>, String> {
            let target = self.target(name);
            unsafe {
                let mut out: *mut CREDENTIALW = std::ptr::null_mut();
                match CredReadW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None, &mut out) {
                    Ok(()) => {
                        let c = &*out;
                        let bytes = if c.CredentialBlob.is_null() {
                            &[][..]
                        } else {
                            std::slice::from_raw_parts(
                                c.CredentialBlob,
                                c.CredentialBlobSize as usize,
                            )
                        };
                        let text = String::from_utf8_lossy(bytes).into_owned();
                        CredFree(out as *const _);
                        Ok(Some(text))
                    }
                    Err(e)
                        if GetLastError() == ERROR_NOT_FOUND
                            || e.code() == ERROR_NOT_FOUND.to_hresult() =>
                    {
                        Ok(None)
                    }
                    Err(e) => Err(e.to_string()),
                }
            }
        }
        fn set(&self, name: &str, value: &str) -> Result<(), String> {
            let mut target = self.target(name);
            let mut user = wide(name);
            let mut blob = value.as_bytes().to_vec();
            let cred = CREDENTIALW {
                Flags: CRED_FLAGS(0),
                Type: CRED_TYPE_GENERIC,
                TargetName: windows::core::PWSTR(target.as_mut_ptr()),
                CredentialBlobSize: blob.len() as u32,
                CredentialBlob: blob.as_mut_ptr(),
                Persist: CRED_PERSIST_LOCAL_MACHINE,
                UserName: windows::core::PWSTR(user.as_mut_ptr()),
                ..Default::default()
            };
            unsafe { CredWriteW(&cred, 0) }.map_err(|e| e.to_string())
        }
        fn delete(&self, name: &str) -> Result<bool, String> {
            let target = self.target(name);
            match unsafe { CredDeleteW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None) } {
                Ok(()) => Ok(true),
                Err(e) if e.code() == ERROR_NOT_FOUND.to_hresult() => Ok(false),
                Err(e) => Err(e.to_string()),
            }
        }
    }
}
