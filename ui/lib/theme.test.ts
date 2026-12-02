import { describe, expect, it } from "vitest";
import type { Theme } from "./api";
import { BUILTIN, applyColors, deriveChartColors, hexToRgb, mix, onlyVariant, resolveColors, resolveVariant } from "./theme";

const catppuccin: Theme = {
  name: "catppuccin",
  dark: { bg: "#1e1e2e", text: "#cdd6f4", "text-muted": "#9399b2", accent: "#cba6f7", "hl-string": "#a6e3a1", "hl-number": "#fab387", "hl-title": "#89b4fa", "hl-keyword": "#cba6f7" },
  light: { bg: "#eff1f5", text: "#4c4f69", accent: "#8839ef", "hl-string": "#40a02b" },
};
const darkOnly: Theme = { name: "1984", light: null, dark: { bg: "#0d0d17", text: "#e0e0ff", accent: "#ff4ea8" } };
const mono: Theme = {
  name: "white",
  light: { bg: "#ffffff", text: "#000000", accent: "#004bff", "hl-keyword": "#000000", "hl-string": "#6b7a88", "hl-title": "#000000", "hl-number": "#000000" },
  dark: { bg: "#000000", text: "#ffffff", accent: "#7d46fc" },
};

describe("variants", () => {
  it("detects single-variant themes", () => {
    expect(onlyVariant(darkOnly)).toBe("dark");
    expect(onlyVariant(catppuccin)).toBeNull();
    expect(onlyVariant(null)).toBeNull();
  });

  it("resolves the variant from mode and system", () => {
    expect(resolveVariant(catppuccin, "system", true)).toBe("dark");
    expect(resolveVariant(catppuccin, "system", false)).toBe("light");
    expect(resolveVariant(catppuccin, "light", true)).toBe("light");
    expect(resolveVariant(darkOnly, "light", false)).toBe("dark");
  });
});

describe("colors", () => {
  it("mixes hex colors", () => {
    expect(mix("#000000", "#ffffff", 0.5)).toBe("#808080");
    expect(hexToRgb("#abc")).toEqual([0xaa, 0xbb, 0xcc]);
  });

  it("uses the built-in palette for nodio", () => {
    expect(resolveColors(null, "dark")).toEqual(BUILTIN.dark);
    expect(resolveColors({ name: "nodio", light: null, dark: null }, "light").accent).toBe("#0891b2");
  });

  it("derives 8 distinct chart colors, starting with the theme's accent and highlights", () => {
    const charts = deriveChartColors(catppuccin.dark!, "dark");
    expect(charts).toHaveLength(8);
    expect(new Set(charts).size).toBe(8);
    expect(charts[0]).toBe("#cba6f7"); // accent
    expect(charts).toContain("#89b4fa"); // hl-title
    expect(charts).toContain("#a6e3a1"); // hl-string
    // hl-keyword equals accent: not repeated.
    expect(charts.filter((c) => c === "#cba6f7")).toHaveLength(1);
  });

  it("skips greys when deriving chart colors from monochrome themes", () => {
    const charts = deriveChartColors(mono.light!, "light");
    expect(charts).toHaveLength(8);
    expect(charts).not.toContain("#000000");
    expect(charts).not.toContain("#6b7a88");
    expect(charts[0]).toBe("#004bff");
  });

  it("fills missing tokens and keeps the theme's own", () => {
    const c = resolveColors(catppuccin, "dark");
    expect(c.bg).toBe("#1e1e2e");
    expect(c.caret).toBe("#cba6f7");
    expect(c["bg-sidebar"]).toBe("#1e1e2e");
    expect(c["chart-1"]).toBe("#cba6f7");
    expect(c.positive).toBe(BUILTIN.dark.positive);
    expect(c["bg-elevated"]).not.toBe(c.bg);
    for (let i = 1; i <= 8; i++) expect(c[`chart-${i}`]).toMatch(/^#[0-9a-f]{6}$/);
  });

  it("uses the only section of a single-variant theme for either variant", () => {
    expect(resolveColors(darkOnly, "light").bg).toBe("#0d0d17");
  });

  it("ignores invalid colors", () => {
    const c = resolveColors({ name: "x", light: { bg: "red", text: "#111" }, dark: null }, "light");
    expect(c.bg).toBe(BUILTIN.light.bg);
    expect(c.text).toBe("#111");
  });

  it("applies tokens on the root element", () => {
    const root = document.createElement("div");
    applyColors({ bg: "#123456", "chart-3": "#abcdef" }, "dark", root);
    expect(root.style.getPropertyValue("--bg")).toBe("#123456");
    expect(root.style.getPropertyValue("--chart-3")).toBe("#abcdef");
    expect(root.dataset.theme).toBe("dark");
  });
});
