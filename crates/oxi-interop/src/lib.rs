//! Interchange with other formats: SVG, PDF and PPTX import, PNG and PDF export.

pub mod image_import;
pub mod pdf_export;
pub mod pdf_import;
mod pdf_text;
pub mod png_export;
pub mod pptx_export;
pub mod pptx_import;
pub mod svg_import;

pub use image_import::{decode_image, place_image, ImageImportError, PlaceOptions};
pub use pdf_export::{export_pdf, page_size, PdfError, PdfOptions};
pub use pdf_import::{import_pdf, pdf_info, PdfImport, PdfImportError, PdfImportOptions, PdfInfo};
pub use png_export::{content_area, export_png, pixel_size, Background, PngError, PngOptions};
pub use pptx_export::{export_pptx, ExportReport, PptxExportError};
pub use pptx_import::{
    copy_page_design, design_for_new_page, import_pptx_layout_preview, page_design_index,
    pptx_design_previews, pptx_info, set_page_design, template_design_names,
    template_design_previews, LayoutInfo, PlaceholderInfo, PlaceholderKind, PptxImportError,
    PptxInfo, PptxLayoutPreview,
};
pub use svg_import::{import_svg, ImportError, ImportOptions, ImportReport, SvgImport};
