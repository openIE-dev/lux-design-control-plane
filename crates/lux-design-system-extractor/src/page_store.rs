//! On-disk surface document and published page-tool list.
//!
//! lux-api, `lux floor`, and `lux-desktop floor` open these files from
//! `.lux/surface.json` and `.lux/page-tools.json` (`LUX_SURFACE_PATH` and
//! `LUX_PAGE_TOOLS_PATH` override). A missing file starts empty: no surface
//! document, and no saved tool list. The program's trusted tools are used
//! until a list is saved. A file that does not parse is an error, so a
//! restart does not replace saved records with an empty document. A failed
//! write leaves the previous file in place and puts the previous records
//! back in memory.
//!
//! The surface HTML and the tool schemas are not secrets. The write does
//! not set mode 0600.

use crate::page_tools::{PageToolWatch, PublishedTool, published_tools};
use crate::surface::Surface;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

pub type Result<T> = std::result::Result<T, String>;

trait Context<T> {
    fn context(self, msg: &str) -> Result<T>;
    fn with_context<F: FnOnce() -> String>(self, f: F) -> Result<T>;
}
impl<T, E: std::fmt::Display> Context<T> for std::result::Result<T, E> {
    fn context(self, msg: &str) -> Result<T> {
        self.map_err(|e| format!("{msg}: {e}"))
    }
    fn with_context<F: FnOnce() -> String>(self, f: F) -> Result<T> {
        self.map_err(|e| format!("{}: {e}", f()))
    }
}
mod anyhow {
    macro_rules! anyhow {
        ($($arg:tt)*) => { format!($($arg)*) };
    }
    macro_rules! bail {
        ($($arg:tt)*) => { return Err(format!($($arg)*)) };
    }
    pub(crate) use {anyhow, bail};
}

const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct SurfaceFile {
    v: u32,
    document: Option<serde_json::Value>,
}

#[derive(Serialize, Deserialize)]
struct ToolFile {
    v: u32,
    tools: Vec<PublishedTool>,
}

/// The surface document and the published tool list that survive a restart.
pub struct PageStore {
    surface_path: PathBuf,
    tools_path: PathBuf,
    surface: Surface,
    /// `None` when the tool file is missing. An empty vector is a saved list.
    saved_tools: Option<Vec<PublishedTool>>,
}

impl PageStore {
    /// Open both files. A missing file starts empty and is created on the
    /// first successful write. A file that does not parse is returned as an
    /// error and is not replaced.
    pub fn open(surface_path: &Path, tools_path: &Path) -> Result<Self> {
        let surface = read_surface(surface_path)?;
        let saved_tools = read_tools(tools_path)?;
        Ok(Self {
            surface_path: surface_path.to_path_buf(),
            tools_path: tools_path.to_path_buf(),
            surface,
            saved_tools,
        })
    }

    pub fn surface(&self) -> &Surface {
        &self.surface
    }

    pub fn surface_mut(&mut self) -> &mut Surface {
        &mut self.surface
    }

    /// `true` when a tool file was loaded. A missing file is not a saved list.
    pub fn tools_saved(&self) -> bool {
        self.saved_tools.is_some()
    }

    /// The saved list, or the trusted tools when no list has been written.
    pub fn effective_tools(&self) -> Vec<PublishedTool> {
        self.saved_tools.clone().unwrap_or_else(published_tools)
    }

    /// Write the surface when it differs from `previous`. A failed write
    /// restores `previous` in memory and leaves the last good file.
    pub fn commit_surface(&mut self, previous: Surface) -> Result<()> {
        if self.surface == previous {
            return Ok(());
        }
        if let Err(err) = self.flush_surface() {
            self.surface = previous;
            return Err(err);
        }
        Ok(())
    }

    /// Replace the published list and write it. An equal list does not write.
    /// A failed write restores the previous list and the last good file.
    pub fn revise_tools(&mut self, next: Vec<PublishedTool>) -> Result<bool> {
        let previous = self.saved_tools.clone();
        let mut watch = PageToolWatch::from_list(self.effective_tools());
        let changed = watch.revise(next);
        if !changed {
            return Ok(false);
        }
        self.saved_tools = Some(watch.tools().to_vec());
        if let Err(err) = self.flush_tools() {
            self.saved_tools = previous;
            return Err(err);
        }
        Ok(true)
    }

    fn flush_surface(&self) -> Result<()> {
        let document = match self.surface.document() {
            Some(document) => Some(
                serde_json::from_str::<serde_json::Value>(&document.to_json())
                    .context("encode surface document")?,
            ),
            None => None,
        };
        let bytes = serde_json::to_vec_pretty(&SurfaceFile {
            v: VERSION,
            document,
        })
        .context("encode surface store")?;
        write_atomic(&self.surface_path, &bytes)
    }

    fn flush_tools(&self) -> Result<()> {
        let tools = self.saved_tools.clone().unwrap_or_default();
        let bytes = serde_json::to_vec_pretty(&ToolFile { v: VERSION, tools })
            .context("encode page-tool store")?;
        write_atomic(&self.tools_path, &bytes)
    }
}

fn read_surface(path: &Path) -> Result<Surface> {
    let data = match std::fs::read_to_string(path) {
        Ok(data) => data,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Surface::default()),
        Err(err) => return Err(err).with_context(|| format!("read {}", path.display())),
    };
    let file: SurfaceFile =
        serde_json::from_str(&data).with_context(|| format!("parse {}", path.display()))?;
    if file.v != VERSION {
        anyhow::bail!(
            "surface store {} has version {}, expected {VERSION}",
            path.display(),
            file.v
        );
    }
    let Some(document) = file.document else {
        return Ok(Surface::default());
    };
    let raw = serde_json::to_string(&document).context("encode surface document")?;
    let document = crate::surface::SurfaceDocument::from_json(&raw)
        .map_err(|err| anyhow::anyhow!("parse {}: {err}", path.display()))?;
    let mut surface = Surface::default();
    surface
        .create(document)
        .map_err(|err| anyhow::anyhow!("parse {}: {err}", path.display()))?;
    Ok(surface)
}

fn read_tools(path: &Path) -> Result<Option<Vec<PublishedTool>>> {
    let data = match std::fs::read_to_string(path) {
        Ok(data) => data,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err).with_context(|| format!("read {}", path.display())),
    };
    let file: ToolFile =
        serde_json::from_str(&data).with_context(|| format!("parse {}", path.display()))?;
    if file.v != VERSION {
        anyhow::bail!(
            "page-tool store {} has version {}, expected {VERSION}",
            path.display(),
            file.v
        );
    }
    Ok(Some(file.tools))
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
    }
    let tmp = path.with_extension("json.tmp");
    if let Err(err) = std::fs::write(&tmp, bytes) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err).with_context(|| format!("write {}", tmp.display()));
    }
    if let Err(err) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err).with_context(|| format!("rename into {}", path.display()));
    }
    Ok(())
}

static PAGE_STORE_PATHS: OnceLock<(PathBuf, PathBuf)> = OnceLock::new();

fn store_gate() -> &'static Mutex<()> {
    static GATE: Mutex<()> = Mutex::new(());
    &GATE
}

pub fn default_surface_path() -> PathBuf {
    std::env::var_os("LUX_SURFACE_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(".lux/surface.json"))
}

pub fn default_tools_path() -> PathBuf {
    std::env::var_os("LUX_PAGE_TOOLS_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(".lux/page-tools.json"))
}

/// Remember the default `.lux` paths for this process. A later call does nothing.
pub fn install_page_store() {
    let _ = PAGE_STORE_PATHS.set((default_surface_path(), default_tools_path()));
}

pub fn page_store_installed() -> bool {
    PAGE_STORE_PATHS.get().is_some()
}

/// Open the installed store, run `body`, and drop it. A parse error is returned
/// and no empty store is substituted.
pub fn with_page_store<T>(body: impl FnOnce(&mut PageStore) -> Result<T>) -> Result<T> {
    let Some(paths) = PAGE_STORE_PATHS.get() else {
        anyhow::bail!("page store is not installed");
    };
    let _guard = store_gate().lock().unwrap_or_else(|err| err.into_inner());
    let mut store = PageStore::open(&paths.0, &paths.1)?;
    body(&mut store)
}

/// Open the installed files. A corrupt file refuses startup.
pub fn check_page_store() -> Result<()> {
    install_page_store();
    with_page_store(|_| Ok(()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page_tools::{call_tool, call_tool_signaled, trusted_surface_document};
    use serde_json::json;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "lux-page-{}-{}-{name}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_missing_file_starts_empty_and_a_patch_reloads() {
        let dir = scratch("reload");
        let surface_path = dir.join("surface.json");
        let tools_path = dir.join("page-tools.json");
        {
            let store = PageStore::open(&surface_path, &tools_path).unwrap();
            assert!(store.surface().document().is_none());
            assert!(!store.tools_saved());
            assert_eq!(store.effective_tools().len(), 5);
            assert!(!surface_path.exists());
            assert!(!tools_path.exists());
        }
        {
            let mut store = PageStore::open(&surface_path, &tools_path).unwrap();
            let previous = store.surface().clone();
            store
                .surface_mut()
                .create(trusted_surface_document().unwrap())
                .unwrap();
            store.commit_surface(previous).unwrap();
            let previous = store.surface().clone();
            let patched = call_tool(
                store.surface_mut(),
                "set_button_text",
                &json!({"text": "Kept"}),
            )
            .unwrap();
            assert_eq!(patched["text"], "Kept");
            store.commit_surface(previous).unwrap();
            let mut tools = store.effective_tools();
            tools.push(PublishedTool {
                name: "alpha_note".into(),
                description: "A same-origin note.".into(),
                input_schema: json!({"type": "object"}),
                annotations: json!({"readOnlyHint": true}),
            });
            assert!(store.revise_tools(tools).unwrap());
        }
        let store = PageStore::open(&surface_path, &tools_path).unwrap();
        let mut surface = store.surface().clone();
        let read = call_tool(&mut surface, "read_surface", &json!({})).unwrap();
        assert_eq!(read["button"], "Kept");
        assert_eq!(read["present"], true);
        let tools = store.effective_tools();
        let names: Vec<&str> = tools.iter().map(|tool| tool.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "alpha_note",
                "list_catalog",
                "read_surface",
                "set_button_text",
                "set_checkbox",
                "set_input_value"
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_abort_does_not_write_the_button() {
        let dir = scratch("abort");
        let surface_path = dir.join("surface.json");
        let tools_path = dir.join("page-tools.json");
        let mut store = PageStore::open(&surface_path, &tools_path).unwrap();
        let previous = store.surface().clone();
        store
            .surface_mut()
            .create(trusted_surface_document().unwrap())
            .unwrap();
        store.commit_surface(previous).unwrap();
        let previous = store.surface().clone();
        let aborted = call_tool_signaled(
            store.surface_mut(),
            "set_button_text",
            &json!({"text": "Nope"}),
            true,
        );
        assert!(aborted.is_err());
        store.commit_surface(previous).unwrap();
        drop(store);
        let store = PageStore::open(&surface_path, &tools_path).unwrap();
        let mut surface = store.surface().clone();
        let read = call_tool(&mut surface, "read_surface", &json!({})).unwrap();
        assert_eq!(read["button"], "Open");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_corrupt_file_is_not_opened_as_empty() {
        let dir = scratch("corrupt");
        let surface_path = dir.join("surface.json");
        let tools_path = dir.join("page-tools.json");
        std::fs::write(&surface_path, b"{").unwrap();
        match PageStore::open(&surface_path, &tools_path) {
            Err(err) => assert!(err.to_string().contains("parse"), "{err}"),
            Ok(_) => panic!("corrupt surface file opened as an empty store"),
        }
        assert_eq!(std::fs::read(&surface_path).unwrap(), b"{");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_write_keeps_the_last_good_file() {
        let dir = scratch("flush");
        let surface_path = dir.join("surface.json");
        let tools_path = dir.join("page-tools.json");
        let mut store = PageStore::open(&surface_path, &tools_path).unwrap();
        let previous = store.surface().clone();
        store
            .surface_mut()
            .create(trusted_surface_document().unwrap())
            .unwrap();
        store.commit_surface(previous).unwrap();
        let good = std::fs::read(&surface_path).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).unwrap();
            let previous = store.surface().clone();
            let _ = call_tool(
                store.surface_mut(),
                "set_button_text",
                &json!({"text": "Lost"}),
            );
            let err = store.commit_surface(previous);
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
            assert!(err.is_err(), "write into a read-only directory must fail");
            let mut surface = store.surface().clone();
            let read = call_tool(&mut surface, "read_surface", &json!({})).unwrap();
            assert_eq!(read["button"], "Open");
        }
        let reopened = PageStore::open(&surface_path, &tools_path).unwrap();
        let mut surface = reopened.surface().clone();
        let read = call_tool(&mut surface, "read_surface", &json!({})).unwrap();
        assert_eq!(read["button"], "Open");
        assert_eq!(std::fs::read(&surface_path).unwrap(), good);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
