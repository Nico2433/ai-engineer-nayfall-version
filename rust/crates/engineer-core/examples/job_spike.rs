//! Windows only: a child assigned to a kill-on-close Job Object dies when the job handle closes.
//! (Production code must assign before resume: CREATE_SUSPENDED; this spike uses a plain spawn.)
#[cfg(windows)]
fn main() {
    use std::os::windows::io::AsRawHandle;
    use std::process::Command;
    use windows::Win32::Foundation::HANDLE;
    let job = engineer_core::spikes::job::Job::kill_on_close().expect("job");
    let mut child = Command::new("ping")
        .args(["-n", "60", "127.0.0.1"])
        .spawn()
        .expect("spawn");
    job.assign(HANDLE(child.as_raw_handle())).expect("assign");
    println!("child {} assigned", child.id());
    drop(job);
    let status = child.wait().expect("wait");
    println!("child ended after job close: {status:?} (expect non-zero quickly)");
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Windows only");
}
