// Tailwind CSS 3 configuration for web/css/tailwind.css (`npm run build:css`).
//
// The app used to compile these utilities in the browser with the Tailwind Play CDN script
// (cdn.tailwindcss.com, `?plugins=forms,container-queries`). The build now runs once, ahead of
// time, so the page and the Android app load no code from a third-party host. Theme values are
// the ones that sat in index.html's inline `tailwind.config`. Content covers every file that
// names classes, including the ones JS modules add at run time; test files are left out.
import containerQueries from "@tailwindcss/container-queries";
import forms from "@tailwindcss/forms";

export default {
  content: ["./web/index.html", "./web/js/**/*.js", "!./web/js/test/**"],
  darkMode: "class",
  theme: {
    extend: {
      colors: {
        "slate-deep": "#0F172A",
        "slate-surface": "#1E293B",
        "slate-border": "#334155",
        "ink-primary": "#FFFFFF",
        "ink-secondary": "#E2E8F0",
        "ink-muted": "#CBD5E1",
        "accent-cyan": "#22D3EE",
        "accent-teal": "#2DD4BF",
        "accent-blue": "#38BDF8",
        "route-orange": "#F97316",
        "gps-emerald": "#10B981",
        "amber-pin": "#FBBF24",
        "coral-north": "#FB7185",
        "coral-muted": "#FCA5A5",
        "compass-south": "#94A3B8",
        "sheet-navy": "#161B26",
        "card-abyss": "#111621",
        "card-border": "#262F40",
        "btn-slate": "#252C3A",
        "danger-red": "#EF4444",
        "danger-solid": "#DC2626",
      },
      fontFamily: {
        headline: ['"Inter"', "-apple-system", "sans-serif"],
        body: ['"Inter"', "-apple-system", "sans-serif"],
        label: ['"Inter"', "-apple-system", "sans-serif"],
        mono: ['"JetBrains Mono"', "monospace"],
      },
      fontSize: {
        "headline-md": ["16px", { lineHeight: "22px", fontWeight: "600" }],
        "title-md": ["14px", { lineHeight: "20px", fontWeight: "600" }],
        "body-sm": ["12px", { lineHeight: "16px", fontWeight: "400" }],
        "label-lg": ["13px", { lineHeight: "18px", fontWeight: "600" }],
        "label-sm": ["11px", { lineHeight: "14px", fontWeight: "600" }],
        "mono-sm": ["11px", { lineHeight: "15px", fontWeight: "500" }],
      },
    },
  },
  plugins: [forms, containerQueries],
};
