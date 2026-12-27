import { Text, View } from "nsh";
import { Input } from "nsh/base";
import { focus, font, line, tone } from "./theme";

export function Tool(p: {
  label: string;
  press: () => void;
  primary?: boolean;
  outline?: boolean;
  selected?: boolean;
  disabled?: boolean;
  grow?: boolean;
  compact?: boolean;
  hint?: string;
  id?: string;
}) {
  return (
    <View
      role="button"
      class="focus-visible:outline-2 active:opacity-90 disabled:opacity-50"
      testID={p.id}
      accessibilityLabel={p.hint ?? p.label}
      accessibilityState={{ disabled: !!p.disabled, selected: !!p.selected }}
      hitSlop={3}
      disabled={!!p.disabled}
      onPress={p.press}
      focusVisibleStyle={focus(p.primary ? 2 : -2)}
      style={{
        ...line,
        justifyContent: "center",
        flexGrow: p.grow ? 1 : 0,
        minWidth: 32,
        height: 36,
        paddingHorizontal: p.compact ? 6 : 11,
        borderRadius: 2,
        borderWidth: p.outline ? 1 : 0,
        borderColor: tone().field,
        backgroundColor: p.primary ? tone().accent : undefined,
        cursor: p.disabled ? "not-allowed" : "pointer",
      }}
      hoverStyle={{ backgroundColor: p.primary ? tone().deep : tone().hover }}
      activeStyle={{ backgroundColor: p.primary ? tone().deep : tone().pressed }}
    >
      <Text
        style={{
          fontFamily: font.ui,
          fontSize: 13,
          fontWeight: "600",
          numberOfLines: 1,
          textAlign: "center",
          color: p.primary ? tone().onAccent : p.selected ? tone().accent : tone().ink,
        }}
      >
        {p.label}
      </Text>
    </View>
  );
}

export function Field(p: {
  value: string;
  placeholder: string;
  change: (v: string) => void;
  submit?: () => void;
  masked?: boolean;
}) {
  return (
    <Input
      value={p.value}
      placeholder={p.placeholder}
      accessibilityLabel={p.placeholder}
      masked={!!p.masked}
      onChange={({ value }) => p.change(value)}
      onSubmit={() => p.submit?.()}
      style={{
        flex: 1,
        height: 36,
        paddingHorizontal: 10,
        fontSize: 14,
        color: tone().ink,
        backgroundColor: tone().paper,
        borderWidth: 1,
        borderColor: tone().field,
        borderRadius: 2,
      }}
      focusStyle={focus()}
    />
  );
}

export function Glyph(p: { code: string; active?: boolean; size?: number }) {
  return (
    <Text
      style={{
        fontFamily: font.icons,
        width: p.size ?? 16,
        fontSize: p.size ?? 16,
        color: p.active ? tone().accent : tone().muted,
      }}
    >
      {p.code}
    </Text>
  );
}
