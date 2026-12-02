//! `keyring_spike get|set|delete|kr-set|kr-get|kr-delete <service> <name> [value]`
use engineer_core::spikes::secret;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (op, svc, name) = (a[1].as_str(), a[2].as_str(), a[3].as_str());
    let val = a.get(4).map(String::as_str).unwrap_or("");
    match op {
        #[cfg(target_os = "linux")]
        "get" => println!("{:?}", secret::linux::get(svc, name)),
        #[cfg(target_os = "linux")]
        "set" => println!("{:?}", secret::linux::set(svc, name, val)),
        #[cfg(target_os = "linux")]
        "delete" => println!("{:?}", secret::linux::delete(svc, name)),
        "kr-set" => println!(
            "{:?}",
            secret::keyring_crate_entry(svc, name).and_then(|e| e.set_password(val))
        ),
        "kr-get" => println!(
            "{:?}",
            secret::keyring_crate_entry(svc, name).and_then(|e| e.get_password())
        ),
        "kr-delete" => println!(
            "{:?}",
            secret::keyring_crate_entry(svc, name).and_then(|e| e.delete_credential())
        ),
        _ => eprintln!("unknown op"),
    }
}
