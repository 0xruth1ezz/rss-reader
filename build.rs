// Generate a matching native window icon and nsh image, without an image
// library or a separate asset install. Raster coordinates are in a 64px box.
use std::{env, fs, path::PathBuf, process::Command};

fn pixel(x: f32, y: f32) -> [u8; 4] {
    let corner = ((x - 32.).abs() - 18.)
        .max(0.)
        .hypot(((y - 32.).abs() - 18.).max(0.));
    let alpha = ((14. - corner).clamp(0., 1.) * 255.) as u8;
    let (u, v) = (x - 18., 46. - y);
    let r = u.hypot(v);
    let wave = u >= -2. && v >= -2. && ((r - 16.).abs() < 3. || (r - 29.).abs() < 3.);
    if wave || r < 4.6 {
        [255, 255, 255, alpha]
    } else {
        [20, (122. - y * 0.85) as u8, (235. - x * 0.5) as u8, alpha]
    }
}
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    println!("cargo:rerun-if-changed=ui");
    println!("cargo:rerun-if-env-changed=NSH_TYPES");
    if env::var_os("NSH_TYPES").is_some() {
        // Emit the declarations that match the embedded runtime for tsc and editors.
        let mut files = nsh_js::type_definitions(&[nsh_base::registry().into()]);
        files.extend(nsh_bundler::type_definitions());
        files.push((
            "nsh/tokens.d.ts".into(),
            nsh_bundler::tokens_declaration(&nsh_base::Theme::default().into_tokens()),
        ));
        files.push((
            "nsh/translations.d.ts".into(),
            nsh_bundler::translations_declaration(&Default::default()),
        ));
        let root = PathBuf::from("ui/.nsh");
        for (path, contents) in files {
            let path = root.join("types").join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, contents).unwrap();
        }
        fs::write(root.join("tsconfig.json"), nsh_bundler::TSCONFIG_BASE).unwrap();
    }
    let bundle = nsh_bundler::bundle(&nsh_bundler::BundleOptions {
        entry: PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("ui/App.tsx"),
        ui_sets: vec![nsh_base::registry().into()],
        minify: env::var("PROFILE").as_deref() == Ok("release"),
        validate_output: true,
        ..Default::default()
    })
    .unwrap_or_else(|err| panic!("{}", err.plain));
    fs::write(dir.join("reader.js"), bundle.code).unwrap();
    let rgba: Vec<u8> = (0..64)
        .flat_map(|y| (0..64).flat_map(move |x| pixel(x as f32 + 0.5, y as f32 + 0.5)))
        .collect();
    let mut logo = png::Encoder::new(fs::File::create(dir.join("logo.png")).unwrap(), 64, 64);
    logo.set_color(png::ColorType::Rgba);
    logo.write_header()
        .unwrap()
        .write_image_data(&rgba)
        .unwrap();
    if env::var("CARGO_CFG_TARGET_OS").unwrap() != "windows" {
        return;
    }
    // A single 32-bit BGRA DIB with an AND mask.
    let mut ico = vec![0u8, 0, 1, 0, 1, 0, 64, 64, 0, 0, 1, 0, 32, 0];
    for n in [
        40u32 + 64 * 64 * 4 + 512,
        22,
        40,
        64,
        128,
        0x00200001,
        0,
        64 * 64 * 4,
        0,
        0,
        0,
        0,
    ] {
        ico.extend(n.to_le_bytes());
    }
    for line in rgba.as_chunks::<256>().0.iter().rev() {
        for p in line.as_chunks::<4>().0 {
            ico.extend([p[2], p[1], p[0], p[3]])
        }
    }
    ico.extend([0; 512]);
    fs::write(dir.join("app.ico"), ico).unwrap();
    fs::write(dir.join("app.rc"), "1 ICON \"app.ico\"\n").unwrap();
    let msvc = env::var("CARGO_CFG_TARGET_ENV").unwrap() == "msvc";
    let (tool, args, output) = if msvc {
        ("rc.exe", ["/nologo", "/foapp.res", "app.rc"], "app.res")
    } else {
        (
            "x86_64-w64-mingw32-windres",
            ["app.rc", "-o", "app.o"],
            "app.o",
        )
    };
    if Command::new(tool)
        .current_dir(&dir)
        .args(args)
        .status()
        .is_ok_and(|s| s.success())
    {
        println!("cargo:rustc-link-arg={}", dir.join(output).display());
    } else {
        println!("cargo:warning={tool} unavailable, building without the Explorer icon");
    }
}
