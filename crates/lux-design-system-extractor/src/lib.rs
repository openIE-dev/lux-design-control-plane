//! Auto-extract design system tokens from existing codebase.
//!
//! Scanned text is aggregated by [`token_extractor`]. The editable document is
//! [`token_document::TokenDocument`]: DTCG JSON for color, typography, spacing,
//! radius, and shadow, compiled to CSS and read back.
//! [`library::ComponentLibrary`] adds an ordered set of components and variants
//! that reference those tokens by name.
//! [`surface::SurfaceDocument`] is one surface: a fixed catalog, instances that
//! cite that catalog and those token names, and a data model. Later operations
//! update that same surface.
//! [`page_tools`] publishes the tools that surface already trusts. A call is a
//! tool name and JSON arguments. The handler is local. The catalog stays
//! text, button, stack, table, input, and checkbox.
pub mod library;
pub mod page_store;
pub mod page_tools;
pub mod scanner;
pub mod surface;
pub mod system_builder;
pub mod token_document;
pub mod token_extractor;
pub use library::{
    ComponentDef, ComponentLibrary, ResolvedComponent, ResolvedProperty, TokenBinding,
    TokenOverride, VariantDef,
};
pub use page_store::{
    PageStore, check_page_store, install_page_store, page_store_installed, with_page_store,
};
pub use page_tools::{
    PageToolError, PageToolWatch, PublishedTool, call_published_tool, call_tool,
    call_tool_signaled, published_tools, trusted_surface_document,
};
pub use scanner::{CodebaseScanner, FileType, ScanResult};
pub use surface::{Surface, SurfaceDocument, SurfaceInstance, SurfaceOp};
pub use system_builder::{DesignSystem, build_system, merge_systems};
pub use token_document::{
    ColorTokenDef, DimensionTokenDef, ShadowTokenDef, TokenDocument, TokenDocumentError,
    TypographyTokenDef,
};
pub use token_extractor::{
    ColorToken, ExtractedTokens, RadiusToken, ShadowToken, SpacingToken, TypographyToken,
};
