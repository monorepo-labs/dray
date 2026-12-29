//! A small project, answered as a server would: `list_dir`, `read_file` and
//! `search_files` over the files beside this one.

use serde_json::{Value, json};
use ui_base::{App, Reply, fixture};

pub const CWD: &str = "/home/ada/dray";

/// Every file, in the order a walk finds them. A folder is there by its files.
const FILES: [&str; 16] = [
    "docs/theming.md",
    "node_modules/react/index.js",
    "public/bad.mp4",
    "public/blob.bin",
    "public/demo.mp4",
    "public/empty/",
    "public/icon.svg",
    "public/logo.png",
    "src/components/ThemeToggle.tsx",
    "src/lib/big.ts",
    "src/lib/index.ts",
    "src/lib/theme.ts",
    "src/index.ts",
    "src/three.txt",
    "package.json",
    "README.md",
];

fn list(dir: &str) -> Value {
    let prefix = if dir.is_empty() {
        String::new()
    } else {
        format!("{dir}/")
    };
    let mut rows: Vec<(&str, bool)> = Vec::new();
    for file in FILES {
        let Some(rest) = file.strip_prefix(&prefix).filter(|r| !r.is_empty()) else {
            continue;
        };
        let (name, is_dir) = rest.split_once('/').map_or((rest, false), |(name, _)| (name, true));
        if !rows.contains(&(name, is_dir)) {
            rows.push((name, is_dir));
        }
    }
    rows.sort_by_key(|(name, is_dir)| (!is_dir, name.to_lowercase()));
    let rows = rows.into_iter().map(|(name, is_dir)| {
        json!({ "name": name, "path": format!("{prefix}{name}"), "isDir": is_dir, "ignored": prefix.starts_with("node_modules") || name == "node_modules" })
    });
    rows.collect()
}

fn text(text: impl Into<String>) -> Reply {
    Ok(json!({ "kind": "text", "text": text.into() }))
}

fn picture(kind: &str, bytes: &[u8]) -> Reply {
    use base64::Engine;
    let data = base64::engine::general_purpose::STANDARD.encode(bytes);
    Ok(json!({ "kind": "image", "dataUrl": format!("data:image/{kind};base64,{data}") }))
}

fn read(path: &str) -> Reply {
    let Some(at) = path.strip_prefix(CWD).map(|p| p.trim_start_matches('/')) else {
        return Err(json!(format!("{path}: No such file or directory (os error 2)")));
    };
    let disk = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/");
    match at {
        "docs/theming.md" => text(include_str!("theming.md")),
        "src/lib/theme.ts" => text(include_str!("theme.ts")),
        "src/components/ThemeToggle.tsx" => text(include_str!("ThemeToggle.tsx")),
        "src/lib/big.ts" => text(
            (1..=3000)
                .map(|i| format!("export const value{i} = {{ id: {i}, name: \"row {i}\" }}; // generated\n"))
                .collect::<String>(),
        ),
        "src/lib/index.ts" | "src/index.ts" => text("export * from \"./theme\";\n"),
        "src/three.txt" => text("one\ntwo\nthree"),
        "package.json" => text("{\n  \"name\": \"acme-web\",\n  \"private\": true\n}\n"),
        "README.md" => text("# Acme web\n\nSee [theming](docs/theming.md).\n"),
        "public/logo.png" => picture("png", include_bytes!("logo.png")),
        "public/icon.svg" => picture("svg+xml", include_bytes!("icon.svg")),
        "public/demo.mp4" => Ok(json!({ "kind": "video", "path": format!("{disk}demo.mp4") })),
        "public/bad.mp4" => Ok(json!({ "kind": "video", "path": format!("{disk}theme.ts") })),
        "public/blob.bin" => Err(json!("Not text — nothing to show.")),
        dir => Ok(json!({ "kind": "dir", "entries": list(dir) })),
    }
}

/// `app` with the project as every session's folder.
pub fn serve(app: &mut App) {
    fixture::world(app);
    let cmds = ["list_dir", "read_file", "search_files", "warm_file_index", "watch_docs"];
    app.answer_with(&cmds, |cmd, args| match cmd {
        "list_dir" => Ok(list(args["dir"].as_str().unwrap_or(""))),
        "read_file" => read(args["path"].as_str().unwrap_or("")),
        "search_files" => {
            let query = args["query"].as_str().unwrap_or("").to_lowercase();
            let found = FILES
                .iter()
                .filter(|f| !f.starts_with("node_modules") && f.to_lowercase().contains(&query));
            let rows = found.map(|path| {
                let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
                json!({ "path": path, "name": name, "dir": dir })
            });
            Ok(rows.collect())
        }
        _ => Ok(Value::Null),
    });
}
