use std::io::Write;
use std::path::{Path, PathBuf};
use std::{env, fs};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.lock");
    println!("cargo:rerun-if-changed=assets/quill.ico");
    println!("cargo:rerun-if-changed=assets/quill.manifest");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        // Le manifeste est indispensable : les boîtes de dialogue en dépendent.
        winresource::WindowsResource::new()
            .set_icon("assets/quill.ico")
            .set_manifest_file("assets/quill.manifest")
            .compile()
            .expect("ressources Windows");
    }
    pack_french(&grammaria_dir().join("assets/fr"));
}

/// Où cargo a rangé les sources de Grammaria, qui contiennent ses règles et dictionnaires.
fn grammaria_dir() -> PathBuf {
    let output = std::process::Command::new(env::var_os("CARGO").unwrap())
        .args(["metadata", "--format-version=1", "--locked", "--offline", "--filter-platform"])
        .arg(env::var_os("TARGET").unwrap())
        .output()
        .expect("cargo metadata");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let metadata: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let packages = metadata["packages"].as_array().unwrap();
    let grammaria = packages.iter().find(|p| p["name"] == "grammaria").unwrap();
    let manifest = Path::new(grammaria["manifest_path"].as_str().unwrap());
    manifest.parent().unwrap().to_owned()
}

/// Réunit et compresse les données du correcteur, pour que Quill reste un seul fichier.
fn pack_french(dir: &Path) {
    let out = Path::new(&env::var_os("OUT_DIR").unwrap()).join("francais.bin");
    let file = fs::File::create(out).unwrap();
    let mut packed = flate2::write::DeflateEncoder::new(file, flate2::Compression::best());
    let mut dirs = vec![dir.to_owned()];
    while let Some(next) = dirs.pop() {
        let mut paths: Vec<_> = fs::read_dir(next).unwrap().map(|e| e.unwrap().path()).collect();
        paths.sort();
        for path in paths {
            if path.is_dir() {
                dirs.push(path);
                continue;
            }
            let parts = path.strip_prefix(dir).unwrap().iter().map(|p| p.to_str().unwrap());
            let data = fs::read(&path).unwrap();
            // Une ligne « nom<tabulation>taille », puis le contenu.
            let name = parts.collect::<Vec<_>>().join("/");
            writeln!(packed, "{name}\t{}", data.len()).unwrap();
            packed.write_all(&data).unwrap();
        }
    }
    packed.finish().unwrap();
}
