//! `redsun` developer CLI. Currently: `redsun inspect <file.glb>`.

mod preview;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [cmd, path] if cmd == "inspect" => match std::fs::read(path)
            .map_err(|e| e.to_string())
            .and_then(|b| redsun_assets::import_glb(&b).map_err(|e| e.to_string()))
        {
            Ok(m) => {
                println!("{}", serde_json::to_string_pretty(&m.report).unwrap());
                for t in &m.textures { println!("texture {}: {}x{} {}", t.index, t.width, t.height, t.mime); }
                ExitCode::SUCCESS
            }
            Err(e) => { eprintln!("error: {e}"); ExitCode::FAILURE }
        },
        [cmd, path, out] if cmd == "preview" => match std::fs::read(path)
            .map_err(|e| e.to_string())
            .and_then(|b| redsun_assets::import_glb(&b).map_err(|e| e.to_string()))
        {
            Ok(m) => match preview::render_views(&m, 512).save(out) {
                Ok(()) => { println!("wrote {out}"); ExitCode::SUCCESS }
                Err(e) => { eprintln!("error: {e}"); ExitCode::FAILURE }
            },
            Err(e) => { eprintln!("error: {e}"); ExitCode::FAILURE }
        },
        _ => { eprintln!("usage: redsun inspect <file.glb> | redsun preview <file.glb> <out.png>"); ExitCode::from(2) }
    }
}
