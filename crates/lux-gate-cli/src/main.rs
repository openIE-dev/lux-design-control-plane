#![forbid(unsafe_code)]
//! `lux-gate` v0.3.0 - Standalone CLI, JSON-RPC 2.0 Stdio MCP Server, Pre-Commit & Agent Hook
//! Installer, Headless Browser Rendered Gate, Repo/URL Drift Scanner, A2UI Replay, and SARIF Check.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use lux_control_plane::{
    VariantOutcomeInput, build_design_system_of_record, evaluate_org_policy_governance,
    evaluate_variant_outcomes, generate_agent_and_ci_hooks, generate_shareable_drift_report,
    inspect_live_url_or_html, monitor_design_drift, run_100_screen_golden_benchmark,
    run_a2ui_regression_replay, run_deterministic_design_gate, sample_default_variant_outcome_eval,
    sample_vendor_generated_bundle, scan_url_or_repo_drift,
};
use serde_json::{Value, json};

fn collect_ui_files(root: &Path, cur: &Path, out: &mut Vec<(String, String)>) {
    if out.len() >= 150 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(cur) else {
        return;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if p.is_dir() {
            if !matches!(name.as_str(), ".git" | "node_modules" | "target" | "dist" | ".next") {
                collect_ui_files(root, &p, out);
            }
            continue;
        }
        let lower = name.to_ascii_lowercase();
        if (lower.ends_with(".css")
            || lower.ends_with(".html")
            || lower.ends_with(".tsx")
            || lower.ends_with(".jsx")
            || lower.ends_with(".vue")
            || lower.ends_with(".svelte")
            || lower.ends_with(".astro"))
            && let Ok(txt) = std::fs::read_to_string(&p)
        {
            let rel = p
                .strip_prefix(root)
                .unwrap_or(&p)
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, txt));
        }
    }
}

fn flag_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.windows(2)
        .find(|w| w[0] == flag)
        .map(|w| w[1].as_str())
}

fn mcp_tools_catalog() -> Value {
    json!({
        "tools": [
            {
                "name": "lux_design_extract_tokens",
                "description": "Scan a codebase directory into W3C DTCG JSON ($type/$value), compiled CSS variables, Figma JSON, Penpot/OpenPencil JSON, DESIGN.md, and Google A2UI 1.0 Catalog + Policy.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Optional directory path to extract tokens from" },
                        "system_name": { "type": "string", "description": "Optional design system title" }
                    }
                }
            },
            {
                "name": "lux_design_systems",
                "description": "Return the open-spec Design System of Record component catalog, variants, required interactive states, and Google A2UI 1.0 rules.",
                "inputSchema": { "type": "object", "properties": {} }
            },
            {
                "name": "lux_design_verify",
                "description": "Run the sub-millisecond (<1ms, 0 LLM calls) deterministic Design Gate & Auto-Fixer on outputs from Claude Design, Google Stitch, Vercel v0, Cursor, Figma Make, Paper, Subframe, or a local directory.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "target": { "type": "string", "description": "Directory path or vendor preset (claude-design, stitch, vercel-v0, cursor, figma-make, paper)" },
                        "autofix": { "type": "boolean", "description": "Whether to deterministically auto-fix violations" }
                    }
                }
            },
            {
                "name": "lux_design_rendered_check",
                "description": "Run the Headless Chrome CDP Rendered DOM & Computed-Style Gate (4px spacing grid, modular type scale, viewport overflow, effective WCAG 2.2 contrast, target geometry, focus rings) on a live URL, HTML file, or vendor screen.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "target": { "type": "string", "description": "Live http(s):// URL, local .html path, or vendor name" },
                        "viewport_width": { "type": "integer", "default": 1440 },
                        "viewport_height": { "type": "integer", "default": 900 },
                        "autofix": { "type": "boolean", "default": true }
                    }
                }
            },
            {
                "name": "lux_design_drift_url",
                "description": "Run the 'How Far Has Your Code Drifted?' public drift scanner against any GitHub repository URL, live webpage URL, or local directory, returning OASIS SARIF 2.1.0.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "target": { "type": "string", "description": "GitHub URL (https://github.com/owner/repo), web URL (https://...), or local path" }
                    },
                    "required": ["target"]
                }
            },
            {
                "name": "lux_design_a2ui_replay",
                "description": "Replay 8 fixed generative-UI benchmark tasks against an agent build under Google A2UI 1.0 zeroArbitraryHtml policy.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "candidate_agent": { "type": "string", "default": "verified-agent-v2" }
                    }
                }
            },
            {
                "name": "lux_design_variant_outcomes",
                "description": "Deterministically evaluate UI variants from real user/production outcomes (Wilson 95% intervals + Wald SPRT + CLS/WCAG/energy guardrails, 0 LLM opinions).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "experiment_name": { "type": "string", "default": "checkout-flow-q4" },
                        "control": { "type": "object" },
                        "candidate": { "type": "object" }
                    }
                }
            },
            {
                "name": "lux_design_golden_set",
                "description": "Execute the 100-Screen Multi-Vendor Golden Benchmark (50 clean + 50 defective across Claude Design, Stitch, v0, Figma Make, Paper, Subframe).",
                "inputSchema": { "type": "object", "properties": {} }
            },
            {
                "name": "lux_design_drift_report_html",
                "description": "Generate a shareable, self-contained executive & engineering HTML + JSON + SARIF UI Drift Report ('How Far Has Your UI Drifted?') for any repo, GitHub URL, or webpage.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "target": { "type": "string", "description": "Local path, GitHub URL, or live http(s):// URL" }
                    },
                    "required": ["target"]
                }
            },
            {
                "name": "lux_design_org_policy",
                "description": "Evaluate multi-repo Org Policy Packs (strict-enterprise, wcag-aaa, design-partner), signed time-bounded rule waivers, and flat-org vs. per-credit TCO savings.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "org_name": { "type": "string", "default": "OpenIE Design Partners" },
                        "pack_id": { "type": "string", "default": "strict-enterprise" },
                        "repos_count": { "type": "integer", "default": 8 },
                        "prs_per_repo_monthly": { "type": "integer", "default": 120 }
                    }
                }
            }
        ]
    })
}

fn dispatch_mcp_call(name: &str, args: &Value) -> Value {
    match name {
        "lux_design_extract_tokens" | "lux_design_systems" => {
            let sys_name = args
                .get("system_name")
                .and_then(Value::as_str)
                .unwrap_or("Lux Open-Spec System");
            let mut files = Vec::new();
            if let Some(p) = args.get("path").and_then(Value::as_str)
                && Path::new(p).is_dir()
            {
                collect_ui_files(Path::new(p), Path::new(p), &mut files);
            }
            let rec = build_design_system_of_record(sys_name, &files);
            if name == "lux_design_systems" {
                json!({
                    "system_name": rec.system_name,
                    "version": rec.version,
                    "figma_roundtrip_verified": rec.figma_roundtrip_verified,
                    "component_catalog": rec.component_catalog,
                    "a2ui_catalog_and_policy": rec.a2ui_catalog_and_policy,
                })
            } else {
                serde_json::to_value(rec).unwrap_or_default()
            }
        }
        "lux_design_verify" => {
            let target = args
                .get("target")
                .and_then(Value::as_str)
                .unwrap_or("claude-design");
            let autofix = args.get("autofix").and_then(Value::as_bool).unwrap_or(true);
            let (label, bundle) = if Path::new(target).is_dir() {
                let mut files = Vec::new();
                collect_ui_files(Path::new(target), Path::new(target), &mut files);
                (
                    target.to_string(),
                    files
                        .into_iter()
                        .map(|(p, c)| (PathBuf::from(p), c))
                        .collect(),
                )
            } else {
                sample_vendor_generated_bundle(target)
            };
            serde_json::to_value(run_deterministic_design_gate(&label, &bundle, autofix))
                .unwrap_or_default()
        }
        "lux_design_rendered_check" => {
            let target = args
                .get("target")
                .and_then(Value::as_str)
                .unwrap_or("stitch");
            let vw = args
                .get("viewport_width")
                .and_then(Value::as_u64)
                .unwrap_or(1440) as u32;
            let vh = args
                .get("viewport_height")
                .and_then(Value::as_u64)
                .unwrap_or(900) as u32;
            let autofix = args.get("autofix").and_then(Value::as_bool).unwrap_or(true);
            serde_json::to_value(inspect_live_url_or_html(target, vw, vh, autofix))
                .unwrap_or_default()
        }
        "lux_design_drift_url" => {
            let target = args.get("target").and_then(Value::as_str).unwrap_or(".");
            serde_json::to_value(scan_url_or_repo_drift(target)).unwrap_or_default()
        }
        "lux_design_drift_report_html" => {
            let target = args.get("target").and_then(Value::as_str).unwrap_or(".");
            serde_json::to_value(generate_shareable_drift_report(target)).unwrap_or_default()
        }
        "lux_design_org_policy" => {
            let org = args
                .get("org_name")
                .and_then(Value::as_str)
                .unwrap_or("OpenIE Design Partners");
            let pack = args
                .get("pack_id")
                .and_then(Value::as_str)
                .unwrap_or("strict-enterprise");
            let repos = args
                .get("repos_count")
                .and_then(Value::as_u64)
                .unwrap_or(8) as usize;
            let prs = args
                .get("prs_per_repo_monthly")
                .and_then(Value::as_u64)
                .unwrap_or(120);
            serde_json::to_value(evaluate_org_policy_governance(org, pack, repos, prs))
                .unwrap_or_default()
        }
        "lux_design_a2ui_replay" => {
            let agent = args
                .get("candidate_agent")
                .and_then(Value::as_str)
                .unwrap_or("verified-agent-v2");
            serde_json::to_value(run_a2ui_regression_replay(agent)).unwrap_or_default()
        }
        "lux_design_variant_outcomes" => {
            let exp = args
                .get("experiment_name")
                .and_then(Value::as_str)
                .unwrap_or("checkout-flow-q4");
            if let (Some(c0), Some(c1)) = (args.get("control"), args.get("candidate"))
                && let (Ok(in0), Ok(in1)) = (
                    serde_json::from_value::<VariantOutcomeInput>(c0.clone()),
                    serde_json::from_value::<VariantOutcomeInput>(c1.clone()),
                )
            {
                return serde_json::to_value(evaluate_variant_outcomes(exp, &in0, &in1))
                    .unwrap_or_default();
            }
            serde_json::to_value(sample_default_variant_outcome_eval()).unwrap_or_default()
        }
        _ => serde_json::to_value(run_100_screen_golden_benchmark()).unwrap_or_default(),
    }
}

fn run_stdio_mcp_server() {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut reader = stdin.lock();
    let mut writer = stdout.lock();

    loop {
        let mut line = String::new();
        let Ok(n) = reader.read_line(&mut line) else {
            break;
        };
        if n == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let (payload_str, use_content_length) =
            if let Some(rest) = trimmed.strip_prefix("Content-Length:") {
                let len: usize = rest.trim().parse().unwrap_or(0);
                // Consume blank header separator lines
                loop {
                    let mut hdr = String::new();
                    if reader.read_line(&mut hdr).unwrap_or(0) == 0 || hdr.trim().is_empty() {
                        break;
                    }
                }
                let mut buf = vec![0u8; len];
                if std::io::Read::read_exact(&mut reader, &mut buf).is_err() {
                    break;
                }
                (String::from_utf8_lossy(&buf).to_string(), true)
            } else {
                (trimmed.to_string(), false)
            };

        let Ok(req) = serde_json::from_str::<Value>(&payload_str) else {
            continue;
        };
        let method = req.get("method").and_then(Value::as_str).unwrap_or("");
        let id = req.get("id").cloned();
        if id.is_none() || method.starts_with("notifications/") {
            continue;
        }

        let result = match method {
            "initialize" => json!({
                "protocolVersion": "2024-11-05",
                "capabilities": { "tools": {} },
                "serverInfo": {
                    "name": "lux-design-gate",
                    "version": "0.4.0"
                }
            }),
            "tools/list" => mcp_tools_catalog(),
            "tools/call" => {
                let params = req.get("params").cloned().unwrap_or_else(|| json!({}));
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let arguments = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
                let out = dispatch_mcp_call(name, &arguments);
                json!({
                    "content": [{
                        "type": "text",
                        "text": serde_json::to_string_pretty(&out).unwrap_or_default()
                    }],
                    "isError": false
                })
            }
            _ => json!({}),
        };

        let resp = json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": result,
        });
        let body = serde_json::to_string(&resp).unwrap_or_default();
        if use_content_length {
            let _ = write!(writer, "Content-Length: {}\r\n\r\n{}", body.len(), body);
        } else {
            let _ = writeln!(writer, "{body}");
        }
        let _ = writer.flush();
    }
}

fn write_hooks_into(dir: &Path) -> Value {
    let kit = generate_agent_and_ci_hooks(
        dir.file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Project"),
    );
    let claude_dir = dir.join(".claude");
    let cursor_dir = dir.join(".cursor").join("rules");
    let gh_dir = dir.join(".github").join("workflows");
    let githooks_dir = dir.join(".githooks");
    let _ = std::fs::create_dir_all(&claude_dir);
    let _ = std::fs::create_dir_all(&cursor_dir);
    let _ = std::fs::create_dir_all(&gh_dir);
    let _ = std::fs::create_dir_all(&githooks_dir);

    let p_claude = claude_dir.join("settings.json");
    let p_cursor_hooks = dir.join(".cursor").join("hooks.json");
    let p_cursor_rule = cursor_dir.join("lux-design-gate.mdc");
    let p_gh = gh_dir.join("lux-design-gate.yml");
    let p_pre = githooks_dir.join("pre-commit");
    let p_mcp = dir.join(".mcp.json");

    let _ = std::fs::write(
        &p_claude,
        serde_json::to_string_pretty(&kit.claude_code_settings_json).unwrap_or_default(),
    );
    let _ = std::fs::write(
        &p_cursor_hooks,
        serde_json::to_string_pretty(&kit.cursor_hooks_json).unwrap_or_default(),
    );
    let _ = std::fs::write(&p_cursor_rule, &kit.cursor_rule_mdc);
    let _ = std::fs::write(&p_gh, &kit.github_action_yml);
    let _ = std::fs::write(&p_pre, &kit.pre_commit_sh);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = std::fs::metadata(&p_pre) {
            let mut perms = meta.permissions();
            perms.set_mode(0o755);
            let _ = std::fs::set_permissions(&p_pre, perms);
        }
    }
    let _ = std::fs::write(
        &p_mcp,
        serde_json::to_string_pretty(&kit.mcp_config_json).unwrap_or_default(),
    );

    json!({
        "ok": true,
        "installed_into": dir.display().to_string(),
        "files_written": [
            p_claude.display().to_string(),
            p_cursor_hooks.display().to_string(),
            p_cursor_rule.display().to_string(),
            p_gh.display().to_string(),
            p_pre.display().to_string(),
            p_mcp.display().to_string(),
        ]
    })
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).unwrap_or("golden");
    match cmd {
        "mcp" => run_stdio_mcp_server(),
        "system" | "extract" => {
            let dir = args.get(1).filter(|a| !a.starts_with("--")).map(PathBuf::from);
            let mut files = Vec::new();
            if let Some(d) = dir.as_deref().filter(|p| p.is_dir()) {
                collect_ui_files(d, d, &mut files);
            }
            let rec = build_design_system_of_record("Cleanroom & Lux System", &files);
            println!("{}", serde_json::to_string_pretty(&rec).unwrap_or_default());
        }
        "verify" | "autofix" => {
            let target = args
                .get(1)
                .filter(|a| !a.starts_with("--"))
                .map(String::as_str)
                .unwrap_or("claude-design");
            let apply_fix = cmd == "autofix" || args.iter().any(|a| a == "--fix");
            let (label, bundle) = if Path::new(target).is_dir() {
                let mut files = Vec::new();
                collect_ui_files(Path::new(target), Path::new(target), &mut files);
                (
                    target.to_string(),
                    files
                        .into_iter()
                        .map(|(p, c)| (PathBuf::from(p), c))
                        .collect(),
                )
            } else {
                sample_vendor_generated_bundle(target)
            };
            let rec = run_deterministic_design_gate(&label, &bundle, apply_fix);
            if let Some(sarif_out) = flag_value(&args, "--sarif") {
                let files_str: Vec<(String, String)> = bundle
                    .iter()
                    .map(|(p, c)| (p.to_string_lossy().to_string(), c.clone()))
                    .collect();
                let drift = monitor_design_drift(&label, &files_str);
                let _ = std::fs::write(
                    sarif_out,
                    serde_json::to_string_pretty(&drift.sarif_2_1_0).unwrap_or_default(),
                );
            }
            println!("{}", serde_json::to_string_pretty(&rec).unwrap_or_default());
        }
        "render-check" | "rendered" => {
            let target = args
                .get(1)
                .filter(|a| !a.starts_with("--"))
                .map(String::as_str)
                .unwrap_or("stitch");
            let apply_fix = !args.iter().any(|a| a == "--no-fix");
            let vw: u32 = flag_value(&args, "--width")
                .and_then(|s| s.parse().ok())
                .unwrap_or(1440);
            let vh: u32 = flag_value(&args, "--height")
                .and_then(|s| s.parse().ok())
                .unwrap_or(900);
            let rec = inspect_live_url_or_html(target, vw, vh, apply_fix);
            println!("{}", serde_json::to_string_pretty(&rec).unwrap_or_default());
        }
        "drift" => {
            let target = args
                .get(1)
                .filter(|a| !a.starts_with("--"))
                .map(String::as_str)
                .unwrap_or(".");
            let mut files = Vec::new();
            if Path::new(target).is_dir() {
                collect_ui_files(Path::new(target), Path::new(target), &mut files);
            }
            let rep = monitor_design_drift(target, &files);
            if let Some(sarif_out) = flag_value(&args, "--sarif") {
                let _ = std::fs::write(
                    sarif_out,
                    serde_json::to_string_pretty(&rep.sarif_2_1_0).unwrap_or_default(),
                );
            }
            println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
        }
        "drift-url" | "scan-url" => {
            let target = args
                .get(1)
                .filter(|a| !a.starts_with("--"))
                .map(String::as_str)
                .unwrap_or(".");
            let rep = scan_url_or_repo_drift(target);
            if let Some(sarif_out) = flag_value(&args, "--sarif") {
                let _ = std::fs::write(
                    sarif_out,
                    serde_json::to_string_pretty(&rep.drift.sarif_2_1_0).unwrap_or_default(),
                );
            }
            println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
        }
        "a2ui-replay" | "replay" => {
            let agent = args
                .get(1)
                .filter(|a| !a.starts_with("--"))
                .map(String::as_str)
                .unwrap_or("verified-agent-v2");
            let rep = run_a2ui_regression_replay(agent);
            println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
        }
        "outcomes" | "variant-outcomes" => {
            let rep = sample_default_variant_outcome_eval();
            println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
        }
        "drift-report" | "report-html" => {
            let target = args
                .get(1)
                .filter(|a| !a.starts_with("--"))
                .map(String::as_str)
                .unwrap_or(".");
            let bundle = generate_shareable_drift_report(target);
            if let Some(html_out) = flag_value(&args, "--html") {
                let _ = std::fs::write(html_out, &bundle.html_document);
            }
            if let Some(sarif_out) = flag_value(&args, "--sarif") {
                let _ = std::fs::write(
                    sarif_out,
                    serde_json::to_string_pretty(&bundle.audit.drift.sarif_2_1_0)
                        .unwrap_or_default(),
                );
            }
            println!("{}", serde_json::to_string_pretty(&bundle).unwrap_or_default());
        }
        "policy" | "org-policy" => {
            let org = flag_value(&args, "--org").unwrap_or("OpenIE Design Partners");
            let pack = flag_value(&args, "--pack").unwrap_or("strict-enterprise");
            let repos: usize = flag_value(&args, "--repos")
                .and_then(|s| s.parse().ok())
                .unwrap_or(8);
            let prs: u64 = flag_value(&args, "--prs-per-month")
                .and_then(|s| s.parse().ok())
                .unwrap_or(120);
            let rep = evaluate_org_policy_governance(org, pack, repos, prs);
            println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
        }
        "init-hooks" | "hooks" => {
            let target = args
                .get(1)
                .filter(|a| !a.starts_with("--"))
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."));
            let out = write_hooks_into(&target);
            println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
        }
        _ => {
            let sc = run_100_screen_golden_benchmark();
            println!("{}", serde_json::to_string_pretty(&sc).unwrap_or_default());
        }
    }
}
