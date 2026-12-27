// Hallmark v2.0.0 / app screen / editorial / Almanac (deal 2 of 3, 687e48ea).
// Full redesign. Keep the three-pane shell. The index and reading page share
// the same type hierarchy, divided by two weights of rule. No animated layout.
// Critique P4 H4 E4 S3 R5 V4. Specificity: index names the actual folder/feed,
// and its selected story continues into the byline on the reading page.
import { colorScheme, type ViewStyle } from "nsh";

const light = {
  paper: "#F8F9FA",
  sheet: "#EFF2F4",
  rail: "#DCE3E8",
  inset: "#E5EAEE",
  ink: "#14222C",
  body: "#253540",
  muted: "#485C69",
  rule: "#C2CCD2",
  edge: "#AAB7C0",
  strong: "#344957",
  field: "#82949F",
  hover: "#D2DCE3",
  select: "#F9FAFB",
  pressed: "#C8D3DC",
  accent: "#96114F",
  deep: "#740C3D",
  onAccent: "#FFF7FB",
  focus: "#9C0857",
  error: "#9F311D",
  veil: "#0C1B2980",
};
const dark: typeof light = {
  paper: "#141C22",
  sheet: "#19232B",
  rail: "#10181F",
  inset: "#1E2B35",
  ink: "#EBF1F5",
  body: "#DAE4EB",
  muted: "#A5B8C5",
  rule: "#32424E",
  edge: "#445762",
  strong: "#92A7B5",
  field: "#718693",
  hover: "#263744",
  select: "#304554",
  pressed: "#3A505E",
  accent: "#FF91C3",
  deep: "#FFB6D8",
  onAccent: "#381226",
  focus: "#FF99CA",
  error: "#FFB096",
  veil: "#050A0FCC",
};
export const tone = () => (colorScheme() === "dark" ? dark : light);
export const font = {
  ui: "Segoe UI",
  prose: "Georgia",
  figures: "Consolas",
  icons: "Segoe MDL2 Assets",
};
export const line = { flexDirection: "row", alignItems: "center" } as const;
export const focus = (offset = -2): ViewStyle => ({
  outlineWidth: 2,
  outlineColor: tone().focus,
  outlineStyle: "solid",
  outlineOffset: offset,
});
export const bar = (padding = 16): ViewStyle => ({
  ...line,
  height: 60,
  paddingHorizontal: padding,
  gap: 8,
  borderBottomWidth: 1,
  borderColor: tone().rule,
});
export const veil = (): ViewStyle => ({
  flex: 1,
  justifyContent: "center",
  alignItems: "center",
  backgroundColor: tone().veil,
});
