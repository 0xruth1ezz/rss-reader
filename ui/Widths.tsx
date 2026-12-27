import { signal, Text, View, windowSize } from "nsh";
import { Dialog } from "nsh/base";
import { Field, Tool } from "./Controls";
import { line, tone, veil } from "./theme";

export const dividerWidth = 1;
export const minimum = [190, 264, 356] as const;
export const maximum = [480, 760] as const;
const names = ["订阅栏", "文章列表", "正文"];
export function clamp(value: number, min: number, max: number) {
  return Math.max(min, Math.min(max, Math.round(value)));
}

// One pane is pinned to the requested size. Let its neighbor take the
// difference, moving the other boundary too if it hits a limit.
export function WidthEditor(p: { current: number[]; apply: (sizes: number[]) => void; close: () => void }) {
  const selected = signal(0);
  const value = signal(String(p.current[0]));
  const total = () => Math.round(windowSize().width) - 2 * dividerWidth;
  function range(i: number) {
    const [leftMin, middleMin, pageMin] = minimum;
    const [leftMax, middleMax] = maximum;
    if (i === 0) return [leftMin, Math.min(leftMax, total() - middleMin - pageMin)];
    if (i === 1) return [middleMin, Math.min(middleMax, total() - leftMin - pageMin)];
    return [Math.max(pageMin, total() - leftMax - middleMax), total() - leftMin - middleMin];
  }
  const valid = () => {
    const [min, max] = range(selected());
    return /^\d+$/.test(value()) && Number(value()) >= min && Number(value()) <= max;
  };
  function apply() {
    if (!valid()) return;
    const n = Number(value());
    const [leftMin, middleMin, pageMin] = minimum;
    const [leftMax, middleMax] = maximum;
    const rest = total() - n;
    if (selected() === 0) p.apply([n, clamp(p.current[1], middleMin, Math.min(middleMax, rest - pageMin))]);
    else if (selected() === 1) p.apply([clamp(p.current[0], leftMin, Math.min(leftMax, rest - pageMin)), n]);
    else {
      const left = clamp(
        p.current[0],
        Math.max(leftMin, rest - middleMax),
        Math.min(leftMax, rest - middleMin),
      );
      p.apply([left, rest - left]);
    }
    p.close();
  }
  return (
    <Dialog
      open={true}
      accessibilityLabel="设置栏宽"
      onOpenChange={({ open }) => {
        if (!open) p.close();
      }}
      style={veil()}
    >
      <View
        style={{
          backgroundColor: tone().paper,
          width: 460,
          padding: 24,
          gap: 18,
          borderTopWidth: 3,
          borderColor: tone().accent,
        }}
      >
        <Text style={{ color: tone().ink, fontSize: 20, fontWeight: "700" }}>设置栏宽</Text>
        <View style={{ ...line, gap: 8 }}>
          <Each of={names}>
            {(name, index) => (
              <Tool
                outline
                grow
                label={name()}
                selected={selected() === index()}
                press={() => {
                  selected.set(index());
                  value.set(String(p.current[index()]));
                }}
              />
            )}
          </Each>
        </View>
        <View style={{ ...line, gap: 12 }}>
          <Field value={value()} placeholder="宽度" change={(v) => value.set(v)} submit={apply} />
          <Text style={{ fontSize: 14, color: valid() ? tone().muted : tone().error }}>
            {range(selected()).join(" – ") + " 逻辑像素"}
          </Text>
        </View>
        <View style={{ ...line, justifyContent: "flex-end", gap: 8 }}>
          <Tool label="取消" press={p.close} />
          <Tool label="应用栏宽" primary press={apply} disabled={!valid()} />
        </View>
      </View>
    </Dialog>
  );
}
