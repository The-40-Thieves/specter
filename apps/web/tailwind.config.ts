import type { Config } from "tailwindcss";

const config: Config = {
  content: ["./src/**/*.{ts,tsx}"],
  theme: {
    extend: {
      colors: {
        canvas: "var(--sp-canvas)",
        surface: "var(--sp-surface)",
        elevated: "var(--sp-elevated)",
        border: "var(--sp-border)",
        ink: "var(--sp-ink)",
        muted: "var(--sp-muted)",
        accent: "var(--sp-accent)",
        ok: "var(--sp-ok)",
        warn: "var(--sp-warn)",
        danger: "var(--sp-danger)",
      },
    },
  },
  plugins: [],
};

export default config;
