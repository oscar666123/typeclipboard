use std::{env, fs, path::PathBuf};

fn main() {
    for path in ["ui/app.rc", "ui/ids.h", "ui/app.manifest"] {
        println!("cargo:rerun-if-changed={path}");
    }
    println!("cargo:rerun-if-env-changed=TYPECLIPBOARD_VERSION");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut ids = String::new();
    for line in fs::read_to_string("ui/ids.h").unwrap().lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        if let ["#define", name, value] = fields[..] {
            ids.push_str(&format!("pub const {name}: i32 = {value};\n"));
        }
    }
    fs::write(out.join("ids.rs"), ids).unwrap();
    let version =
        env::var("TYPECLIPBOARD_VERSION").unwrap_or_else(|_| env!("CARGO_PKG_VERSION").into());
    let mut parts: Vec<u16> = version
        .split('.')
        .map(|p| p.parse().expect("numeric version"))
        .collect();
    assert!((3..=4).contains(&parts.len()));
    parts.resize(4, 0);
    let numbers = parts
        .iter()
        .map(u16::to_string)
        .collect::<Vec<_>>()
        .join(",");
    // Generate the version defines in the RC source so command-line quoting cannot change them.
    let rc = fs::read_to_string("ui/app.rc")
        .unwrap()
        .replace("TC_FILE_VERSION", &numbers)
        .replace("TC_VERSION_TEXT", &format!("\"{version}\\0\""));
    fs::write(out.join("app.rc"), rc).unwrap();
    for file in ["ids.h", "app.manifest"] {
        fs::copy(format!("ui/{file}"), out.join(file)).unwrap();
    }
    embed_resource::compile(out.join("app.rc"), embed_resource::NONE)
        .manifest_required()
        .unwrap();
}
