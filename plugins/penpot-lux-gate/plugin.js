// Lux Deterministic Design Gate — Penpot Open-Spec Plugin (0 Model Calls)
penpot.ui.open("Lux Deterministic Design Gate", "index.html", { width: 420, height: 540 });

function scanShapes() {
  const shapes = penpot.selection.length ? penpot.selection : (penpot.currentPage ? penpot.currentPage.findShapes() : []);
  const findings = [];
  const dtcg = { color: {}, spacing: {} };
  for (const s of shapes) {
    if (Array.isArray(s.fills)) {
      for (const f of s.fills) {
        if (f.fillColor) {
          dtcg.color[s.name.toLowerCase().replace(/[^a-z0-9]+/g, '-')] = { $type: "color", $value: f.fillColor };
        }
      }
    }
    if (s.flex && typeof s.flex.columnGap === "number" && s.flex.columnGap % 4 !== 0) {
      findings.push({ rule: "spacing-grid-4px", shape: s.name, measured: `columnGap=${s.flex.columnGap}px` });
    }
    if (s.flex && typeof s.flex.rowGap === "number" && s.flex.rowGap % 4 !== 0) {
      findings.push({ rule: "spacing-grid-4px", shape: s.name, measured: `rowGap=${s.flex.rowGap}px` });
    }
    if ((s.width < 44 || s.height < 44) && /btn|button|cta|pill/i.test(s.name || "")) {
      findings.push({ rule: "target-size-44px", shape: s.name, measured: `${Math.round(s.width)}x${Math.round(s.height)}px` });
    }
  }
  return {
    shapesScanned: shapes.length,
    passed: findings.length === 0,
    findings,
    dtcg,
    a2uiPolicy: { a2uiVersion: "1.0", zeroArbitraryHtml: true }
  };
}

penpot.ui.onMessage((message) => {
  if (message && message.type === "scan") {
    penpot.ui.sendMessage({ type: "report", report: scanShapes() });
  } else if (message && message.type === "autofix") {
    const shapes = penpot.selection.length ? penpot.selection : [];
    let fixed = 0;
    for (const s of shapes) {
      if (s.flex && typeof s.flex.columnGap === "number" && s.flex.columnGap % 4 !== 0) {
        s.flex.columnGap = Math.round(s.flex.columnGap / 4) * 4;
        fixed += 1;
      }
      if (s.flex && typeof s.flex.rowGap === "number" && s.flex.rowGap % 4 !== 0) {
        s.flex.rowGap = Math.round(s.flex.rowGap / 4) * 4;
        fixed += 1;
      }
    }
    penpot.ui.sendMessage({ type: "report", fixed, report: scanShapes() });
  }
});
