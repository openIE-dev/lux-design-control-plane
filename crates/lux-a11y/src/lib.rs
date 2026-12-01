//! # lux-a11y
//!
//! Accessibility auditing toolkit for Lux Design experiences. Checks HTML
//! content against WCAG guidelines, evaluates color contrast, validates
//! document structure, media accessibility, and interactive element patterns.

pub mod audit;
pub mod contrast;
pub mod interactive;
pub mod media;
pub mod structure;

pub use audit::{A11yAudit, A11yIssue, A11yReport, ConformanceLevel};
pub use contrast::{Color, ContrastResult, contrast_check};
pub use interactive::{check_aria, check_focus_management, check_forms};
pub use media::{check_audio, check_images, check_video};
pub use structure::{check_heading_hierarchy, check_landmark_regions};
