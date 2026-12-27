// Hallmark v2.0.0 · app screen · custom palette from Reeder's timeline.
// Warm shell, quiet toolbar, source circles and an inset reading surface.
// Hierarchy comes from spacing and type weight. Article prose stays unmodified.
import { colorScheme, type ViewStyle } from "nsh";

const light = {
  paper: "#F5F2ED",
  sheet: "#E1DFDC",
  rail: "#DEDCDA",
  inset: "#DEDCDA",
  ink: "#353331",
  body: "#44413E",
  muted: "#635F5B",
  rule: "#CBC8C4",
  edge: "#C6C3BF",
  field: "#B7B3AF",
  hover: "#FFFFFF52",
  select: "#F0EDE9",
  pressed: "#D0CCC7",
  segment: "#FAF8F4",
  accent: "#A23C25",
  signal: "#D94E31",
  deep: "#84321E",
  onAccent: "#FFFFFF",
  focus: "#A13C20",
  error: "#9F311D",
  veil: "#302D2861",
  well: "#EDEBE8",
  shadow: "#31241620",
  icon: "#FAF8F4",
  sources: ["#256854", "#584A93", "#A54430", "#2D6485", "#875D1E", "#994462", "#3E6570"],
};
const dark: typeof light = {
  paper: "#252422",
  sheet: "#1C1B1A",
  rail: "#1C1B1A",
  inset: "#1C1B1A",
  ink: "#F3F0EA",
  body: "#E3DFD8",
  muted: "#B4AFA9",
  rule: "#393735",
  edge: "#393735",
  field: "#625F5B",
  hover: "#FFFFFF10",
  select: "#383634",
  pressed: "#484440",
  segment: "#6B645F",
  accent: "#FF9475",
  signal: "#FF8564",
  deep: "#FFAF94",
  onAccent: "#3B160C",
  focus: "#FF9A80",
  error: "#FFAC96",
  veil: "#080706A1",
  well: "#302F2D",
  shadow: "#00000050",
  icon: "#46433F",
  sources: ["#9EE9CA", "#CEBDFF", "#FFAA97", "#ABD8FF", "#FED191", "#FFB9DC", "#ADE1E9"],
};
export const tone = () => (colorScheme() === "dark" ? dark : light);
export const font = {
  ui: "Segoe UI",
  prose: "Segoe UI",
  figures: "Segoe UI",
  icons: "Segoe MDL2 Assets",
};
export const line = { flexDirection: "row", alignItems: "center" } as const;
export const focus = (offset = -2): ViewStyle => ({
  outlineWidth: 2,
  outlineColor: tone().focus,
  outlineStyle: "solid",
  outlineOffset: offset,
});
export const lift = (blur = 6): ViewStyle => ({
  boxShadow: [{ x: 0, y: 1, blur, color: tone().shadow }],
});
export const bar = (padding = 16): ViewStyle => ({
  ...line,
  height: 56,
  paddingHorizontal: padding,
  gap: 8,
});
export const veil = (): ViewStyle => ({
  flex: 1,
  justifyContent: "center",
  alignItems: "center",
  backgroundColor: tone().veil,
});
