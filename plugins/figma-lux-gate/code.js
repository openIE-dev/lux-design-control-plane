// Lux Deterministic Design Gate — Figma & Dev Mode Plugin (0 Model Calls)
figma.showUI(__html__, { width: 420, height: 540, themeColors: true });

function rgbToHex(c) {
  const ch = (v) => Math.round((v || 0) * 255).toString(16).padStart(2, '0');
  return `#${ch(c.r)}${ch(c.g)}${ch(c.b)}`;
}

function relLum(c) {
  const lin = (v) => (v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4));
  return 0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b);
}

function contrastRatio(a, b) {
  const l1 = relLum(a);
  const l2 = relLum(b);
  return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
}

function inspectSelection() {
  const nodes = figma.currentPage.selection.length ? figma.currentPage.selection : figma.currentPage.children;
  const findings = [];
  const dtcgColors = {};
  let count = 0;

  function walk(node, parentBg) {
    count += 1;
    let bg = parentBg || { r: 0.043, g: 0.059, b: 0.09 };
    if ('fills' in node && Array.isArray(node.fills)) {
      const solid = node.fills.find((f) => f.type === 'SOLID' && f.visible !== false);
      if (solid && solid.color) {
        const hex = rgbToHex(solid.color);
        dtcgColors[node.name.toLowerCase().replace(/[^a-z0-9]+/g, '-')] = { $type: 'color', $value: hex };
        if (node.type !== 'TEXT') bg = solid.color;
        if (node.type === 'TEXT') {
          const ratio = contrastRatio(solid.color, bg);
          const minRatio = (node.fontSize && Number(node.fontSize) >= 24) ? 3.0 : 4.5;
          if (ratio < minRatio) {
            findings.push({
              rule: 'wcag-contrast-aa',
              node: node.name,
              measured: `${ratio.toFixed(2)}:1`,
              fix: `Snap fill to high-contrast ink token`,
              nodeId: node.id,
            });
          }
        }
      }
    }
    if ('itemSpacing' in node && typeof node.itemSpacing === 'number' && node.itemSpacing % 4 !== 0) {
      findings.push({
        rule: 'spacing-grid-4px',
        node: node.name,
        measured: `gap=${node.itemSpacing}px`,
        fix: `Snap itemSpacing -> ${Math.round(node.itemSpacing / 4) * 4}px`,
        nodeId: node.id,
      });
    }
    if ('paddingTop' in node) {
      for (const k of ['paddingTop', 'paddingRight', 'paddingBottom', 'paddingLeft']) {
        if (typeof node[k] === 'number' && node[k] % 4 !== 0) {
          findings.push({
            rule: 'spacing-grid-4px',
            node: node.name,
            measured: `${k}=${node[k]}px`,
            fix: `Snap ${k} -> ${Math.round(node[k] / 4) * 4}px`,
            nodeId: node.id,
          });
        }
      }
    }
    if ((node.type === 'INSTANCE' || node.type === 'COMPONENT') && (node.width < 44 || node.height < 44) && /btn|button|cta|pill/i.test(node.name)) {
      findings.push({
        rule: 'target-size-44px',
        node: node.name,
        measured: `${Math.round(node.width)}x${Math.round(node.height)}px`,
        fix: 'Expand interactive hit target to >= 44x44px',
        nodeId: node.id,
      });
    }
    if ('children' in node) {
      for (const ch of node.children) walk(ch, bg);
    }
  }

  for (const n of nodes) walk(n, null);
  return {
    nodesScanned: count,
    passed: findings.length === 0,
    findings,
    dtcg: { color: dtcgColors },
    a2uiPolicy: { a2uiVersion: '1.0', zeroArbitraryHtml: true },
  };
}

function autoFixSelection() {
  const nodes = figma.currentPage.selection.length ? figma.currentPage.selection : figma.currentPage.children;
  let fixed = 0;
  function walk(node) {
    if ('itemSpacing' in node && typeof node.itemSpacing === 'number' && node.itemSpacing % 4 !== 0) {
      node.itemSpacing = Math.round(node.itemSpacing / 4) * 4;
      fixed += 1;
    }
    for (const k of ['paddingTop', 'paddingRight', 'paddingBottom', 'paddingLeft']) {
      if (k in node && typeof node[k] === 'number' && node[k] % 4 !== 0) {
        node[k] = Math.round(node[k] / 4) * 4;
        fixed += 1;
      }
    }
    if ('children' in node) {
      for (const ch of node.children) walk(ch);
    }
  }
  for (const n of nodes) walk(n);
  return fixed;
}

figma.ui.onmessage = (msg) => {
  if (msg.type === 'scan') {
    figma.ui.postMessage({ type: 'report', report: inspectSelection() });
  } else if (msg.type === 'autofix') {
    const fixed = autoFixSelection();
    figma.ui.postMessage({ type: 'report', fixed, report: inspectSelection() });
  }
};
