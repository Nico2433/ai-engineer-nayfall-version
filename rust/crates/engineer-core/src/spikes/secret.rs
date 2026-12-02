//! Credential store interop with `Bun.secrets` (app/src/credentials.ts).
//!
//! Bun writes Secret Service items with attributes `xdg:schema=com.oven-sh.bun.Secret`, `service`, `account`
//! (account = the TS `name`), label `service/name`. The `keyring` crate uses different attributes
//! (`service`, `username`, `application`), so it can't see Bun's items; on Linux we talk to Secret Service directly.

#[cfg(target_os = "linux")]
pub mod linux {
    use secret_service::EncryptionType;
    use secret_service::blocking::SecretService;
    use std::collections::HashMap;

    fn attrs<'a>(service: &'a str, name: &'a str) -> HashMap<&'a str, &'a str> {
        HashMap::from([
            ("xdg:schema", "com.oven-sh.bun.Secret"),
            ("service", service),
            ("account", name),
        ])
    }

    pub fn get(service: &str, name: &str) -> Result<Option<String>, String> {
        let ss = SecretService::connect(EncryptionType::Dh).map_err(|e| e.to_string())?;
        let found = ss
            .search_items(attrs(service, name))
            .map_err(|e| e.to_string())?;
        let item = found.unlocked.first().or(found.locked.first());
        match item {
            None => Ok(None),
            Some(i) => {
                i.unlock().map_err(|e| e.to_string())?;
                let s = i.get_secret().map_err(|e| e.to_string())?;
                Ok(Some(String::from_utf8_lossy(&s).into_owned()))
            }
        }
    }

    pub fn set(service: &str, name: &str, value: &str) -> Result<(), String> {
        let ss = SecretService::connect(EncryptionType::Dh).map_err(|e| e.to_string())?;
        let c = ss.get_default_collection().map_err(|e| e.to_string())?;
        c.unlock().map_err(|e| e.to_string())?;
        c.create_item(
            &format!("{service}/{name}"),
            attrs(service, name),
            value.as_bytes(),
            true,
            "text/plain",
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn delete(service: &str, name: &str) -> Result<bool, String> {
        let ss = SecretService::connect(EncryptionType::Dh).map_err(|e| e.to_string())?;
        let found = ss
            .search_items(attrs(service, name))
            .map_err(|e| e.to_string())?;
        let mut any = false;
        for i in found.unlocked.iter().chain(found.locked.iter()) {
            i.delete().map_err(|e| e.to_string())?;
            any = true;
        }
        Ok(any)
    }
}

/// The `keyring` crate's own scheme (for the comparison in the spike notes).
pub fn keyring_crate_entry(service: &str, name: &str) -> keyring::Result<keyring::Entry> {
    keyring::Entry::new(service, name)
}
