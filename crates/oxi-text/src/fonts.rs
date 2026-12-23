//! The fonts that ship inside Oximaroon, so text looks the same on every machine: Roboto (the
//! default), Liberation Sans and Mono and Tinos (metric-compatible with Arial, Courier New
//! and Times New Roman) and Carlito (metric-compatible with Calibri). Licences are next to the files
//! (`fonts/*/copyright`, `fonts/carlito/OFL.txt`).

/// The default family of text that names none.
pub const DEFAULT_FAMILY: &str = "Roboto";

/// The families the files below make up.
pub const SHIPPED_FAMILIES: &[&str] = &[
    "Carlito",
    "Liberation Mono",
    "Liberation Sans",
    "Roboto",
    "Tinos",
];

/// The font files, as they sit in `fonts/`.
pub const BUNDLED: &[&[u8]] = &[
    include_bytes!("../fonts/roboto/Roboto-Bold.ttf"),
    include_bytes!("../fonts/roboto/Roboto-BoldItalic.ttf"),
    include_bytes!("../fonts/roboto/Roboto-Italic.ttf"),
    include_bytes!("../fonts/roboto/Roboto-Light.ttf"),
    include_bytes!("../fonts/roboto/Roboto-Medium.ttf"),
    include_bytes!("../fonts/roboto/Roboto-Regular.ttf"),
    include_bytes!("../fonts/liberation/LiberationMono-Bold.ttf"),
    include_bytes!("../fonts/liberation/LiberationMono-BoldItalic.ttf"),
    include_bytes!("../fonts/liberation/LiberationMono-Italic.ttf"),
    include_bytes!("../fonts/liberation/LiberationMono-Regular.ttf"),
    include_bytes!("../fonts/liberation/LiberationSans-Bold.ttf"),
    include_bytes!("../fonts/liberation/LiberationSans-BoldItalic.ttf"),
    include_bytes!("../fonts/liberation/LiberationSans-Italic.ttf"),
    include_bytes!("../fonts/liberation/LiberationSans-Regular.ttf"),
    include_bytes!("../fonts/carlito/Carlito-Bold.ttf"),
    include_bytes!("../fonts/carlito/Carlito-BoldItalic.ttf"),
    include_bytes!("../fonts/carlito/Carlito-Italic.ttf"),
    include_bytes!("../fonts/carlito/Carlito-Regular.ttf"),
    include_bytes!("../fonts/tinos/Tinos-Bold.ttf"),
    include_bytes!("../fonts/tinos/Tinos-BoldItalic.ttf"),
    include_bytes!("../fonts/tinos/Tinos-Italic.ttf"),
    include_bytes!("../fonts/tinos/Tinos-Regular.ttf"),
];

/// The family name a document may ask for and what stands in for it when it is not installed:
/// the first installed family of the returned list wins, so a machine that has the real
/// Calibri or Arial keeps using it. Other names come back unchanged.
pub fn with_fallback(name: &str) -> &str {
    let lower = name.trim().to_ascii_lowercase();
    match lower.as_str() {
        "calibri" => "Calibri, Carlito",
        "arial" | "helvetica" | "helvetica neue" => "Arial, Liberation Sans",
        "times new roman" | "times" => "Times New Roman, Liberation Serif, Tinos",
        "liberation serif" => "Liberation Serif, Tinos",
        "courier new" | "courier" => "Courier New, Liberation Mono",
        _ => name,
    }
}
