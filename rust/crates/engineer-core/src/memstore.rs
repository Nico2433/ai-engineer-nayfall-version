//! An in-memory credential store with failure switches, for tests of this crate and of the crates built on it (the
//! `testing` feature); never part of the app.
use crate::store::SecretStore;
use std::collections::HashMap;
use std::sync::Mutex;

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
