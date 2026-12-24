//! The updater against a TEST keypair made in memory (no private key is stored anywhere): the signed happy path, every
//! refusal (key, signature, target, version, tamper), what is pending and where it points, the file-system rules, the
//! interrupted switch, the backup's checks, rollback, and the lock.
use super::*;
use serde_json::json;
use std::collections::HashMap;

mod platform_tests;
mod recovery_tests;
mod signed_tests;
mod state_tests;

const REPO: &str = "Nico2433/ai-engineer-nayfall-version";
const LINUX: &str = "x86_64-unknown-linux-gnu";

struct Keys {
    public: String,
    secret: minisign::SecretKey,
    pk: minisign::PublicKey,
}

fn keys() -> Keys {
    let kp = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
    Keys {
        public: kp.pk.to_base64(),
        secret: kp.sk,
        pk: kp.pk,
    }
}

fn sign(k: &Keys, data: &[u8]) -> String {
    minisign::sign(
        Some(&k.pk),
        &k.secret,
        std::io::Cursor::new(data),
        Some("test"),
        Some("test key"),
    )
    .unwrap()
    .to_string()
}

struct Mem(HashMap<String, Vec<u8>>);
impl Fetcher for Mem {
    async fn get(&self, url: &str, max: u64) -> Result<Vec<u8>, String> {
        let b = self
            .0
            .get(url)
            .cloned()
            .ok_or_else(|| format!("404 {url}"))?;
        if b.len() as u64 > max {
            return Err("too big".into());
        }
        Ok(b)
    }
}

fn url(name: &str) -> String {
    format!("https://github.com/{REPO}/releases/download/v9/{name}")
}

struct Release {
    json: Value,
    fetch: Mem,
}

/// A release of `version` for `target`, signed by `k`, with the files' content `body`.
fn release(k: &Keys, version: &str, target: &str, min: &str, body: &str) -> Release {
    let mut files = vec![];
    let mut fetch = HashMap::new();
    let mut assets = vec![];
    for base in ["ai-engineer", "ai-engineer-desktop", "README.md"] {
        let name = if base == "README.md" {
            base.to_string()
        } else {
            exe_name(base, target)
        };
        let bytes = format!("{body} {name}").into_bytes();
        let asset = format!("{name}-{version}");
        files.push(FileEntry {
            name: name.clone(),
            sha256: sha256_hex(&bytes),
            size: bytes.len() as u64,
            asset: asset.clone(),
        });
        fetch.insert(url(&asset), bytes);
        assets.push(json!({"name": asset, "browser_download_url": url(&asset)}));
    }
    let m = Manifest {
        schema: 1,
        version: version.into(),
        target: target.into(),
        min_version: min.into(),
        files,
    };
    let mname = manifest_asset(LINUX);
    let mbytes = serde_json::to_vec_pretty(&m).unwrap();
    fetch.insert(url(&mname), mbytes.clone());
    fetch.insert(
        url(&format!("{mname}.minisig")),
        sign(k, &mbytes).into_bytes(),
    );
    assets.push(json!({"name": mname, "browser_download_url": url(&mname)}));
    assets.push(json!({"name": format!("{mname}.minisig"), "browser_download_url": url(&format!("{mname}.minisig"))}));
    Release {
        json: json!({"tag_name": format!("v{version}"), "assets": assets}),
        fetch: Mem(fetch),
    }
}

fn temp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("aie-updater-{tag}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// An installed 0.2.19 bundle (with its record of every file's hash) and an empty work folder.
fn install(tag: &str) -> InstallLayout {
    let root = temp(tag);
    let bundle = root.join("bundle");
    std::fs::create_dir_all(&bundle).unwrap();
    // Windows wants the install folder's protected owner-only ACL (what `update secure` sets).
    #[cfg(windows)]
    crate::fsx::make_dir_private(&bundle).unwrap();
    let mut files = BTreeMap::new();
    for n in ["ai-engineer", "ai-engineer-desktop", "README.md"] {
        let body = format!("old {n}");
        std::fs::write(bundle.join(n), &body).unwrap();
        files.insert(n.to_string(), sha256_hex(body.as_bytes()));
    }
    write_marker(
        &bundle,
        &Marker {
            version: "0.2.19".into(),
            target: LINUX.into(),
            files,
        },
    )
    .unwrap();
    InstallLayout::new(bundle, root.join("work"))
}

fn text(l: &InstallLayout, n: &str) -> String {
    std::fs::read_to_string(l.bundle.join(n)).unwrap()
}

async fn stage_ok(k: &Keys, r: &Release, l: &InstallLayout) -> Result<String, String> {
    stage(&r.fetch, &k.public, &r.json, REPO, l, "0.2.19", LINUX).await
}

fn apply(l: &InstallLayout, k: &Keys, stop: Option<usize>) -> Result<String, String> {
    apply_pending(l, &k.public, LINUX, stop)
}

async fn staged(tag: &str) -> (Keys, InstallLayout) {
    let k = keys();
    let l = install(tag);
    stage_ok(&k, &release(&k, "0.2.20", LINUX, "0.2.0", "new"), &l)
        .await
        .unwrap();
    (k, l)
}

fn pending_json(l: &InstallLayout) -> Value {
    serde_json::from_slice(&std::fs::read(l.pending_path()).unwrap()).unwrap()
}

fn set_pending(l: &InstallLayout, v: Value) {
    std::fs::write(l.pending_path(), serde_json::to_vec(&v).unwrap()).unwrap();
}
